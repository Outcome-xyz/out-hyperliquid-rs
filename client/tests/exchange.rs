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
fn partial_execution_reconciles_after_canceling_remainder() {
    use outcome_hip4_client::{
        read::Side,
        trading::{Direction, LimitOrder, OrderId, OrderReceipt},
    };
    let fixture: Value =
        serde_json::from_str(include_str!("../../docs/parity/orders.json")).unwrap();
    let default = &fixture["vectors"][0];
    assert_eq!(default["name"], "default");
    let cloid = fixture["clientId"].as_str().unwrap().parse().unwrap();
    let oid = 66_405_125_062_u64;
    let snapshot = |status| {
        json!({"status":"order","order":{"status":status,"statusTimestamp":3,
        "order":{"coin":"#275900","side":"B","limitPx":"0.51","sz":"7.0","origSz":"20.0",
        "oid":oid,"timestamp":1,"cloid":format!("{cloid:#x}")}}})
    };
    let (url, task) = server(vec![
        default["response"].clone(),
        snapshot("open"),
        json!({"status":"ok","response":{"type":"cancel","data":{"statuses":["success"]}}}),
        snapshot("canceled"),
        json!([{"oid":oid,"coin":"#275900","px":"0.51","sz":"13.0","fee":"0.0","feeToken":"USDC","tid":4,"side":"B","time":2}]),
        json!({"balances":[{"coin":"+275900","total":"13.0","hold":"0.0","entryNtl":"6.63"}]}),
    ]);
    let client = ExchangeClient::with_endpoint(Chain::Testnet, &url).unwrap();
    let info = InfoClient::new(&url).unwrap();
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer =
        Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
    let owner = Address::repeat_byte(2);
    let id = OrderId::new(27_590, Side::First, cloid).unwrap();
    let order = LimitOrder::new(id, Direction::Buy, "0.51", 20.try_into().unwrap()).unwrap();
    let receipt = client
        .place_limit(
            &order,
            Context::new(fixture["nonce"].as_u64().unwrap()),
            signer,
            |d| {
                assert_eq!(
                    d,
                    outcome_hip4_signing::agent_digest(
                        Chain::Testnet,
                        default["connectionId"].as_str().unwrap().parse().unwrap()
                    )
                );
                Ok(sign(&key, d))
            },
        )
        .unwrap();
    assert!(
        matches!(receipt,OrderReceipt::PartiallyFilled{oid:actual,total_sz,avg_px} if actual==oid && total_sz=="13.0" && avg_px=="0.51")
    );
    let check_state = |state| {
        let s = info.order_status(owner, cloid).unwrap().unwrap();
        assert_eq!(s.order.oid, oid);
        assert_eq!(s.status, state);
        assert_eq!(s.order.orig_sz, "20.0");
        assert_eq!(s.order.sz, "7.0");
    };
    check_state("open");
    client
        .cancel_order(id, Context::new(2), signer, |d| Ok(sign(&key, d)))
        .unwrap();
    check_state("canceled");
    let fills = info.recent_outcome_fills(owner).unwrap();
    let [fill] = fills.as_slice() else {
        panic!("expected one fill")
    };
    assert_eq!(fill.oid, oid);
    assert_eq!(fill.px, "0.51");
    assert_eq!(fill.sz, "13.0");
    assert_eq!((&*fill.fee, &*fill.fee_token), ("0.0", "USDC"));
    let balances = info.outcome_balances(owner).unwrap();
    let [shares] = balances.as_slice() else {
        panic!("expected one outcome balance")
    };
    assert_eq!(shares.coin, "+275900");
    assert_eq!(shares.total, fill.sz);
    assert_eq!(shares.entry_ntl, "6.63");
    let requests = task.join().unwrap();
    assert_eq!(requests[0]["action"], default["action"]);
    assert_eq!(
        requests[2]["action"]["cancels"][0]["cloid"],
        format!("{cloid:#x}")
    );
}

#[test]
fn limit_time_in_force_matches_typescript_actions_and_signing_inputs() {
    use outcome_hip4_client::{
        read::Side,
        trading::{Direction, LimitOrder, OrderId, OrderReceipt, TimeInForce},
    };
    let fixture: Value =
        serde_json::from_str(include_str!("../../docs/parity/orders.json")).unwrap();
    let cloid = fixture["clientId"].as_str().unwrap().parse().unwrap();
    let ctx = Context::new(fixture["nonce"].as_u64().unwrap());
    let id = OrderId::new(27_590, Side::First, cloid).unwrap();
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer =
        Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
    for vector in fixture["vectors"].as_array().unwrap() {
        let name = vector["name"].as_str().unwrap();
        let order = LimitOrder::new(id, Direction::Buy, "0.51", 20.try_into().unwrap()).unwrap();
        let order = match name {
            "default" => order,
            "immediateOrCancel" => order.with_time_in_force(TimeInForce::ImmediateOrCancel),
            "postOnlyReject" | "postOnlyRest" => order.with_time_in_force(TimeInForce::PostOnly),
            _ => panic!("unhandled reference case {name}"),
        };
        let mut replies = vec![vector["response"].clone()];
        if name == "immediateOrCancel" {
            // The exchange cancels the seven unexecuted shares without a second write.
            replies.push(json!([]));
        }
        let (url, task) = server(replies);
        let client = ExchangeClient::with_endpoint(Chain::Testnet, &url).unwrap();
        let hash = vector["connectionId"].as_str().unwrap().parse().unwrap();
        let result = client.place_limit(&order, ctx, signer, |digest| {
            assert_eq!(
                digest,
                outcome_hip4_signing::agent_digest(Chain::Testnet, hash),
                "{name}"
            );
            Ok(sign(&key, digest))
        });
        let ts = &vector["typescriptResult"];
        match name {
            "default" | "immediateOrCancel" => {
                let OrderReceipt::PartiallyFilled {
                    oid,
                    total_sz,
                    avg_px,
                } = result.unwrap()
                else {
                    panic!("expected partial execution")
                };
                assert_eq!(oid.to_string(), ts["orderId"]);
                assert_eq!(total_sz, ts["shares"]);
                assert_eq!(avg_px, "0.51");
            }
            "postOnlyRest" => {
                let OrderReceipt::Resting { oid } = result.unwrap() else {
                    panic!("expected resting receipt")
                };
                assert_eq!(oid.to_string(), ts["orderId"]);
            }
            _ => assert!(
                matches!(result,Err(ExchangeError::Rejected(reason)) if reason == ts["error"])
            ),
        }
        if name == "immediateOrCancel" {
            let open = InfoClient::new(&url)
                .unwrap()
                .outcome_open_orders(Address::repeat_byte(2))
                .unwrap();
            assert!(open.is_empty());
        }
        let requests = task.join().unwrap();
        assert_eq!(
            requests
                .iter()
                .filter(|r| r.get("action").is_some())
                .count(),
            1
        );
        assert_eq!(requests[0]["action"], vector["action"], "{name}");
    }
}

