//! Exercise the full submission boundary with a real test signature and local HTTP.
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
    time::Duration,
};

use alloy_primitives::{Address, B256};
use k256::ecdsa::SigningKey;
use outcome_hip4_client::{ExchangeClient, ExchangeError, read::InfoClient};
use outcome_hip4_deployer::{OutcomeDeploy, SettleableOutcome, Venue, fee_scale, settle_fraction};
use outcome_hip4_signing::{Chain, Context, Signature};
use serde_json::{Value, json};

fn server(replies: Vec<Value>) -> (String, thread::JoinHandle<Vec<Value>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let task = thread::spawn(move || {
        let mut requests = Vec::new();
        for reply in replies {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut line = String::new();
            let mut len = 0;
            loop {
                line.clear();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                    len = value.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; len];
            reader.read_exact(&mut body).unwrap();
            requests.push(serde_json::from_slice(&body).unwrap());
            let body = reply.to_string();
            write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
        }
        requests
    });
    (endpoint, task)
}

fn sign(key: &SigningKey, digest: B256) -> Signature {
    let (sig, parity) = key.sign_prehash_recoverable(digest.as_slice());
    Signature::from_parts(&sig.r().to_bytes(), &sig.s().to_bytes(), parity.to_byte()).unwrap()
}

fn register() -> OutcomeDeploy {
    OutcomeDeploy::register_standalone_outcome(
        Venue::new("abc").unwrap(),
        "example",
        [],
        fee_scale("0").unwrap(),
    )
    .unwrap()
}

#[test]
fn register_read_back_and_settle() {
    let ack = json!({"status":"ok","response":{"type":"default"}});
    let (url, task) = server(vec![
        ack.clone(),
        json!({"outcomes":[{"outcome":41,"venue":"abc","name":"template:example",
        "sideSpecs":[{"name":"Yes"},{"name":"No"}]}],"questions":[]}),
        ack,
    ]);
    let client = ExchangeClient::with_endpoint(Chain::Testnet, format!("{url}/exchange")).unwrap();
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer =
        Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
    let ctx = Context::new(1)
        .vault(Address::repeat_byte(0xab))
        .expires_after(80);
    let response = client
        .submit(&register(), ctx, signer, |d| Ok(sign(&key, d)))
        .unwrap();
    assert_eq!(response["type"], "default");
    let meta = InfoClient::new(format!("{url}/info"))
        .unwrap()
        .outcome_meta()
        .unwrap();
    let outcome = &meta.outcomes[0];
    let settle = OutcomeDeploy::settle_outcome(
        Venue::new(outcome.venue.as_ref().unwrap()).unwrap(),
        &SettleableOutcome {
            outcome: outcome.outcome,
            name: outcome.name.clone(),
            description: outcome.description.clone(),
            side_names: outcome
                .side_specs
                .iter()
                .map(|side| side.name.clone())
                .collect(),
        },
        settle_fraction("0.5").unwrap(),
    )
    .unwrap();
    client
        .submit(&settle, Context::new(2), signer, |d| Ok(sign(&key, d)))
        .unwrap();
    let requests = task.join().unwrap();
    let first = &requests[0];
    assert_eq!(first["vaultAddress"], format!("0x{}", "ab".repeat(20)));
    assert_eq!(first["expiresAfter"], 80);
    assert_eq!(first["nonce"], 1);
    let actual: Signature = serde_json::from_value(first["signature"].clone()).unwrap();
    actual
        .verify(
            outcome_hip4_signing::l1_action_digest(&first["action"], ctx, Chain::Testnet).unwrap(),
            signer,
        )
        .unwrap();
    assert_eq!(requests[1], json!({"type":"outcomeMeta"}));
    assert_eq!(
        requests[2]["action"]["operation"]["settleOutcome"]["outcome"],
        41
    );
    assert!(requests[2].get("expiresAfter").is_none());
}

#[test]
fn distinguish_signer_failure_rejection_and_uncertain_submission() {
    let (url, task) = server(vec![
        json!({"status":"err","response":"venue rejected"}),
        json!({"status":"ok","response":{"type":"default","data":{"statuses":[{"error":"operation refused"}]}}}),
        json!({"status":"unexpected"}),
    ]);
    let client = ExchangeClient::with_endpoint(Chain::Testnet, url).unwrap();
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let ctx = Context::new(7);
    let signer =
        Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
    assert!(matches!(
        client.submit(&register(), ctx, Address::ZERO, |d| Ok(sign(&key, d))),
        Err(ExchangeError::Signing(_))
    ));
    assert!(matches!(
        client.submit(&register(), ctx, signer, |_| Err("cancelled".into())),
        Err(ExchangeError::Signer(_))
    ));
    assert!(
        matches!(client.submit(&register(), ctx, signer, |d| Ok(sign(&key,d))), Err(ExchangeError::Rejected(reason)) if reason=="venue rejected")
    );
    assert!(
        matches!(client.submit(&register(), ctx, signer, |d| Ok(sign(&key,d))),
        Err(ExchangeError::Rejected(reason)) if reason=="operation refused")
    );
    assert!(matches!(
        client.submit(&register(), ctx, signer, |d| Ok(sign(&key, d))),
        Err(ExchangeError::Unconfirmed { nonce: 7, .. })
    ));
    assert_eq!(task.join().unwrap().len(), 3);
}

