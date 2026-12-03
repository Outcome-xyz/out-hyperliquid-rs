//! Testnet-only retail example. Use the same working directory across invocations.
use alloy_primitives::{Address, B128, B256};
use k256::ecdsa::SigningKey;
use outcome_hip4_client::{
    ExchangeClient,
    read::{InfoClient, Side},
    trading::{Direction, LimitOrder, OrderId, OrderReceipt, TimeInForce},
};
use outcome_hip4_signing::{Chain, Context, Signature};
use std::{
    fs::OpenOptions,
    io::{self, Write},
    time::{SystemTime, UNIX_EPOCH},
};

type Error = Box<dyn std::error::Error + Send + Sync>;

fn sign(digest: B256) -> Result<Signature, Error> {
    if let Some(path) = std::env::var_os("HL_TESTNET_AGENT_KEY_FILE") {
        let contents = std::fs::read_to_string(path)?;
        let hex_key = contents.trim();
        let bytes = alloy_primitives::hex::decode(hex_key.strip_prefix("0x").unwrap_or(hex_key))
            .map_err(|_| "expected a hex-encoded agent private key")?;
        let key = SigningKey::from_slice(&bytes).map_err(|_| "invalid agent private key")?;
        let (signature, parity) = key.sign_prehash_recoverable(digest.as_slice());
        return Ok(Signature::from_parts(
            &signature.r().to_bytes(),
            &signature.s().to_bytes(),
            parity.to_byte(),
        )?);
    }
    eprintln!("Sign testnet raw digest {digest} locally and paste signature JSON (r,s,v)");
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    Ok(serde_json::from_str(&input)?)
}

fn parse_time_in_force(args: &[String]) -> Result<TimeInForce, Error> {
    match args {
        [] => Ok(TimeInForce::default()),
        [p] if p == "gtc" => Ok(TimeInForce::GoodTilCanceled),
        [p] if p == "ioc" => Ok(TimeInForce::ImmediateOrCancel),
        [p] if p == "post-only" => Ok(TimeInForce::PostOnly),
        _ => Err("expected one optional time in force: gtc, ioc or post-only".into()),
    }
}

fn record_attempt(account: Address, cloid: B128, args: &[String], nonce: u64) -> Result<(), Error> {
    let path = format!("testnet-{account:#x}-{cloid:#x}.order");
    let mut receipt = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    writeln!(receipt, "{args:?} nonce={nonce}")?;
    receipt.sync_all()?;
    eprintln!(
        "Review testnet request: {args:?}, nonce {nonce}. Saved {path}. Check status with the same account and ID."
    );
    Ok(())
}

fn report_receipt(receipt: OrderReceipt, shares: &str) {
    match receipt {
        OrderReceipt::Resting { oid } => println!("Order {oid} is resting."),
        OrderReceipt::Filled {
            oid,
            total_sz,
            avg_px,
        } => println!("Order {oid} fully filled: {total_sz} shares at average price {avg_px}."),
        OrderReceipt::PartiallyFilled {
            oid,
            total_sz,
            avg_px,
        } => println!(
            "Order {oid} partially filled: {total_sz} of {shares} shares at average price {avg_px}. Run status with the submitted client order ID to check the remainder."
        ),
    }
}

fn parse_direction(value: &str) -> Result<Direction, Error> {
    match value {
        "buy" => Ok(Direction::Buy),
        "sell" => Ok(Direction::Sell),
        _ => Err("invalid direction".into()),
    }
}

fn main() -> Result<(), Error> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [cmd, account, cloid, rest @ ..] = args.as_slice() else {
        return Err("usage: retail status ACCOUNT CLOID | place ACCOUNT CLOID SIGNER OUTCOME first|second buy|sell PRICE SHARES [gtc|ioc|post-only] | modify ACCOUNT NEW_CLOID SIGNER OUTCOME first|second OLD_CLOID buy|sell PRICE SHARES [gtc|ioc|post-only] | cancel ACCOUNT CLOID SIGNER OUTCOME first|second".into());
    };
    let account: Address = account.parse()?;
    let cloid: B128 = cloid.parse()?;
    let info = InfoClient::new("https://api.hyperliquid-testnet.xyz/info")?;
    let existing = info.order_status(account, cloid)?;
    if cmd == "status" && rest.is_empty() {
        match existing {
            Some(s) => println!(
                "{}: order {}, {} of {} shares unexecuted",
                s.status, s.order.oid, s.order.sz, s.order.orig_sz
            ),
            None => {
                println!(
                    "ID is unknown on this account. Check again before taking further action."
                );
            }
        }
        return Ok(());
    }
    let [signer, outcome, side, terms @ ..] = rest else {
        return Err("expected SIGNER OUTCOME first|second".into());
    };
    let side = match side.as_str() {
        "first" => Side::First,
        "second" => Side::Second,
        _ => return Err("invalid outcome side".into()),
    };
    let outcome = outcome.parse()?;
    let id = OrderId::new(outcome, side, cloid)?;
    let signer = signer.parse()?;
    let client = ExchangeClient::new(Chain::Testnet)?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_millis()
        .try_into()?;
    let ctx = Context::new(nonce);
    let (original_oid, terms) = if cmd == "modify" {
        let [old_id, direction, ..] = terms else {
            return Err("expected original client ID and replacement terms".into());
        };
        let original = info
            .order_status(account, old_id.parse()?)?
            .ok_or("original order unknown")?;
        let expected_side = match parse_direction(direction)? {
            Direction::Buy => "B",
            Direction::Sell => "A",
        };
        if original.status != "open"
            || original.order.coin != outcome_hip4_client::read::side_coin(outcome, side)
            || original.order.side != expected_side
        {
            return Err("original order must be open on the specified side and direction".into());
        }
        (Some(original.order.oid), &terms[1..])
    } else {
        (None, terms)
    };
    match (cmd.as_str(), terms) {
        ("place" | "modify", [direction, price, shares, policy @ ..]) => {
            if existing.is_some() {
                return Err("client order ID already exists on this account".into());
            }
            let direction = parse_direction(direction)?;
            let order = LimitOrder::new(id, direction, price, shares.parse()?)?
                .with_time_in_force(parse_time_in_force(policy)?);
            record_attempt(account, cloid, &args, nonce)?;
            let receipt = if let Some(oid) = original_oid {
                client.modify_order(oid, &order, ctx, signer, sign)?
            } else {
                Some(client.place_limit(&order, ctx, signer, sign)?)
            };
            if let Some(receipt) = receipt {
                report_receipt(receipt, shares);
            } else {
                println!(
                    "Amendment acknowledged. Check status with replacement client ID {cloid:#x}."
                );
            }
        }
        ("cancel", []) => {
            let current = existing.ok_or("order is unknown; check status later")?;
            if current.status != "open"
                || current.order.coin != outcome_hip4_client::read::side_coin(outcome, side)
            {
                return Err("no matching open order on that outcome side".into());
            }
            eprintln!("Review testnet cancellation: {args:?}, nonce {nonce}");
            client.cancel_order(id, ctx, signer, sign)?;
            println!("Cancellation acknowledged. Query status for the final order state.");
        }
        _ => return Err("invalid command or order terms".into()),
    }
    Ok(())
}