#[test]
fn modify_order_matches_reference_and_reconciles_ambiguous_responses() {
    use outcome_hip4_client::{
        read::Side,
        trading::{Direction, LimitOrder, OrderId, OrderReceipt, TimeInForce},
    };
    let fixture: Value =
        serde_json::from_str(include_str!("../../docs/parity/orders.json")).unwrap();
    let reference = &fixture["modify"];
    let oid = reference["action"]["oid"].as_u64().unwrap();
    let replacement_id = fixture["clientId"].as_str().unwrap().parse().unwrap();
    let id = OrderId::new(27_590, Side::First, replacement_id).unwrap();
    let order = LimitOrder::new(id, Direction::Buy, "0.49", 21.try_into().unwrap())
        .unwrap()
        .with_time_in_force(TimeInForce::PostOnly);
    let status = |tag: &str, sz: &str| json!({"status":"order","order":{"status":tag,"statusTimestamp":3,"order":{"coin":"#275900","side":"B","limitPx":"0.49","sz":sz,"origSz":"21","oid":oid+1,"timestamp":2,"cloid":fixture["clientId"]}}});
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer =
        Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
    let owner = Address::repeat_byte(2);
    let (url, task) = server(vec![
        reference["response"].clone(),
        status("open", "21"),
        json!({"status":"ok","response":{"type":"cancel","data":{"statuses":["success"]}}}),
        status("canceled", "21"),
        json!({"status":"err","response":"original is no longer open"}),
        json!({"status":"ok","response":{"type":"order","data":{"statuses":[{"error":"would cross"}]}}}),
        json!({"status":"ok"}),
        json!({"status":"ok","response":{"type":"default"}}),
        json!({"status":"ok","response":{"type":"order","data":{"statuses":[]}}}),
        Value::Null,
    ]);
    let exchange = ExchangeClient::with_endpoint(Chain::Testnet, &url).unwrap();
    let info = InfoClient::new(&url).unwrap();
    let receipt = exchange
        .modify_order(
            oid,
            &order,
            Context::new(fixture["nonce"].as_u64().unwrap()),
            signer,
            |digest| {
                assert_eq!(
                    digest,
                    outcome_hip4_signing::agent_digest(
                        Chain::Testnet,
                        reference["connectionId"].as_str().unwrap().parse().unwrap()
                    )
                );
                Ok(sign(&key, digest))
            },
        )
        .unwrap();
    assert!(matches!(receipt,Some(OrderReceipt::Resting{oid:actual}) if actual==oid+1));
    let open = info.order_status(owner, replacement_id).unwrap().unwrap();
    assert_eq!(
        (
            open.status.as_str(),
            open.order.limit_px.as_str(),
            open.order.sz.as_str()
        ),
        ("open", "0.49", "21")
    );
    exchange
        .cancel_order(id, Context::new(2), signer, |d| Ok(sign(&key, d)))
        .unwrap();
    assert_eq!(
        info.order_status(owner, replacement_id)
            .unwrap()
            .unwrap()
            .status,
        "canceled"
    );
    let modify =
        |n| exchange.modify_order(oid, &order, Context::new(n), signer, |d| Ok(sign(&key, d)));
    for (n, message) in [(3, "original is no longer open"), (4, "would cross")] {
        assert!(matches!(modify(n),Err(ExchangeError::Rejected(reason)) if reason==message));
    }
    for n in [5, 6] {
        assert!(modify(n).unwrap().is_none());
    }
    for n in [7, 8] {
        assert!(matches!(modify(n),Err(ExchangeError::Unconfirmed{nonce,..}) if nonce==n));
    }
    let requests = task.join().unwrap();
    assert_eq!(requests[0]["action"], reference["action"]);
    assert_eq!(requests.len(), 10);
}

