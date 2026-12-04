//! Optional IOC buy and independent attribution readback.
use super::{
    Address, BigDecimal, Context, Duration, Instant, NonZeroU64, Order, OrderReceipt, Path, Result,
    Run, Side, TimeInForce, ToPrimitive, Write, check_balance, fs, json, thread,
};
use outcome_hip4::trading::{
    DEFAULT_BUILDER_FEE, OUTCOME_SUB_BUILDER, OUTCOME_SUB_BUILDER_SHARE, TESTNET_OUTCOME_BUILDER,
};
use serde_json::Value;

fn tagged(action: &Value) -> bool {
    let builder = &action["builder"];
    let address = |entry: &Value| entry["b"].as_str().and_then(|s| s.parse::<Address>().ok());
    address(builder) == Some(TESTNET_OUTCOME_BUILDER)
        && builder["f"].as_u64() == Some(u64::from(DEFAULT_BUILDER_FEE))
        && builder["s"].as_array().is_some_and(|splits| {
            splits.iter().any(|entry| {
                address(entry) == Some(OUTCOME_SUB_BUILDER)
                    && entry["s"].as_u64() == Some(u64::from(OUTCOME_SUB_BUILDER_SHARE))
            })
        })
}

fn tagged_transaction(tx: &Value, hash: &str, account: Address, cloid: super::B128) -> bool {
    tx["hash"].as_str() == Some(hash)
        && tx.get("error").is_some_and(Value::is_null)
        && tx["user"].as_str().and_then(|s| s.parse::<Address>().ok()) == Some(account)
        && tx["action"]["type"] == "order"
        && tx["action"]["orders"].as_array().is_some_and(|orders| {
            orders
                .iter()
                .any(|o| o["c"].as_str().and_then(|s| s.parse::<super::B128>().ok()) == Some(cloid))
        })
        && tagged(&tx["action"])
}

pub(super) fn verify(
    run: &Run,
    outcome: u64,
    side: Side,
    quote: &str,
    cap: &BigDecimal,
) -> Result<()> {
    let book = run.info.book(&run.coin)?.ok_or("missing IOC book")?;
    let ask = book.levels[1].first().ok_or("missing IOC ask")?;
    let price: BigDecimal = ask.px.parse()?;
    if price <= 0 || price >= 1 || price.normalized().fractional_digit_count() > 5 {
        return Err("invalid IOC ask".into());
    }
    let ticks = (&price * BigDecimal::from(100_000))
        .to_u64()
        .ok_or("invalid IOC ticks")?;
    let shares = NonZeroU64::new(100_000u64.div_ceil(ticks)).ok_or("invalid IOC size")?;
    let cost = &price * BigDecimal::from(shares.get());
    if &cost > cap {
        return Err(format!("IOC notional {cost} exceeds cap {cap}").into());
    }
    check_balance(&run.info.spot_balances(run.account)?, quote, &cost)?;
    let order = Order::new(outcome, side, &ask.px, shares)?;
    if run.info.order_status(run.account, order.cloid)?.is_some() {
        return Err("IOC client ID already exists".into());
    }
    let path = Path::new(".testnet-runs").join(format!("{:#x}-ioc.json", order.cloid));
    let mut journal = fs::File::create_new(&path)?;
    let record = json!({"account":format!("{:#x}", run.account),"coin":run.coin,"cloid":format!("{:#x}", order.cloid),
        "price":ask.px,"shares":shares,"subBuilder":format!("{:#x}", OUTCOME_SUB_BUILDER)});
    writeln!(journal, "{record}")?;
    journal.sync_all()?;
    #[cfg(unix)]
    fs::File::open(".testnet-runs")?.sync_all()?;
    println!(
        "Submitting one testnet IOC buy. Recovery record: {}\n{record}",
        path.display()
    );
    let receipt = run.exchange.place_limit(
        &order
            .limit
            .with_time_in_force(TimeInForce::ImmediateOrCancel),
        Context::new(run.nonces.next()),
        run.signer.address(),
        run.signer.callback(),
    )?;
    let oid = match receipt {
        OrderReceipt::Filled { oid, .. } | OrderReceipt::PartiallyFilled { oid, .. } => oid,
        OrderReceipt::Resting { oid } => {
            return Err(
                format!("unexpected resting IOC {oid}; reconcile {}", path.display()).into(),
            );
        }
    };
    println!("IOC execution acknowledged for order {oid}; checking userFills");
    verify_fill(run, oid, order.cloid)
}

