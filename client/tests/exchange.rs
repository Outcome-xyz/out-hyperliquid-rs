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