#[test]
fn batches_preserve_mixed_results_in_input_order() {
    use outcome_hip4_client::{
        read::Side,
        trading::{CancelTarget, Direction, LimitOrder, OrderId, OrderReceipt},
    };
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer =
        Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
    let submit = |d| Ok(sign(&key, d));
    let orders = [1, 2].map(|n| {
        LimitOrder::new(
            OrderId::new(27_590, Side::First, alloy_primitives::B128::repeat_byte(n)).unwrap(),
            Direction::Buy,
            "0.49",
            21.try_into().unwrap(),
        )
        .unwrap()
    });
    let targets = [20, 21].map(|oid| CancelTarget::new(27_590, Side::First, oid).unwrap());
    let reply =
        |kind, entries| json!({"status":"ok","response":{"type":kind,"data":{"statuses":entries}}});
    let (url, task) = server(vec![
        reply(
            "order",
            json!([{"error":"price rejected"},{"resting":{"oid":21}}]),
        ),
        reply("cancel", json!(["success",{"error":"already filled"}])),
        reply("order", json!([{"resting":{"oid":20}}])),
        reply("cancel", json!([null, "success"])),
    ]);
    let client = ExchangeClient::with_endpoint(Chain::Testnet, &url).unwrap();
    assert!(
        client
            .place_limits(&[], Context::new(1), signer, |_| panic!(
                "empty batch signed"
            ))
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        client.cancel_orders(&[], Context::new(1), signer, |_| panic!(
            "empty batch signed"
        )),
        Err(ExchangeError::InvalidOrder(_))
    ));
    let placed = client
        .place_limits(&orders, Context::new(1), signer, submit)
        .unwrap();
    assert!(
        matches!(&placed[..],[Err(ExchangeError::Rejected(msg)),Ok(OrderReceipt::Resting{oid:21})] if msg=="price rejected")
    );
    let canceled = client
        .cancel_orders(&targets, Context::new(2), signer, submit)
        .unwrap();
    assert!(
        matches!(&canceled[..],[Ok(()),Err(ExchangeError::Rejected(msg))] if msg=="already filled")
    );
    assert!(matches!(
        client.place_limits(&orders, Context::new(3), signer, submit),
        Err(ExchangeError::Unconfirmed { nonce: 3, .. })
    ));
    let uncertain = client
        .cancel_orders(&targets, Context::new(4), signer, submit)
        .unwrap();
    assert!(matches!(
        &uncertain[..],
        [Err(ExchangeError::Unconfirmed { nonce: 4, .. }), Ok(())]
    ));
    let requests = task.join().unwrap();
    assert_eq!(requests.len(), 4);
    assert_eq!(
        requests[0]["action"]["orders"][1]["c"],
        format!("{:#x}", alloy_primitives::B128::repeat_byte(2))
    );
    assert_eq!(
        requests[1]["action"],
        json!({"type":"cancel","cancels":[{"a":100_275_900,"o":20},{"a":100_275_900,"o":21}]})
    );
}

#[test]
fn schedule_refresh_clear_and_uncertain_refresh() {
    let fixture: Value =
        serde_json::from_str(include_str!("../../docs/parity/orders.json")).unwrap();
    let schedules = fixture["schedules"].as_array().unwrap();
    let ack = json!({"status":"ok","response":{"type":"default"}});
    let (url, task) = server(vec![
        ack.clone(),
        ack.clone(),
        ack,
        json!({"status":"err","response":"deadline too soon"}),
        json!({"status":"ok","response":{"type":"cancel"}}),
        Value::Null,
    ]);
    let client = ExchangeClient::with_endpoint(Chain::Testnet, &url).unwrap();
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer =
        Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
    for vector in schedules {
        let ctx = Context::new(vector["nonce"].as_u64().unwrap());
        client
            .schedule_cancel(vector["deadline"].as_u64(), ctx, signer, |digest| {
                assert_eq!(
                    digest,
                    outcome_hip4_signing::agent_digest(
                        Chain::Testnet,
                        vector["connectionId"].as_str().unwrap().parse().unwrap()
                    )
                );
                Ok(sign(&key, digest))
            })
            .unwrap();
    }
    let submit = |n| {
        client.schedule_cancel(Some(n + 10_000), Context::new(n), signer, |d| {
            Ok(sign(&key, d))
        })
    };
    assert!(matches!(submit(4),Err(ExchangeError::Rejected(s)) if s=="deadline too soon"));
    for n in [5, 6] {
        assert!(matches!(submit(n),Err(ExchangeError::Unconfirmed{nonce,..}) if nonce==n));
    }
    let requests = task.join().unwrap();
    assert_eq!(requests.len(), 6);
    for (req, vector) in requests.iter().zip(schedules) {
        assert_eq!(req["action"], vector["action"]);
    }
    assert!(requests[2]["action"].get("time").is_none());
}