#[test]
fn reconcile_uncertain_placement_then_cancel_by_original_id() {
    use alloy_primitives::B128;
    use outcome_hip4_client::{
        read::Side,
        trading::{Direction, LimitOrder, OrderId},
    };
    let cloid = B128::repeat_byte(0x11);
    let id = OrderId::new(42, Side::Second, cloid).unwrap();
    let size = 7.try_into().unwrap();
    assert!(OrderId::new(u64::MAX, Side::First, cloid).is_err());
    for price in ["1", "0", "0.0", "0.123456", "0.NaN"] {
        assert!(LimitOrder::new(id, Direction::Buy, price, size).is_err());
    }
    let order = LimitOrder::new(id, Direction::Buy, "0.4100", size).unwrap();
    let (url, task) = server(vec![
        Value::Null,
        json!({"status":"unknownOid"}),
        json!({"status":"order","order":{"order":{"coin":"#421","side":"B","limitPx":"0.41","sz":"7","origSz":"7","oid":123,"timestamp":2,"cloid":format!("{cloid:#x}")},"status":"open","statusTimestamp":2}}),
        json!({"status":"ok","response":{"type":"cancel","data":{"statuses":["success"]}}}),
    ]);
    let client = ExchangeClient::with_endpoint(Chain::Testnet, &url).unwrap();
    let info = InfoClient::new(&url).unwrap();
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer =
        Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
    assert!(matches!(
        client.place_limit(&order, Context::new(1), signer, |d| Ok(sign(&key, d))),
        Err(ExchangeError::Unconfirmed { nonce: 1, .. })
    ));
    assert!(info.order_status(signer, cloid).unwrap().is_none());
    assert_eq!(
        info.order_status(signer, cloid).unwrap().unwrap().order.oid,
        123
    );
    client
        .cancel_order(id, Context::new(2), signer, |d| Ok(sign(&key, d)))
        .unwrap();
    let requests = task.join().unwrap();
    assert_eq!(
        requests[0]["action"].to_string(),
        format!(
            r#"{{"type":"order","orders":[{{"a":100000421,"b":true,"p":"0.41","s":"7","r":false,"t":{{"limit":{{"tif":"Gtc"}}}},"c":"{cloid:#x}"}}],"grouping":"na"}}"#
        )
    );
    assert_eq!(
        requests[1],
        json!({"type":"orderStatus","user":format!("{signer:#x}"),"oid":format!("{cloid:#x}")})
    );
    assert_eq!(requests[1], requests[2]);
    assert_eq!(
        requests[3]["action"],
        json!({"type":"cancelByCloid","cancels":[{"asset":100_000_421,"cloid":format!("{cloid:#x}")}]})
    );
}

#[test]
fn resting_and_filled_receipts_use_the_exchange_order_id() {
    use outcome_hip4_client::{
        read::Side,
        trading::{Direction, LimitOrder, OrderId, OrderReceipt},
    };
    let statuses = [
        json!({"resting":{"oid":18}}),
        json!({"filled":{"oid":19,"totalSz":"2.0","avgPx":"0.51"}}),
    ];
    let (url, task) = server(
        statuses
            .into_iter()
            .map(|s| json!({"status":"ok","response":{"type":"order","data":{"statuses":[s]}}}))
            .collect(),
    );
    let client = ExchangeClient::with_endpoint(Chain::Testnet, url).unwrap();
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer =
        Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
    let place = |nonce: u8| {
        let id = OrderId::new(1, Side::First, alloy_primitives::B128::repeat_byte(nonce)).unwrap();
        let order = LimitOrder::new(id, Direction::Sell, "0.51", 2.try_into().unwrap()).unwrap();
        client
            .place_limit(&order, Context::new(u64::from(nonce)), signer, |d| {
                Ok(sign(&key, d))
            })
            .unwrap()
    };
    assert!(matches!(place(1), OrderReceipt::Resting { oid: 18 }));
    assert!(
        matches!(place(2), OrderReceipt::Filled { oid:19,total_sz,avg_px } if total_sz=="2.0" && avg_px=="0.51")
    );
    assert_eq!(task.join().unwrap().len(), 2);
}

#[test]
fn presigned_submission_verifies_before_sending() {
    let (url, task) = server(vec![
        json!({"status":"ok","response":{"type":"outcomeDeploy","data":{"outcome":16638}}}),
    ]);
    let client = ExchangeClient::with_endpoint(Chain::Testnet, url).unwrap();
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer =
        Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
    let ctx = Context::new(9);
    let digest = outcome_hip4_signing::l1_action_digest(&register(), ctx, Chain::Testnet).unwrap();
    let presigned = sign(&key, digest);

    assert!(matches!(
        client.submit_signed(&register(), Context::new(10), signer, presigned.clone()),
        Err(ExchangeError::Signing(_))
    ));
    let response = client
        .submit_signed(&register(), ctx, signer, presigned)
        .unwrap();
    assert_eq!(
        outcome_hip4_client::deploy_acceptance(&register(), &response),
        Some(outcome_hip4_client::DeployAcceptance::Assigned(16638))
    );
    let requests = task.join().unwrap();
    assert_eq!(
        requests.len(),
        1,
        "a mismatched signature never reaches the wire"
    );
    assert_eq!(requests[0]["nonce"], 9);
}

