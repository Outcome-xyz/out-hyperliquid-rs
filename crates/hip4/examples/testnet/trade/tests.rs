use super::*;
use serde_json::Value;
#[path = "../../../tests/support/http.rs"]
mod http;

fn orders() -> [Order; 2] {
    ["0.15", "0.14"].map(|p| Order::new(42, Side::First, p, 10.try_into().unwrap()).unwrap())
}

fn run_at(url: &str) -> Run {
    Run {
        info: InfoClient::new(url).unwrap(),
        exchange: ExchangeClient::with_endpoint(Chain::Testnet, url).unwrap(),
        signer: LocalSigner::from_slice(&[1; 32]).unwrap(),
        account: Address::repeat_byte(42),
        coin: "#420".into(),
        shares: 10.try_into().unwrap(),
        nonces: NonceCounter::new(),
    }
}

fn status(order: &Order, state: &str, remaining: &str) -> Value {
    json!({"status":"order", "order":{"status":state, "statusTimestamp":2, "order":{
        "coin":"#420", "side":"B", "limitPx":order.limit.price(), "origSz":"10", "sz":remaining,
        "cloid":format!("{:#x}",order.cloid), "oid":123,"timestamp":1
    }}})
}

fn cancel_ack() -> Value {
    json!({"status":"ok","response":{"type":"cancel","data":{"statuses":["success"]}}})
}

#[test]
fn cap_covers_both_legs_and_rejects_exponents() {
    let orders = orders();
    let size = 10.try_into().unwrap();
    assert!(budget(&orders, size, "2.90").is_ok());
    assert!(budget(&orders, size, "2.899").is_err());
    assert!(budget(&orders, size, "1e9").is_err());
}

#[test]
fn complete_lifecycle_checks_account_and_both_ids() {
    let mut orders = orders();
    let [first, second] = &orders;
    let (url, task) = http::server(vec![
        json!({"status":"ok","response":{"type":"order","data":{"statuses":[{"resting":{"oid":123}}]}}}),
        status(first, "open", "10"),
        json!({"status":"ok","response":{"type":"default"}}),
        status(second, "open", "10"),
        status(first, "canceled", "10"),
        cancel_ack(),
        status(second, "canceled", "10"),
        json!([status(first, "open", "10")["order"]["order"]]),
        json!([]),
    ]);
    let run = run_at(&url);
    run.lifecycle(&mut orders).unwrap();
    let requests = task.join().unwrap();
    assert_eq!(
        requests[0]["action"]["orders"][0]["t"]["limit"]["tif"],
        "Alo"
    );
    assert_eq!(requests[1]["user"], format!("{:#x}", run.account));
    assert_eq!(requests[2]["action"]["oid"], 123);
    assert_eq!(requests[2]["action"]["order"]["t"]["limit"]["tif"], "Alo");
    assert_eq!(
        requests[5]["action"]["cancels"][0]["cloid"],
        format!("{:#x}", orders[1].cloid)
    );
}

#[test]
fn lost_placement_reply_reconciles_then_cancels_partial_remainder() {
    let mut orders = orders();
    let first = &orders[0];
    let (url, task) = http::server(vec![
        Value::Null,
        json!({"status":"unknownOid"}),
        status(first, "open", "7"),
        cancel_ack(),
        status(first, "canceled", "7"),
    ]);
    let run = run_at(&url);
    assert!(run.lifecycle(&mut orders).is_err());
    assert!(orders[0].attempted);
    assert!(!orders[1].attempted);
    run.cleanup(&mut orders[0]).unwrap();
    let requests = task.join().unwrap();
    assert_eq!(
        requests
            .iter()
            .filter(|r| r.get("action").is_some())
            .count(),
        2
    );
    assert_eq!(requests[3]["action"]["type"], "cancelByCloid");
}

#[test]
fn open_partial_fill_stops_before_modify() {
    let mut orders = orders();
    let (url, task) = http::server(vec![
        json!({"status":"ok","response":{"type":"order","data":{"statuses":[{"resting":{"oid":123}}]}}}),
        status(&orders[0], "open", "7"),
    ]);
    assert!(
        run_at(&url)
            .lifecycle(&mut orders)
            .unwrap_err()
            .to_string()
            .contains("fill detected")
    );
    assert!(!orders[1].attempted);
    assert_eq!(task.join().unwrap().len(), 2);
}

#[test]
fn require_agent_to_belong_to_status_account() {
    let owner = Address::repeat_byte(42);
    let agent = Address::repeat_byte(11);
    let role = json!({"role":"agent","data":{"user":format!("{owner:#x}")}});
    let (url, task) = http::server(vec![role.clone(), role, json!({"role":"user"})]);
    let info = InfoClient::new(url).unwrap();
    verify_agent(&info, agent, owner).unwrap();
    assert!(verify_agent(&info, agent, agent).is_err());
    assert!(verify_agent(&info, owner, owner).is_err());
    assert_eq!(
        task.join().unwrap()[0],
        json!({"type":"userRole","user":format!("{agent:#x}")})
    );
}

#[test]
fn lost_cancel_reply_polls_without_sending_a_second_cancel() {
    let mut orders = orders();
    let order = &mut orders[1];
    let (url, task) = http::server(vec![
        Value::Null,
        status(order, "open", "10"),
        status(order, "canceled", "10"),
    ]);
    let run = run_at(&url);
    assert!(run.cancel(order).is_err());
    run.cleanup(order).unwrap();
    let requests = task.join().unwrap();
    assert_eq!(
        requests
            .iter()
            .filter(|r| r.get("action").is_some())
            .count(),
        1
    );
}

#[test]
fn discovery_rounds_down_and_sizes_both_buys_above_the_floor() {
    assert!(from_ask(42, Side::First, "0.00003").unwrap().is_none());
    for ask in ["0.00004", "0.31579", "0.99999"] {
        let plan = from_ask(42, Side::First, ask).unwrap().unwrap();
        let [first, second] = plan.prices.map(|p| p.parse::<BigDecimal>().unwrap());
        assert!(first < ask.parse::<BigDecimal>().unwrap() && second < first);
        let size = BigDecimal::from(plan.shares.get());
        assert!(&second * &size >= 1);
        assert!((first + second) * size <= 3);
    }
}

#[test]
fn held_funds_and_other_tokens_cannot_fund_a_buy() {
    let rows = serde_json::from_value::<Vec<_>>(json!([
        {"coin":"USDH","total":"2.3","hold":"1.1","entryNtl":"0"},
        {"coin":"USDC","total":"100","hold":"0","entryNtl":"0"}
    ]))
    .unwrap();
    assert!(check_balance(&rows, "USDH", &"1.2".parse().unwrap()).is_ok());
    assert!(check_balance(&rows, "USDH", &"1.21".parse().unwrap()).is_err());
    assert!(check_balance(&rows, "OTHER", &1.into()).is_err());
}