#[test]
fn protected_orders_send_one_ioc_at_the_callers_bound() {
    use outcome_hip4_client::{
        read::Side,
        trading::{LimitOrder, OrderId, OrderReceipt},
    };
    let response =
        |status| json!({"status":"ok","response":{"type":"order","data":{"statuses":[status]}}});
    let (url, task) = server(vec![
        response(json!({"filled":{"oid":31,"totalSz":"20","avgPx":"0.50"}})),
        response(json!({"filled":{"oid":32,"totalSz":"7","avgPx":"0.50"}})),
        response(json!({"error":"IOC order could not immediately match"})),
        Value::Null,
    ]);
    let client = ExchangeClient::with_endpoint(Chain::Testnet, &url).unwrap();
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer =
        Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
    let size = 20.try_into().unwrap();
    let id = |n| OrderId::new(27_590, Side::First, alloy_primitives::B128::repeat_byte(n)).unwrap();
    assert!(LimitOrder::protected_buy(id(1), "0.501234", size).is_err());
    assert!(LimitOrder::protected_sell(id(2), "0.491234", size).is_err());
    let place =
        |order, n| client.place_limit(&order, Context::new(n), signer, |d| Ok(sign(&key, d)));
    assert!(
        matches!(place(LimitOrder::protected_buy(id(1),"0.51000",size).unwrap(),1),
        Ok(OrderReceipt::Filled {oid:31,total_sz,avg_px}) if total_sz=="20" && avg_px=="0.50")
    );
    assert!(
        matches!(place(LimitOrder::protected_sell(id(2),"0.49000",size).unwrap(),2),
        Ok(OrderReceipt::PartiallyFilled {oid:32,total_sz,avg_px}) if total_sz=="7" && avg_px=="0.50")
    );
    assert!(
        matches!(place(LimitOrder::protected_buy(id(3),"0.40",size).unwrap(),3),Err(ExchangeError::Rejected(reason)) if reason=="IOC order could not immediately match")
    );
    assert!(matches!(
        place(LimitOrder::protected_sell(id(4), "0.60", size).unwrap(), 4),
        Err(ExchangeError::Unconfirmed { nonce: 4, .. })
    ));
    let requests = task.join().unwrap();
    assert_eq!(requests.len(), 4);
    for (req, (n, buy, price)) in requests.iter().zip([
        (1, true, "0.51"),
        (2, false, "0.49"),
        (3, true, "0.4"),
        (4, false, "0.6"),
    ]) {
        assert_eq!(
            req["action"],
            json!({"type":"order","orders":[{"a":100_275_900,"b":buy,"p":price,"s":"20","r":false,"t":{"limit":{"tif":"Ioc"}},"c":format!("{:#x}",alloy_primitives::B128::repeat_byte(n))}],"grouping":"na"})
        );
    }
}

fn replacement_order(
    byte: u8,
    price: &str,
    shares: u64,
) -> outcome_hip4_client::trading::LimitOrder {
    use outcome_hip4_client::{
        read::Side,
        trading::{Direction, LimitOrder, OrderId, TimeInForce},
    };
    LimitOrder::new(
        OrderId::new(
            27_590,
            Side::First,
            alloy_primitives::B128::repeat_byte(byte),
        )
        .unwrap(),
        Direction::Buy,
        price,
        shares.try_into().unwrap(),
    )
    .unwrap()
    .with_time_in_force(TimeInForce::PostOnly)
}

#[test]
fn batch_modify_matches_reference_and_reconciles_replacement_id() {
    use outcome_hip4_client::trading::OrderReceipt;
    let fixture: Value =
        serde_json::from_str(include_str!("../../docs/parity/orders.json")).unwrap();
    let reference = &fixture["batchModify"];
    let oid = 66_405_125_062;
    let cid = |byte| alloy_primitives::B128::repeat_byte(byte);
    let amendments = [
        (oid, replacement_order(4, "0.49", 21)),
        (oid + 1, replacement_order(5, "0.47", 22)),
    ];
    let reply = |statuses| json!({"status":"ok","response":{"type":"batchModify","data":{"statuses":statuses}}});
    let (url, task) = server(vec![
        reply(json!([{"error":"original already canceled"},{"resting":{"oid":91}}])),
        json!({"status":"order","order":{"status":"open","statusTimestamp":3,"order":{"coin":"#275900","side":"B","limitPx":"0.47","sz":"22","origSz":"22","oid":91,"timestamp":2,"cloid":format!("{:#x}",cid(5))}}}),
        json!({"status":"ok","response":{"type":"default"}}),
        json!({"status":"ok"}),
        reply(json!([{"resting":{"oid":92}}])),
        reply(json!([null,{"filled":{"oid":93,"totalSz":"4","avgPx":"0.46"}}])),
        json!({"status":"err","response":"batch rejected"}),
        Value::Null,
    ]);
    let client = ExchangeClient::with_endpoint(Chain::Testnet, &url).unwrap();
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer =
        Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
    let first = client
        .modify_orders(&amendments, Context::new(1), signer, |digest| {
            assert_eq!(
                digest,
                outcome_hip4_signing::agent_digest(
                    Chain::Testnet,
                    reference["connectionId"].as_str().unwrap().parse().unwrap()
                )
            );
            Ok(sign(&key, digest))
        })
        .unwrap()
        .unwrap();
    assert!(
        matches!(&first[..],[Err(ExchangeError::Rejected(s)),Ok(OrderReceipt::Resting{oid:91})] if s=="original already canceled")
    );
    let status = InfoClient::new(&url)
        .unwrap()
        .order_status(Address::repeat_byte(2), cid(5))
        .unwrap()
        .unwrap();
    assert_eq!(status.order.oid, 91);
    assert_eq!(
        (
            status.status.as_str(),
            status.order.limit_px.as_str(),
            status.order.sz.as_str()
        ),
        ("open", "0.47", "22")
    );
    let submit = |nonce| {
        client.modify_orders(&amendments, Context::new(nonce), signer, |d| {
            Ok(sign(&key, d))
        })
    };
    for n in [2, 3] {
        assert!(submit(n).unwrap().is_none());
    }
    assert!(matches!(
        submit(4),
        Err(ExchangeError::Unconfirmed { nonce: 4, .. })
    ));
    let entries = submit(5).unwrap().unwrap();
    assert!(matches!(
        &entries[..],
        [
            Err(ExchangeError::Unconfirmed { nonce: 5, .. }),
            Ok(OrderReceipt::PartiallyFilled { oid: 93, .. })
        ]
    ));
    assert!(matches!(submit(6),Err(ExchangeError::Rejected(s)) if s=="batch rejected"));
    assert!(matches!(
        submit(7),
        Err(ExchangeError::Unconfirmed { nonce: 7, .. })
    ));
    let requests = task.join().unwrap();
    assert_eq!(requests.len(), 8);
    assert_eq!(requests[0]["action"], reference["action"]);
    assert_eq!(requests[1]["oid"], format!("{:#x}", cid(5)));
}