#[derive(Default)]
struct Recorder(std::sync::Mutex<Vec<(String, outcome_hip4_client::read::CallResult)>>);

impl outcome_hip4_client::read::Observer for Recorder {
    fn on_call(&self, call: &outcome_hip4_client::read::Call<'_>) {
        assert_eq!(call.endpoint, outcome_hip4_client::read::Endpoint::Exchange);
        self.0
            .lock()
            .unwrap()
            .push((call.kind.to_owned(), call.result));
    }
}

#[cfg(feature = "async")]
#[tokio::test]
async fn async_submission_matches_blocking_classification_and_reports_calls() {
    use outcome_hip4_client::{AsyncExchangeClient, read::CallResult};
    use std::sync::Arc;

    let (url, task) = server(vec![
        json!({"status":"ok","response":{"type":"default"}}),
        json!({"status":"err","response":"venue rejected"}),
        json!({"status":"unexpected"}),
    ]);
    let recorder = Arc::new(Recorder::default());
    let client = AsyncExchangeClient::with_endpoint(Chain::Testnet, url)
        .unwrap()
        .with_observer(recorder.clone());
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer =
        Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
    let ctx = Context::new(3);
    let presigned = sign(
        &key,
        outcome_hip4_signing::l1_action_digest(&register(), ctx, Chain::Testnet).unwrap(),
    );

    let accepted = client
        .submit_signed(&register(), ctx, signer, presigned.clone())
        .await
        .unwrap();
    assert_eq!(
        outcome_hip4_client::deploy_acceptance(&register(), &accepted),
        Some(outcome_hip4_client::DeployAcceptance::Unassigned)
    );
    assert!(matches!(
        client.submit(&register(), ctx, signer, async |d| Ok(sign(&key, d))).await,
        Err(ExchangeError::Rejected(reason)) if reason == "venue rejected"
    ));
    assert!(matches!(
        client
            .submit_signed(&register(), ctx, signer, presigned)
            .await,
        Err(ExchangeError::Unconfirmed { nonce: 3, .. })
    ));
    assert_eq!(task.join().unwrap().len(), 3);
    assert_eq!(
        *recorder.0.lock().unwrap(),
        vec![
            (KIND.to_owned(), CallResult::Success),
            (KIND.to_owned(), CallResult::Rejected),
            (KIND.to_owned(), CallResult::Failed),
        ]
    );
}

const KIND: &str = "registerStandaloneOutcomeFromTemplate";

fn signer_of(key: &SigningKey) -> Address {
    Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..])
}

/// Accepts one request, then sends `head` and stalls.
fn stalling(head: &'static str) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket.write_all(head.as_bytes()).unwrap();
        socket.flush().unwrap();
        thread::sleep(Duration::from_secs(2));
    });
    (url, task)
}