fn verify_fill(run: &Run, oid: u64, cloid: super::B128) -> Result<()> {
    let explorer = super::InfoClient::new(outcome_hip4::network::TESTNET_EXPLORER_URL)?
        .with_timeout(Duration::from_secs(5))?;
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        let response = run.info.read(
            &json!({"type":"userFills","user":format!("{:#x}", run.account),"aggregateByTime":false}),
            Ok,
        )?;
        let rows = response.as_array().ok_or("invalid userFills response")?;
        let mut observed_fill = false;
        for row in rows.iter().filter(|row| {
            row["oid"].as_u64() == Some(oid) && row["coin"] == run.coin && row["side"] == "B"
        }) {
            if row["sz"]
                .as_str()
                .ok_or("missing fill size")?
                .parse::<BigDecimal>()?
                <= 0
            {
                return Err("invalid fill size".into());
            }
            observed_fill = true;
            println!("Matched userFills row: {row}");
            let hash = row["hash"]
                .as_str()
                .ok_or("matched fill is missing its transaction hash")?;
            let details = explorer.read(&json!({"type":"txDetails","hash":hash}), Ok)?;
            if tagged_transaction(&details["tx"], hash, run.account, cloid) {
                println!(
                    "PASS: fill {oid} matched accepted transaction {hash} with builder {TESTNET_OUTCOME_BUILDER:#x}, zero builder fee and SDK sub-builder {OUTCOME_SUB_BUILDER:#x}"
                );
                return Ok(());
            }
        }
        if observed_fill && Instant::now() >= deadline {
            return Err(format!(
                "fill {oid} confirmed; builder configuration unverified on its transaction"
            )
            .into());
        }
        if Instant::now() >= deadline {
            return Err(format!("execution acknowledged but fill {oid} not visible in userFills; reconcile before rerunning").into());
        }
        thread::sleep(Duration::from_secs(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explorer_tag_must_belong_to_the_filled_order() {
        let cloid = super::super::B128::repeat_byte(1);
        let mut tx = json!({"hash":"hash","error":null,"user":format!("{:#x}", Address::ZERO),
            "action":{"type":"order","orders":[{"c":format!("{cloid:#x}")}],"builder":{"b":format!("{TESTNET_OUTCOME_BUILDER:#x}"),"f":0,"s":[{"b":format!("{OUTCOME_SUB_BUILDER:#x}"),"s":1}]}}});
        assert!(tagged_transaction(&tx, "hash", Address::ZERO, cloid));
        assert!(!tagged_transaction(&tx, "different", Address::ZERO, cloid));
        assert!(!tagged_transaction(
            &tx,
            "hash",
            Address::ZERO,
            super::super::B128::ZERO
        ));
        tx["error"] = json!("rejected");
        assert!(!tagged_transaction(&tx, "hash", Address::ZERO, cloid));
    }
    #[test]
    fn both_addresses_rate_and_split_are_required() {
        let action = json!({"builder":{"b":format!("{TESTNET_OUTCOME_BUILDER:#x}"),"f":0,"s":[{"b":format!("{OUTCOME_SUB_BUILDER:#x}"),"s":1}]}});
        assert!(tagged(&action));
        for (path, wrong) in [
            ("/builder/b", json!(format!("{OUTCOME_SUB_BUILDER:#x}"))),
            ("/builder/f", json!(1)),
            (
                "/builder/s/0/b",
                json!(format!("{TESTNET_OUTCOME_BUILDER:#x}")),
            ),
            ("/builder/s/0/s", json!(0)),
        ] {
            let mut changed = action.clone();
            *changed.pointer_mut(path).unwrap() = wrong;
            assert!(!tagged(&changed));
        }
    }
}