#[test]
fn batch_modify_validates_before_signing() {
    use outcome_hip4_client::trading::LimitOrder;
    let client = ExchangeClient::with_endpoint(Chain::Testnet, "http://127.0.0.1:1").unwrap();
    let signer = Address::ZERO;
    let no_write = |items: &[(u64, LimitOrder)]| {
        client.modify_orders(items, Context::new(8), signer, |_| {
            panic!("unexpected signer call")
        })
    };
    assert!(no_write(&[]).unwrap().unwrap().is_empty());
    assert!(matches!(
        no_write(&[
            (1, replacement_order(4, "0.49", 21)),
            (1, replacement_order(5, "0.47", 22))
        ]),
        Err(ExchangeError::InvalidOrder(_))
    ));
    assert!(matches!(
        no_write(&[
            (1, replacement_order(4, "0.49", 21)),
            (2, replacement_order(4, "0.47", 22))
        ]),
        Err(ExchangeError::InvalidOrder(_))
    ));
}

#[test]
fn native_market_orders_match_typescript_wire_and_signatures() {
    use outcome_hip4_client::{
        read::Side,
        trading::{Direction, OrderId, OrderReceipt},
    };
    let fixture: Value =
        serde_json::from_str(include_str!("../../docs/parity/orders.json")).unwrap();
    let vectors = fixture["market"].as_array().unwrap();
    let (url, task) = server(vectors.iter().map(|v| v["response"].clone()).collect());
    let client = ExchangeClient::with_endpoint(Chain::Testnet, &url).unwrap();
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer =
        Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
    let id = OrderId::new(
        27_590,
        Side::First,
        fixture["clientId"].as_str().unwrap().parse().unwrap(),
    )
    .unwrap();
    for v in vectors {
        let direction = match v["name"].as_str().unwrap() {
            "buyFull" | "unmatched" => Direction::Buy,
            "sellPartial" => Direction::Sell,
            other => panic!("unexpected market fixture {other}"),
        };
        let result = client.place_market(
            id,
            direction,
            20.try_into().unwrap(),
            Context::new(1),
            signer,
            |digest| {
                assert_eq!(
                    digest,
                    outcome_hip4_signing::agent_digest(
                        Chain::Testnet,
                        v["connectionId"].as_str().unwrap().parse().unwrap()
                    )
                );
                Ok(sign(&key, digest))
            },
        );
        match v["name"].as_str().unwrap() {
            "buyFull" => assert!(
                matches!(result, Ok(OrderReceipt::Filled { total_sz, avg_px, .. }) if total_sz=="20" && avg_px=="0.50")
            ),
            "sellPartial" => assert!(
                matches!(result, Ok(OrderReceipt::PartiallyFilled { total_sz, avg_px, .. }) if total_sz=="7" && avg_px=="0.48")
            ),
            _ => assert!(
                matches!(result, Err(ExchangeError::Rejected(reason)) if reason=="Market order could not immediately match")
            ),
        }
    }
    let requests = task.join().unwrap();
    assert_eq!(requests.len(), 3);
    for (req, vector) in requests.iter().zip(vectors) {
        assert_eq!(req["action"], vector["action"]);
    }
}

#[test]
fn decimal_limit_batch_matches_typescript_preflight_and_signature() {
    use outcome_hip4_client::{
        read::Side,
        trading::{Direction, NotionalCheck, OrderId, OrderReceipt, OrderSizing},
    };
    let fixture: Value =
        serde_json::from_str(include_str!("../../docs/parity/orders.json")).unwrap();
    let v = &fixture["sizing"];
    let (url, task) = server(vec![
        json!({"status":"ok","response":{"type":"order","data":{"statuses":v["statuses"]}}}),
    ]);
    let client = ExchangeClient::with_endpoint(Chain::Testnet, &url).unwrap();
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer =
        Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
    let sizing = OrderSizing::new("1.25").unwrap();
    let order = |byte, price, amount, check| {
        sizing.limit(
            OrderId::new(
                27_590,
                Side::First,
                alloy_primitives::B128::repeat_byte(byte),
            )
            .unwrap(),
            Direction::Buy,
            price,
            amount,
            check,
        )
    };
    let orders = [
        order(1, "0.499994", "2.5", NotionalCheck::LimitPrice),
        order(2, "0.499995", "2.5000", NotionalCheck::LimitPrice),
        order(3, "0.75", "4.999", NotionalCheck::MarkPrice("0.75")),
        order(4, "0.123456", "0.010", NotionalCheck::Skip),
    ];
    let results = client
        .place_checked_limits(orders, Context::new(1), signer, |digest| {
            assert_eq!(
                digest,
                outcome_hip4_signing::agent_digest(
                    Chain::Testnet,
                    v["connectionId"].as_str().unwrap().parse().unwrap()
                )
            );
            Ok(sign(&key, digest))
        })
        .unwrap();
    assert_eq!(
        json!(results.iter().map(Result::is_ok).collect::<Vec<_>>()),
        v["accepted"]
    );
    assert!(
        matches!(&results[..], [Err(ExchangeError::InvalidOrder(_)),Ok(OrderReceipt::Filled { total_sz,.. }),Err(ExchangeError::InvalidOrder(_)),Ok(OrderReceipt::Resting { .. })] if total_sz=="2.5")
    );
    assert_eq!(task.join().unwrap()[0]["action"], v["action"]);
    let invalid = order(1, "1.000001", "100", NotionalCheck::Skip);
    assert!(matches!(
        &client
            .place_checked_limits([invalid], Context::new(2), signer, |_| panic!(
                "unexpected signature"
            ))
            .unwrap()[..],
        [Err(ExchangeError::InvalidOrder(_))]
    ));
    for mark in ["0.001", "0.999"] {
        assert!(order(1, "0.5", "125", NotionalCheck::MarkPrice(mark)).is_ok());
        assert!(order(1, "0.5", "124.999", NotionalCheck::MarkPrice(mark)).is_err());
    }
    assert!(OrderSizing::new("0.99").is_err());
    assert!(order(1, "0.5", "0", NotionalCheck::Skip).is_err());
}