#[test]
fn a_blocking_body_timeout_is_unconfirmed_and_reported_as_timeout() {
    use outcome_hip4_client::read::CallResult;
    use std::sync::Arc;

    let (url, task) = stalling(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 1000\r\n\r\n{\"status\":",
    );
    let recorder = Arc::new(Recorder::default());
    let client = ExchangeClient::with_endpoint(Chain::Testnet, url)
        .unwrap()
        .with_timeout(Duration::from_millis(300))
        .unwrap()
        .with_observer(recorder.clone());
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    assert!(matches!(
        client.submit(&register(), Context::new(4), signer_of(&key), |d| Ok(sign(
            &key, d
        ))),
        Err(ExchangeError::Unconfirmed { nonce: 4, .. })
    ));
    assert_eq!(
        *recorder.0.lock().unwrap(),
        vec![(KIND.to_owned(), CallResult::Timeout)]
    );
    task.join().unwrap();
}

#[test]
fn an_order_reply_that_fails_interpretation_is_not_counted_as_success() {
    use alloy_primitives::B128;
    use outcome_hip4_client::{
        read::{CallResult, Side},
        trading::{Direction, LimitOrder, OrderId},
    };
    use std::sync::Arc;

    let (url, task) = server(vec![
        json!({"status":"ok","response":{"type":"order","data":{"statuses":[]}}}),
    ]);
    let recorder = Arc::new(Recorder::default());
    let client = ExchangeClient::with_endpoint(Chain::Testnet, url)
        .unwrap()
        .with_observer(recorder.clone());
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let id = OrderId::new(1, Side::First, B128::repeat_byte(5)).unwrap();
    let order = LimitOrder::new(id, Direction::Buy, "0.5", 1.try_into().unwrap()).unwrap();
    assert!(matches!(
        client.place_limit(&order, Context::new(5), signer_of(&key), |d| Ok(sign(
            &key, d
        ))),
        Err(ExchangeError::Unconfirmed { nonce: 5, .. })
    ));
    assert_eq!(
        *recorder.0.lock().unwrap(),
        vec![("order".to_owned(), CallResult::Failed)]
    );
    task.join().unwrap();
}

#[cfg(feature = "async")]
#[tokio::test]
async fn an_async_reply_over_one_mib_is_unconfirmed() {
    use outcome_hip4_client::{AsyncExchangeClient, read::CallResult};
    use std::sync::Arc;

    // The client stops reading past the limit, so the server's write may fail; don't join it.
    let (url, _task) = server(vec![
        json!({"status":"ok","response":{"type":"default","pad":"x".repeat(1 << 20)}}),
    ]);
    let recorder = Arc::new(Recorder::default());
    let client = AsyncExchangeClient::with_endpoint(Chain::Testnet, url)
        .unwrap()
        .with_observer(recorder.clone());
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    assert!(matches!(
        client
            .submit(&register(), Context::new(6), signer_of(&key), async |d| Ok(
                sign(&key, d)
            ))
            .await,
        Err(ExchangeError::Unconfirmed { nonce: 6, .. })
    ));
    assert_eq!(
        *recorder.0.lock().unwrap(),
        vec![(KIND.to_owned(), CallResult::Failed)]
    );
}

#[cfg(feature = "async")]
#[tokio::test]
async fn an_async_stall_before_headers_is_unconfirmed_and_reported_as_timeout() {
    use outcome_hip4_client::{AsyncExchangeClient, read::CallResult};
    use std::sync::Arc;

    let (url, task) = stalling("");
    let recorder = Arc::new(Recorder::default());
    let client = AsyncExchangeClient::with_endpoint(Chain::Testnet, url)
        .unwrap()
        .with_timeout(Duration::from_millis(300))
        .unwrap()
        .with_observer(recorder.clone());
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    assert!(matches!(
        client
            .submit(&register(), Context::new(7), signer_of(&key), async |d| Ok(
                sign(&key, d)
            ))
            .await,
        Err(ExchangeError::Unconfirmed { nonce: 7, .. })
    ));
    assert_eq!(
        *recorder.0.lock().unwrap(),
        vec![(KIND.to_owned(), CallResult::Timeout)]
    );
    task.join().unwrap();
}

/// Accepts one request, sends `head`, then one byte every 100 ms for about 3 s.
fn trickling(head: &'static str) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let _ = socket.write_all(head.as_bytes());
        for _ in 0..30 {
            thread::sleep(Duration::from_millis(100));
            if socket
                .write_all(b" ")
                .and_then(|()| socket.flush())
                .is_err()
            {
                return;
            }
        }
    });
    (url, task)
}

const SLOW_HEAD: &str =
    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 100000\r\n\r\n";

#[test]
fn a_trickling_blocking_reply_stops_near_the_timeout() {
    use outcome_hip4_client::read::CallResult;
    use std::{sync::Arc, time::Instant};

    let (url, _task) = trickling(SLOW_HEAD);
    let recorder = Arc::new(Recorder::default());
    let client = ExchangeClient::with_endpoint(Chain::Testnet, url)
        .unwrap()
        .with_timeout(Duration::from_millis(300))
        .unwrap()
        .with_observer(recorder.clone());
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let started = Instant::now();
    assert!(matches!(
        client.submit(&register(), Context::new(8), signer_of(&key), |d| Ok(sign(
            &key, d
        ))),
        Err(ExchangeError::Unconfirmed { nonce: 8, .. })
    ));
    assert!(
        started.elapsed() < Duration::from_millis(1200),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(
        *recorder.0.lock().unwrap(),
        vec![(KIND.to_owned(), CallResult::Timeout)]
    );
}

#[test]
fn a_blocking_stall_before_headers_is_reported_as_timeout() {
    use outcome_hip4_client::read::CallResult;
    use std::sync::Arc;

    let (url, task) = stalling("");
    let recorder = Arc::new(Recorder::default());
    let client = ExchangeClient::with_endpoint(Chain::Testnet, url)
        .unwrap()
        .with_timeout(Duration::from_millis(300))
        .unwrap()
        .with_observer(recorder.clone());
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    assert!(matches!(
        client.submit(&register(), Context::new(9), signer_of(&key), |d| Ok(sign(
            &key, d
        ))),
        Err(ExchangeError::Unconfirmed { nonce: 9, .. })
    ));
    assert_eq!(
        *recorder.0.lock().unwrap(),
        vec![(KIND.to_owned(), CallResult::Timeout)]
    );
    task.join().unwrap();
}

#[test]
fn failures_before_sending_are_not_reported_as_calls() {
    use std::sync::Arc;

    let recorder = Arc::new(Recorder::default());
    // Nothing listens here: any send would fail and be reported.
    let client = ExchangeClient::with_endpoint(Chain::Testnet, "http://127.0.0.1:9/exchange")
        .unwrap()
        .with_observer(recorder.clone());
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer = signer_of(&key);
    assert!(matches!(
        client.submit(&register(), Context::new(1), signer, |_| Err(
            "cancelled".into()
        )),
        Err(ExchangeError::Signer(_))
    ));
    let other_nonce = sign(
        &key,
        outcome_hip4_signing::l1_action_digest(&register(), Context::new(2), Chain::Testnet)
            .unwrap(),
    );
    assert!(matches!(
        client.submit_signed(&register(), Context::new(1), signer, other_nonce),
        Err(ExchangeError::Signing(_))
    ));
    assert!(recorder.0.lock().unwrap().is_empty());
}

#[test]
fn order_rejections_and_odd_cancel_statuses_are_labelled() {
    use alloy_primitives::B128;
    use outcome_hip4_client::{
        read::{CallResult, Side},
        trading::{Direction, LimitOrder, OrderId},
    };
    use std::sync::Arc;

    let (url, task) = server(vec![
        json!({"status":"ok","response":{"type":"order","data":{"statuses":[{"error":"price too far"}]}}}),
        json!({"status":"ok","response":{"type":"cancel","data":{"statuses":["already canceled"]}}}),
    ]);
    let recorder = Arc::new(Recorder::default());
    let client = ExchangeClient::with_endpoint(Chain::Testnet, url)
        .unwrap()
        .with_observer(recorder.clone());
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer = signer_of(&key);
    let id = OrderId::new(1, Side::First, B128::repeat_byte(6)).unwrap();
    let order = LimitOrder::new(id, Direction::Buy, "0.5", 1.try_into().unwrap()).unwrap();
    assert!(matches!(
        client.place_limit(&order, Context::new(1), signer, |d| Ok(sign(&key, d))),
        Err(ExchangeError::Rejected(reason)) if reason == "price too far"
    ));
    assert!(matches!(
        client.cancel_order(id, Context::new(2), signer, |d| Ok(sign(&key, d))),
        Err(ExchangeError::Unconfirmed { nonce: 2, .. })
    ));
    assert_eq!(
        *recorder.0.lock().unwrap(),
        vec![
            ("order".to_owned(), CallResult::Rejected),
            ("cancelByCloid".to_owned(), CallResult::Failed),
        ]
    );
    task.join().unwrap();
}

#[cfg(feature = "async")]
#[tokio::test]
async fn an_async_stall_mid_body_is_reported_as_timeout() {
    use outcome_hip4_client::{AsyncExchangeClient, read::CallResult};
    use std::sync::Arc;

    let (url, _task) = trickling(SLOW_HEAD);
    let recorder = Arc::new(Recorder::default());
    let client = AsyncExchangeClient::with_endpoint(Chain::Testnet, url)
        .unwrap()
        .with_timeout(Duration::from_millis(300))
        .unwrap()
        .with_observer(recorder.clone());
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    assert!(matches!(
        client
            .submit(
                &register(),
                Context::new(10),
                signer_of(&key),
                async |d| Ok(sign(&key, d))
            )
            .await,
        Err(ExchangeError::Unconfirmed { nonce: 10, .. })
    ));
    assert_eq!(
        *recorder.0.lock().unwrap(),
        vec![(KIND.to_owned(), CallResult::Timeout)]
    );
}

struct Panicking;

impl outcome_hip4_client::read::Observer for Panicking {
    fn on_call(&self, _: &outcome_hip4_client::read::Call<'_>) {
        panic!("metrics bug");
    }
}

#[test]
fn a_panicking_observer_cannot_lose_a_signed_result() {
    use std::sync::Arc;

    let (url, task) = server(vec![
        json!({"status":"ok","response":{"type":"outcomeDeploy","data":{"outcome":77}}}),
    ]);
    let client = ExchangeClient::with_endpoint(Chain::Testnet, url)
        .unwrap()
        .with_observer(Arc::new(Panicking));
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let response = client
        .submit(&register(), Context::new(1), signer_of(&key), |d| {
            Ok(sign(&key, d))
        })
        .unwrap();
    assert_eq!(
        outcome_hip4_client::deploy_acceptance(&register(), &response),
        Some(outcome_hip4_client::DeployAcceptance::Assigned(77))
    );
    task.join().unwrap();
}

#[test]
fn a_reply_cut_off_mid_body_is_unconfirmed_and_failed() {
    use outcome_hip4_client::read::CallResult;
    use std::sync::Arc;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(&socket);
        let mut line = String::new();
        let mut len = 0;
        loop {
            line.clear();
            reader.read_line(&mut line).unwrap();
            if line == "\r\n" {
                break;
            }
            if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                len = value.trim().parse().unwrap();
            }
        }
        reader.read_exact(&mut vec![0; len]).unwrap();
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n{\"status\":")
            .unwrap();
    });
    let recorder = Arc::new(Recorder::default());
    let client = ExchangeClient::with_endpoint(Chain::Testnet, url)
        .unwrap()
        .with_observer(recorder.clone());
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    assert!(matches!(
        client.submit(&register(), Context::new(11), signer_of(&key), |d| Ok(
            sign(&key, d)
        )),
        Err(ExchangeError::Unconfirmed { nonce: 11, .. })
    ));
    assert_eq!(
        *recorder.0.lock().unwrap(),
        vec![(KIND.to_owned(), CallResult::Failed)]
    );
    task.join().unwrap();
}