#[test]
fn market_decimal_preserves_fractional_sizes() {
    use outcome_hip4_client::{
        read::Side,
        trading::{Direction, OrderId, OrderReceipt},
    };
    let (url, task) = server(vec![
        json!({"status":"ok","response":{"type":"order","data":{"statuses":[{"filled":{"oid":7,"totalSz":"0.00000001","avgPx":"0.5"}}]}}}),
    ]);
    let client = ExchangeClient::with_endpoint(Chain::Testnet, &url).unwrap();
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer =
        Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
    let id = OrderId::new(1, Side::First, alloy_primitives::B128::repeat_byte(1)).unwrap();
    let place = |sz| {
        client.place_market_decimal(id, Direction::Sell, sz, Context::new(1), signer, |d| {
            Ok(sign(&key, d))
        })
    };
    assert!(matches!(place("0"), Err(ExchangeError::InvalidOrder(_))));
    assert!(matches!(
        place("0.00000002000"),
        Ok(OrderReceipt::PartiallyFilled { oid: 7, .. })
    ));
    assert_eq!(
        task.join().unwrap()[0]["action"]["orders"][0]["s"],
        "0.00000002"
    );
}

#[test]
fn builder_batch_matches_typescript_and_rejects_mixed_fees_before_signing() {
    use outcome_hip4_client::{
        read::Side,
        trading::{BuilderFee, Direction, LimitOrder, OrderId},
    };
    let fixture: Value =
        serde_json::from_str(include_str!("../../docs/parity/orders.json")).unwrap();
    let v = &fixture["builder"];
    let builder = Address::repeat_byte(0xab);
    let sub = Address::repeat_byte(0xcd);
    let fee = BuilderFee::new(builder, 25)
        .with_splits(&[(sub, 50_000)])
        .unwrap();
    for invalid in [
        vec![(sub, 0)],
        vec![(sub, 1); 6],
        vec![(sub, 100_000), (builder, 1)],
    ] {
        assert!(fee.clone().with_splits(&invalid).is_err());
    }
    let reply =
        |statuses| json!({"status":"ok","response":{"type":"order","data":{"statuses":statuses}}});
    let (url, task) = server(vec![
        reply(json!([{"resting":{"oid":1}},{"resting":{"oid":2}}])),
        reply(json!([{"resting":{"oid":3}}])),
    ]);
    let client = ExchangeClient::with_endpoint(Chain::Testnet, &url)
        .unwrap()
        .with_builder_fee(Some(fee.clone()));
    let order = |byte| {
        LimitOrder::new(
            OrderId::new(
                27_590,
                Side::First,
                alloy_primitives::B128::repeat_byte(byte),
            )
            .unwrap(),
            Direction::Buy,
            "0.51",
            20.try_into().unwrap(),
        )
        .unwrap()
    };
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer =
        Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
    let invalid = fee
        .clone()
        .with_splits(&[(sub, 0)])
        .map(|config| order(2).with_builder_fee(config));
    assert!(matches!(
        client.place_checked_limits(
            [Ok(order(1)), invalid],
            Context::new(1),
            signer,
            |_| panic!("unexpected signature")
        ),
        Err(ExchangeError::InvalidBuilder(_))
    ));
    let mixed = [
        order(1),
        order(2).with_builder_fee(fee.clone().with_rate(26)),
    ];
    assert!(matches!(
        client.place_limits(&mixed, Context::new(1), signer, |_| panic!(
            "unexpected signature"
        )),
        Err(ExchangeError::InvalidOrder(_))
    ));
    let orders = [order(1), order(2).with_builder_fee(fee.clone())];
    let receipts = client
        .place_limits(&orders, Context::new(1), signer, |digest| {
            assert_eq!(
                digest,
                outcome_hip4_signing::agent_digest(
                    Chain::Testnet,
                    v["connectionId"].as_str().unwrap().parse().unwrap()
                )
            );
            Ok(sign(&key, digest))
        })
        .unwrap();
    assert!(receipts.iter().all(Result::is_ok));
    let override_fee = fee.with_rate(7).with_splits(&[]).unwrap();
    client
        .place_limit(
            &order(3).with_builder_fee(override_fee),
            Context::new(2),
            signer,
            |d| Ok(sign(&key, d)),
        )
        .unwrap();
    let requests = task.join().unwrap();
    assert_eq!(requests[0]["action"], v["action"]);
    assert_eq!(
        requests[1]["action"]["builder"],
        json!({"b":format!("{builder:#x}"),"f":7})
    );
}