#[test]
fn settle_and_activation_carry_their_own_labels() {
    use outcome_hip4_client::read::CallResult;
    use outcome_hip4_deployer::DeployerActivation;
    use std::sync::Arc;

    let ack = json!({"status":"ok","response":{"type":"default"}});
    let (url, task) = server(vec![ack.clone(), ack]);
    let recorder = Arc::new(Recorder::default());
    let client = ExchangeClient::with_endpoint(Chain::Testnet, url)
        .unwrap()
        .with_observer(recorder.clone());
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer = signer_of(&key);
    let settle = OutcomeDeploy::settle_outcome(
        Venue::new("abc").unwrap(),
        &SettleableOutcome {
            outcome: 41,
            name: "template:example".into(),
            description: String::new(),
            side_names: vec!["Yes".into(), "No".into()],
        },
        settle_fraction("1").unwrap(),
    )
    .unwrap();
    client
        .submit(&settle, Context::new(1), signer, |d| Ok(sign(&key, d)))
        .unwrap();
    client
        .submit_activation(
            &DeployerActivation::Activate(Venue::new("abc").unwrap()),
            Context::new(2),
            signer,
            |d| Ok(sign(&key, d)),
        )
        .unwrap();
    assert_eq!(
        *recorder.0.lock().unwrap(),
        vec![
            ("settleOutcome".to_owned(), CallResult::Success),
            ("activateOutcomeDeployer".to_owned(), CallResult::Success),
        ]
    );
    task.join().unwrap();
}

/// Accepts one request, reads it fully, and answers with `status_line` and `body`.
fn answering(status_line: &'static str, body: Value) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(&socket);
        let mut line = String::new();
        let mut len = 0;
        loop {
            line.clear();
            reader.read_line(&mut line).unwrap();
            if line == "\r\n" {
                break;
            }
            if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                len = value.trim().parse().unwrap();
            }
        }
        reader.read_exact(&mut vec![0; len]).unwrap();
        let body = body.to_string();
        write!(
            socket,
            "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    });
    (url, task)
}

#[test]
fn an_err_body_on_a_gateway_error_is_unconfirmed_end_to_end() {
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    for (status, nonce) in [("502 Bad Gateway", 20), ("429 Too Many Requests", 21)] {
        let (url, task) = answering(status, json!({"status":"err","response":"upstream"}));
        let client = ExchangeClient::with_endpoint(Chain::Testnet, url).unwrap();
        assert!(matches!(
            client.submit(&register(), Context::new(nonce), signer_of(&key), |d| Ok(sign(&key, d))),
            Err(ExchangeError::Unconfirmed { nonce: n, .. }) if n == nonce
        ));
        task.join().unwrap();
    }
    let (url, task) = answering(
        "400 Bad Request",
        json!({"status":"err","response":"bad venue"}),
    );
    let client = ExchangeClient::with_endpoint(Chain::Testnet, url).unwrap();
    assert!(matches!(
        client.submit(&register(), Context::new(22), signer_of(&key), |d| Ok(sign(&key, d))),
        Err(ExchangeError::Rejected(reason)) if reason == "bad venue"
    ));
    task.join().unwrap();
}

#[test]
fn deploy_acceptance_is_only_for_registrations() {
    let settle = OutcomeDeploy::settle_outcome(
        Venue::new("abc").unwrap(),
        &SettleableOutcome {
            outcome: 41,
            name: "n".into(),
            description: String::new(),
            side_names: vec!["Yes".into(), "No".into()],
        },
        settle_fraction("1").unwrap(),
    )
    .unwrap();
    let typed = json!({"type":"outcomeDeploy","data":{"outcome":41}});
    assert_eq!(
        outcome_hip4_client::deploy_acceptance(&settle, &typed),
        None
    );
    assert_eq!(
        outcome_hip4_client::deploy_acceptance(&register(), &typed),
        Some(outcome_hip4_client::DeployAcceptance::Assigned(41))
    );
}

#[test]
fn exchange_clients_clone_cheaply() {
    let client = ExchangeClient::new(Chain::Testnet).unwrap();
    let _copy = client.clone();
}

#[cfg(feature = "async")]
#[tokio::test]
async fn an_async_err_body_on_a_gateway_error_is_unconfirmed_end_to_end() {
    use outcome_hip4_client::AsyncExchangeClient;

    let (url, task) = answering(
        "503 Service Unavailable",
        json!({"status":"err","response":"x"}),
    );
    let client = AsyncExchangeClient::with_endpoint(Chain::Testnet, url).unwrap();
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    assert!(matches!(
        client
            .submit(
                &register(),
                Context::new(23),
                signer_of(&key),
                async |d| Ok(sign(&key, d))
            )
            .await,
        Err(ExchangeError::Unconfirmed { nonce: 23, .. })
    ));
    task.join().unwrap();
}

#[cfg(feature = "async")]
#[tokio::test]
async fn an_async_mismatched_presignature_sends_and_reports_nothing() {
    use outcome_hip4_client::AsyncExchangeClient;
    use std::sync::Arc;

    let recorder = Arc::new(Recorder::default());
    let client = AsyncExchangeClient::with_endpoint(Chain::Testnet, "http://127.0.0.1:9/exchange")
        .unwrap()
        .with_observer(recorder.clone());
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer = signer_of(&key);
    let other_nonce = sign(
        &key,
        outcome_hip4_signing::l1_action_digest(&register(), Context::new(2), Chain::Testnet)
            .unwrap(),
    );
    assert!(matches!(
        client
            .submit_signed(&register(), Context::new(1), signer, other_nonce.clone())
            .await,
        Err(ExchangeError::Signing(_))
    ));
    assert!(matches!(
        client
            .submit_signed(&register(), Context::new(2), Address::ZERO, other_nonce)
            .await,
        Err(ExchangeError::Signing(_))
    ));
    assert!(recorder.0.lock().unwrap().is_empty());
}

#[test]
fn a_refused_connection_is_not_sent_and_reported_as_failed() {
    use outcome_hip4_client::read::CallResult;
    use std::sync::Arc;

    // Bind then drop, so the port is closed and the connection is refused.
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let recorder = Arc::new(Recorder::default());
    let client = ExchangeClient::with_endpoint(Chain::Testnet, format!("http://127.0.0.1:{port}"))
        .unwrap()
        .with_observer(recorder.clone());
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    assert!(matches!(
        client.submit(&register(), Context::new(30), signer_of(&key), |d| Ok(
            sign(&key, d)
        )),
        Err(ExchangeError::NotSent { nonce: 30, .. })
    ));
    assert_eq!(
        *recorder.0.lock().unwrap(),
        vec![(KIND.to_owned(), CallResult::Failed)]
    );
}

#[test]
fn a_blocking_reply_over_one_mib_is_unconfirmed_and_failed() {
    use outcome_hip4_client::read::CallResult;
    use std::sync::Arc;

    let (url, _task) = server(vec![
        json!({"status":"ok","response":{"type":"default","pad":"x".repeat(1 << 20)}}),
    ]);
    let recorder = Arc::new(Recorder::default());
    let client = ExchangeClient::with_endpoint(Chain::Testnet, url)
        .unwrap()
        .with_observer(recorder.clone());
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    assert!(matches!(
        client.submit(&register(), Context::new(31), signer_of(&key), |d| Ok(
            sign(&key, d)
        )),
        Err(ExchangeError::Unconfirmed { nonce: 31, .. })
    ));
    assert_eq!(
        *recorder.0.lock().unwrap(),
        vec![(KIND.to_owned(), CallResult::Failed)]
    );
}

#[test]
fn may_send_joins_published_grants_to_operations() {
    use outcome_hip4_core::DeployerEntry;

    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let agent = signer_of(&key);
    let entry = DeployerEntry {
        deployer: "0xabc".into(),
        venue: "abc".into(),
        sub_deployers: Some(vec![(
            "registerStandaloneOutcomeFromTemplate".into(),
            vec![format!("{agent:#x}").to_uppercase().replace("0X", "0x")],
        )]),
    };
    assert!(outcome_hip4_client::may_send(&entry, agent, &register()));
    assert!(!outcome_hip4_client::may_send(
        &entry,
        Address::ZERO,
        &register()
    ));
    let grants = OutcomeDeploy::set_sub_deployers(
        Venue::new("abc").unwrap(),
        vec![outcome_hip4_deployer::SubDeployerEntry::grant(
            outcome_hip4_deployer::SubDeployerVariant::SettleOutcome,
            agent,
        )],
    )
    .unwrap();
    assert!(!outcome_hip4_client::may_send(&entry, agent, &grants));
    let deployer = Address::repeat_byte(0xde);
    let owned = DeployerEntry {
        deployer: format!("{deployer:#x}"),
        ..entry.clone()
    };
    assert!(
        outcome_hip4_client::may_send(&owned, deployer, &grants),
        "the deployer may send anything, setSubDeployers included"
    );
    let elsewhere = DeployerEntry {
        venue: "xyz".into(),
        ..owned
    };
    assert!(
        !outcome_hip4_client::may_send(&elsewhere, deployer, &register()),
        "an entry for another venue grants nothing"
    );
}

#[cfg(feature = "async")]
#[tokio::test]
async fn async_futures_are_send_and_a_failing_signer_sends_nothing() {
    use outcome_hip4_client::{AsyncExchangeClient, read::AsyncInfoClient};
    use std::sync::Arc;

    fn assert_send<T: Send>(_: &T) {}

    let recorder = Arc::new(Recorder::default());
    let client = AsyncExchangeClient::with_endpoint(Chain::Testnet, "http://127.0.0.1:9/exchange")
        .unwrap()
        .with_observer(recorder.clone());
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let action = register();
    let custody = async |digest: B256| -> Result<Signature, outcome_hip4_client::SignerError> {
        tokio::task::yield_now().await;
        Ok(sign(&key, digest))
    };
    let future = client.submit(&action, Context::new(1), signer_of(&key), custody);
    assert_send(&future);
    drop(future);
    let info = AsyncInfoClient::new("http://127.0.0.1:9/info").unwrap();
    let read = info.outcome_meta();
    assert_send(&read);
    drop(read);

    let declined = client
        .submit(&action, Context::new(2), signer_of(&key), async |_| {
            Err("custody declined".into())
        })
        .await;
    assert!(matches!(declined, Err(ExchangeError::Signer(_))));
    assert!(recorder.0.lock().unwrap().is_empty());
}