#[test]
fn wallet_builder_approval_and_readback_match_reference() {
    let v: Value = serde_json::from_str(include_str!("../../docs/parity/orders.json")).unwrap();
    let builder = Address::repeat_byte(0xab);
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let owner =
        Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
    for (chain, name) in [(Chain::Testnet, "testnet"), (Chain::Mainnet, "mainnet")] {
        let expected: B256 = v["approvals"][name].as_str().unwrap().parse().unwrap();
        let (url, task) = server(vec![
            json!({"status":"ok","response":{"type":"default"}}),
            json!("25"),
            json!([format!("{builder:#x}")]),
            json!({"status":"ok"}),
            json!(0),
        ]);
        let exchange = ExchangeClient::with_endpoint(chain, &url).unwrap();
        let info = InfoClient::new(&url).unwrap();
        assert!(matches!(
            exchange.approve_builder_fee(builder, 25, 1, Address::ZERO, |d| Ok(sign(&key, d))),
            Err(ExchangeError::Signing(_))
        ));
        exchange
            .approve_builder_fee(builder, 25, 1, owner, |d| {
                assert_eq!(d, expected);
                Ok(sign(&key, d))
            })
            .unwrap();
        assert_eq!(info.max_builder_fee(owner, builder).unwrap(), 25);
        assert_eq!(info.approved_builders(owner).unwrap(), vec![builder]);
        exchange
            .approve_builder_fee(builder, 0, 2, owner, |d| Ok(sign(&key, d)))
            .unwrap();
        assert_eq!(info.max_builder_fee(owner, builder).unwrap(), 0);
        let requests = task.join().unwrap();
        assert_eq!(
            requests[0]["action"],
            json!({"type":"approveBuilderFee","signatureChainId":chain.signature_chain_id(),"hyperliquidChain":chain.name(),"maxFeeRate":"0.025%","builder":format!("{builder:#x}"),"nonce":1})
        );
        assert_eq!(requests[0]["nonce"], 1);
        assert!(requests[0].get("vaultAddress").is_none());
        assert_eq!(
            requests[1],
            json!({"type":"maxBuilderFee","user":format!("{owner:#x}"),"builder":format!("{builder:#x}")})
        );
        assert_eq!(
            requests[2],
            json!({"type":"approvedBuilders","user":format!("{owner:#x}")})
        );
        assert_eq!(requests[3]["action"]["maxFeeRate"], "0%");
    }
}

#[test]
fn share_conversions_match_typescript_wire_and_signatures() {
    use outcome_hip4_client::trading::{
        MergeAmount::{All, Exact},
        ShareConversion::*,
    };
    let fixture: Value =
        serde_json::from_str(include_str!("../../docs/parity/orders.json")).unwrap();
    let vectors = fixture["conversions"].as_array().unwrap();
    let conversions = [
        SplitOutcome {
            outcome: 5,
            amount: "12.500",
        },
        MergeOutcome {
            outcome: 5,
            amount: Exact("10.000"),
        },
        MergeOutcome {
            outcome: 5,
            amount: All,
        },
        MergeQuestion {
            question: 3,
            amount: Exact("0.010"),
        },
        MergeQuestion {
            question: 3,
            amount: All,
        },
        NegateOutcome {
            question: 3,
            outcome: 5,
            amount: "20",
        },
    ];
    assert_eq!(vectors.len(), conversions.len());
    let (url, task) = server(vec![json!({"status":"ok"}); vectors.len()]);
    let client = ExchangeClient::with_endpoint(Chain::Testnet, &url).unwrap();
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer =
        Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
    for (action, v) in conversions.into_iter().zip(vectors) {
        client
            .convert_shares(action, Context::new(1), signer, |digest| {
                assert_eq!(
                    digest,
                    outcome_hip4_signing::agent_digest(
                        Chain::Testnet,
                        v["connectionId"].as_str().unwrap().parse().unwrap()
                    )
                );
                Ok(sign(&key, digest))
            })
            .unwrap();
    }
    for (req, v) in task.join().unwrap().iter().zip(vectors) {
        assert_eq!(req["action"], v["action"]);
    }
}

#[test]
fn share_conversions_validate_and_distinguish_rejection_from_uncertainty() {
    use outcome_hip4_client::trading::{MergeAmount, ShareConversion};
    let (url, task) = server(vec![
        json!({"status":"err","response":{"error":"insufficient paired shares"}}),
        Value::Null,
    ]);
    let client = ExchangeClient::with_endpoint(Chain::Testnet, &url).unwrap();
    for amount in ["0.000", "-1", "", "1e2", "1.2.3"] {
        let conversion = ShareConversion::MergeOutcome {
            outcome: 5,
            amount: MergeAmount::Exact(amount),
        };
        assert!(matches!(
            client.convert_shares(conversion, Context::new(1), Address::ZERO, |_| panic!(
                "unexpected signature"
            )),
            Err(ExchangeError::InvalidOrder(_))
        ));
    }
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer =
        Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
    let merge = |nonce| {
        client.convert_shares(
            ShareConversion::MergeOutcome {
                outcome: 5,
                amount: MergeAmount::All,
            },
            Context::new(nonce),
            signer,
            |d| Ok(sign(&key, d)),
        )
    };
    assert!(
        matches!(merge(2),Err(ExchangeError::Rejected(message)) if message=="insufficient paired shares")
    );
    assert!(matches!(
        merge(3),
        Err(ExchangeError::Unconfirmed { nonce: 3, .. })
    ));
    assert_eq!(task.join().unwrap().len(), 2);
}