#[cfg(feature = "async")]
#[tokio::test]
async fn an_async_reply_cut_off_mid_body_is_failed_and_panics_are_contained() {
    use outcome_hip4_client::{AsyncExchangeClient, read::CallResult};
    use std::sync::Arc;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(&socket);
        let mut line = String::new();
        let mut len = 0;
        loop {
            line.clear();
            reader.read_line(&mut line).unwrap();
            if line == "\r\n" {
                break;
            }
            if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                len = value.trim().parse().unwrap();
            }
        }
        reader.read_exact(&mut vec![0; len]).unwrap();
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n{\"status\":")
            .unwrap();
    });
    let recorder = Arc::new(Recorder::default());
    let client = AsyncExchangeClient::with_endpoint(Chain::Testnet, url)
        .unwrap()
        .with_observer(recorder.clone());
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    assert!(matches!(
        client
            .submit(
                &register(),
                Context::new(32),
                signer_of(&key),
                async |d| Ok(sign(&key, d))
            )
            .await,
        Err(ExchangeError::Unconfirmed { nonce: 32, .. })
    ));
    assert_eq!(
        *recorder.0.lock().unwrap(),
        vec![(KIND.to_owned(), CallResult::Failed)]
    );
    task.join().unwrap();

    let (url, task) = server(vec![json!({"status":"ok","response":{"type":"default"}})]);
    let client = AsyncExchangeClient::with_endpoint(Chain::Testnet, url)
        .unwrap()
        .with_observer(Arc::new(Panicking));
    assert!(
        client
            .submit(
                &register(),
                Context::new(33),
                signer_of(&key),
                async |d| Ok(sign(&key, d))
            )
            .await
            .is_ok()
    );
    task.join().unwrap();
}

#[test]
fn an_unbuildable_request_is_not_sent() {
    let client = ExchangeClient::with_endpoint(Chain::Testnet, "not a url").unwrap();
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    assert!(matches!(
        client.submit(&register(), Context::new(40), signer_of(&key), |d| Ok(
            sign(&key, d)
        )),
        Err(ExchangeError::NotSent { nonce: 40, .. })
    ));
}

/// Answers the first request on a kept-alive connection, then reads the second and closes
/// without replying: the second request was written, so it must not be `NotSent`.
#[test]
fn a_request_lost_on_a_reused_connection_is_unconfirmed() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(socket.try_clone().unwrap());
        let mut writer = socket;
        for round in 0..2 {
            let mut line = String::new();
            let mut len = 0;
            loop {
                line.clear();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                    len = value.trim().parse().unwrap();
                }
            }
            reader.read_exact(&mut vec![0; len]).unwrap();
            if round == 0 {
                let body = r#"{"status":"ok","response":{"type":"default"}}"#;
                write!(
                    writer,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        }
    });
    let client = ExchangeClient::with_endpoint(Chain::Testnet, url).unwrap();
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer = signer_of(&key);
    client
        .submit(&register(), Context::new(41), signer, |d| Ok(sign(&key, d)))
        .unwrap();
    assert!(matches!(
        client.submit(&register(), Context::new(42), signer, |d| Ok(sign(&key, d))),
        Err(ExchangeError::Unconfirmed { nonce: 42, .. })
    ));
    task.join().unwrap();
}

#[test]
fn deploy_acceptance_ignores_grants_and_question_settlement() {
    let grants = OutcomeDeploy::set_sub_deployers(
        Venue::new("abc").unwrap(),
        vec![outcome_hip4_deployer::SubDeployerEntry::grant(
            outcome_hip4_deployer::SubDeployerVariant::SettleOutcome,
            Address::ZERO,
        )],
    )
    .unwrap();
    let settle_question = outcome_hip4_deployer::settle_question(
        Venue::new("abc").unwrap(),
        &outcome_hip4_deployer::QuestionToSettle {
            question: 1,
            name: "q".into(),
            description: String::new(),
            named_outcomes: vec![2],
            settled_named_outcomes: vec![],
        },
        &[SettleableOutcome {
            outcome: 2,
            name: "o".into(),
            description: String::new(),
            side_names: vec!["Yes".into(), "No".into()],
        }],
        2,
    )
    .unwrap();
    let typed = json!({"type":"outcomeDeploy","data":{"outcome":9}});
    assert_eq!(
        outcome_hip4_client::deploy_acceptance(&grants, &typed),
        None
    );
    assert_eq!(
        outcome_hip4_client::deploy_acceptance(&settle_question, &typed),
        None
    );
}

#[cfg(feature = "async")]
#[tokio::test]
async fn an_async_refused_connection_is_not_sent() {
    use outcome_hip4_client::{AsyncExchangeClient, read::CallResult};
    use std::sync::Arc;

    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let recorder = Arc::new(Recorder::default());
    let client =
        AsyncExchangeClient::with_endpoint(Chain::Testnet, format!("http://127.0.0.1:{port}"))
            .unwrap()
            .with_observer(recorder.clone());
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    assert!(matches!(
        client
            .submit(
                &register(),
                Context::new(43),
                signer_of(&key),
                async |d| Ok(sign(&key, d))
            )
            .await,
        Err(ExchangeError::NotSent { nonce: 43, .. })
    ));
    assert_eq!(
        *recorder.0.lock().unwrap(),
        vec![(KIND.to_owned(), CallResult::Failed)]
    );
}