#[test]
fn rounded_limit_price_matches_display_and_typescript_signature() {
    use outcome_hip4_client::{
        read::Side,
        trading::{Direction, LimitOrder, NotionalCheck, OrderId, OrderSizing},
    };
    let fixture: Value =
        serde_json::from_str(include_str!("../../docs/parity/orders.json")).unwrap();
    let cases = fixture["roundedLimits"].as_array().unwrap();
    let reply = json!({"status":"ok","response":{"type":"order","data":{"statuses":[{"resting":{"oid":1}}]}}});
    let (url, task) = server(vec![reply; cases.len()]);
    let client = ExchangeClient::with_endpoint(Chain::Testnet, &url).unwrap();
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer =
        Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
    let id = OrderId::new(27_590, Side::First, alloy_primitives::B128::repeat_byte(3)).unwrap();
    let sizing = OrderSizing::default();
    let prepare = |input| sizing.limit(id, Direction::Buy, input, "20", NotionalCheck::LimitPrice);
    for case in cases {
        let input = case["input"].as_str().unwrap();
        let order = prepare(input).unwrap();
        assert_eq!(
            order.price(),
            case["action"]["orders"][0]["p"].as_str().unwrap()
        );
        client
            .place_limit(&order, Context::new(1), signer, |digest| {
                assert_eq!(
                    digest,
                    outcome_hip4_signing::agent_digest(
                        Chain::Testnet,
                        case["connectionId"].as_str().unwrap().parse().unwrap()
                    )
                );
                Ok(sign(&key, digest))
            })
            .unwrap();
        let size = 20.try_into().unwrap();
        assert!(LimitOrder::new(id, Direction::Buy, input, size).is_err());
        assert!(LimitOrder::protected_buy(id, input, size).is_err());
        assert!(LimitOrder::protected_sell(id, input, size).is_err());
    }
    for (request, case) in task.join().unwrap().iter().zip(cases) {
        assert_eq!(request["action"], case["action"]);
    }
    for input in ["0", "0.000004", "1", "1.000001"] {
        assert!(
            sizing
                .limit(id, Direction::Buy, input, "20", NotionalCheck::Skip)
                .is_err()
        );
    }
}

#[test]
fn mixed_market_and_limit_batch_matches_typescript() {
    use outcome_hip4_client::{
        read::Side,
        trading::{
            BatchOrder, Direction, NotionalCheck, OrderId, OrderReceipt, OrderSizing, TimeInForce,
        },
    };
    let reference: Value =
        serde_json::from_str(include_str!("../../docs/parity/orders.json")).unwrap();
    let v = &reference["mixedBatch"];
    let (url, task) = server(vec![
        json!({"status":"ok","response":{"type":"order","data":{"statuses":v["statuses"]}}}),
    ]);
    let client = ExchangeClient::with_endpoint(Chain::Testnet, &url).unwrap();
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let signer =
        Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
    let id = |byte| {
        OrderId::new(
            27_590,
            Side::First,
            alloy_primitives::B128::repeat_byte(byte),
        )
        .unwrap()
    };
    let sizing = OrderSizing::default();
    assert_eq!(sizing.min_order_notional(), "1");
    assert_eq!(
        OrderSizing::new("10.500").unwrap().min_order_notional(),
        "10.5"
    );
    let limit = |byte, sz| {
        sizing
            .limit(
                id(byte),
                Direction::Buy,
                "0.51",
                sz,
                NotionalCheck::LimitPrice,
            )
            .map(|o| BatchOrder::from(&o.with_time_in_force(TimeInForce::PostOnly)))
    };
    let orders = [
        BatchOrder::market(id(1), Direction::Sell, "2.500"),
        limit(2, "1"),
        limit(3, "20"),
    ];
    let results = client
        .place_orders(orders, Context::new(1), signer, |d| {
            assert_eq!(
                d,
                outcome_hip4_signing::agent_digest(
                    Chain::Testnet,
                    v["connectionId"].as_str().unwrap().parse().unwrap()
                )
            );
            Ok(sign(&key, d))
        })
        .unwrap();
    assert_eq!(
        json!(results.iter().map(Result::is_ok).collect::<Vec<_>>()),
        v["accepted"]
    );
    assert!(matches!(
        &results[..],
        [
            Ok(OrderReceipt::PartiallyFilled { .. }),
            Err(ExchangeError::InvalidOrder(_)),
            Ok(OrderReceipt::Resting { .. })
        ]
    ));
    assert_eq!(task.join().unwrap()[0]["action"], v["action"]);
}

#[test]
fn portfolio_snapshots_and_activity_match_typescript() {
    let source = std::env::var_os("HIP4_PORTFOLIO_FIXTURE").map_or_else(
        || include_str!("../../docs/parity/portfolio.json").to_owned(),
        |p| std::fs::read_to_string(p).unwrap(),
    );
    let f: Value = serde_json::from_str(&source).unwrap();
    let s = &f["snapshot"];
    let replies = vec![
        json!({"balances":s["balances"]}),
        s["mids"].clone(),
        s["meta"].clone(),
        s["templates"].clone(),
        s["fills"].clone(),
        json!([{"hash":"0xabc","time":99,"delta":{"type":"transfer","newField":7}}]),
        json!({"balances":s["balances"]}),
        json!([]),
    ];
    let (url, task) = server(replies);
    let info = InfoClient::new(&url).unwrap();
    let user = Address::repeat_byte(3);
    let positions = info.position_updates(user).next().unwrap().unwrap();
    assert_eq!(serde_json::to_value(positions).unwrap(), f["positions"]);
    assert_eq!(
        serde_json::to_value(info.activity_by_time(user, 10, 200).unwrap()).unwrap(),
        f["activity"]
    );
    assert_eq!(info.ledger_updates(user).unwrap()[0].delta["newField"], 7);
    assert_eq!(
        info.spot_balances(user).unwrap().len(),
        s["balances"].as_array().unwrap().len()
    );
    assert!(info.open_orders(user).unwrap().is_empty());
    assert!(info.fills_by_time(user, 201, 200).is_err());
    let reqs = task.join().unwrap();
    assert_eq!(
        reqs[4],
        json!({"type":"userFillsByTime","user":format!("{user:#x}"),"startTime":10,"endTime":200,"aggregateByTime":true,"reversed":true,"dex":"ALL_DEXS"})
    );
    assert_eq!(
        reqs[5],
        json!({"type":"userNonFundingLedgerUpdates","user":format!("{user:#x}")})
    );
}
