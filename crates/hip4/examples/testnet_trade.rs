//! Opt-in HIP-4 testnet order lifecycle. See TESTNET.md for inputs and recovery.
use alloy_primitives::{Address, B128};
use bigdecimal::{BigDecimal, ToPrimitive};
use outcome_hip4::{
    ExchangeClient, network,
    read::{InfoClient, OrderStatus, Side, side_coin},
    signing::{Chain, Context, LocalSigner, NonceCounter},
    trading::{Direction, LimitOrder, OrderId, OrderReceipt, TimeInForce},
};
use serde_json::json;
use std::{
    env, fs,
    io::Write,
    num::NonZeroU64,
    path::Path,
    thread,
    time::{Duration, Instant},
};

type Error = Box<dyn std::error::Error + Send + Sync>;
type Result<T> = std::result::Result<T, Error>;

struct Order {
    cloid: B128,
    id: OrderId,
    limit: LimitOrder,
    price: BigDecimal,
    attempted: bool,
    cancel_attempted: bool,
}

impl Order {
    fn new(outcome: u64, side: Side, price: &str, shares: NonZeroU64) -> Result<Self> {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes)?;
        let cloid = B128::from(bytes);
        let id = OrderId::new(outcome, side, cloid)?;
        let limit = LimitOrder::new(id, Direction::Buy, price, shares)?
            .with_time_in_force(TimeInForce::PostOnly);
        Ok(Self {
            cloid,
            id,
            price: limit.price().parse()?,
            limit,
            attempted: false,
            cancel_attempted: false,
        })
    }
}

struct Run {
    info: InfoClient,
    exchange: ExchangeClient,
    signer: LocalSigner,
    account: Address,
    coin: String,
    shares: NonZeroU64,
    nonces: NonceCounter,
}

impl Run {
    // Unknown IDs and temporarily stale states are expected after a write.
    fn wait(&self, order: &Order, wanted: Option<&str>) -> Result<OrderStatus> {
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            let observed = match self.info.order_status(self.account, order.cloid) {
                Ok(Some(row)) => {
                    if row.order.coin != self.coin
                        || row.order.side != "B"
                        || row.order.limit_px.parse::<BigDecimal>()? != order.price
                        || row.order.orig_sz.parse::<BigDecimal>()? != self.shares.get()
                    {
                        return Err(
                            format!("unexpected order terms for {}: {row:?}", order.cloid).into(),
                        );
                    }
                    if wanted.is_none() {
                        return Ok(row);
                    }
                    if row.status == "filled"
                        || row.order.sz.parse::<BigDecimal>()? != self.shares.get()
                    {
                        return Err(format!("fill detected for {}: {row:?}", order.cloid).into());
                    }
                    if wanted == Some(row.status.as_str()) {
                        return Ok(row);
                    }
                    if row.status != "open" {
                        return Err(format!(
                            "unexpected status for {}: {}",
                            order.cloid, row.status
                        )
                        .into());
                    }
                    row.status
                }
                Ok(None) => "unknown".into(),
                Err(error) => error.to_string(),
            };
            if Instant::now() >= deadline {
                return Err(format!(
                    "{} unresolved (last observation: {observed}); reconcile by ID",
                    order.cloid
                )
                .into());
            }
            thread::sleep(Duration::from_millis(500));
        }
    }

    fn cancel(&self, order: &mut Order) -> Result<()> {
        order.cancel_attempted = true;
        self.exchange.cancel_order(
            order.id,
            Context::new(self.nonces.next()),
            self.signer.address(),
            self.signer.callback(),
        )?;
        Ok(())
    }

    fn lifecycle(&self, orders: &mut [Order; 2]) -> Result<()> {
        let [first, replacement] = orders;

        let receipt = self.exchange.place_limit(
            &first.limit,
            Context::new(self.nonces.next()),
            self.signer.address(),
            self.signer.callback(),
        );
        first.attempted = receipt.is_ok()
            || matches!(
                receipt,
                Err(outcome_hip4::ExchangeError::Unconfirmed { .. })
            );
        let acknowledged = resting_oid(&receipt?)?;
        let open = self.wait(first, Some("open"))?;
        if open.order.oid != acknowledged {
            return Err(
                "placement receipt and account status disagree on exchange order ID".into(),
            );
        }
        println!("Verified original open: {}", first.cloid);
        let result = self.exchange.modify_order(
            open.order.oid,
            &replacement.limit,
            Context::new(self.nonces.next()),
            self.signer.address(),
            self.signer.callback(),
        );
        replacement.attempted = result.is_ok()
            || matches!(result, Err(outcome_hip4::ExchangeError::Unconfirmed { .. }));
        let replacement_oid = result?.as_ref().map(resting_oid).transpose()?;
        let open = self.wait(replacement, Some("open"))?;
        if replacement_oid.is_some_and(|oid| oid != open.order.oid) {
            return Err(
                "amendment receipt and account status disagree on exchange order ID".into(),
            );
        }
        self.wait(first, Some("canceled"))?;
        println!("Verified replacement open: {}", replacement.cloid);
        self.cancel(replacement)?;
        self.wait(replacement, Some("canceled"))?;
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            let listed = self.info.open_orders(self.account)?;
            let Some(row) = listed.iter().find(|row| {
                [acknowledged, open.order.oid].contains(&row.oid)
                    || row
                        .cloid
                        .as_deref()
                        .and_then(|id| id.parse::<B128>().ok())
                        .is_some_and(|id| id == first.cloid || id == replacement.cloid)
            }) else {
                break;
            };
            if Instant::now() >= deadline {
                return Err(
                    format!("order {} still listed in account open orders", row.oid).into(),
                );
            }
            thread::sleep(Duration::from_millis(500));
        }
        Ok(())
    }

    // Only cancel an observed, matching open order. A lost cancel acknowledgement is
    // reconciled by reading; never replay a write automatically.
    fn cleanup(&self, order: &mut Order) -> Result<()> {
        let mut row = self.wait(order, None)?;
        if row.status == "open" {
            if !order.cancel_attempted {
                // Reconcile even if this cancellation returns a transport error.
                if let Err(e) = self.cancel(order) {
                    eprintln!("Cleanup cancel {}: {e}", order.cloid);
                }
            }
            let deadline = Instant::now() + Duration::from_secs(12);
            while row.status == "open" {
                if Instant::now() >= deadline {
                    return Err("still open after cancellation; inspect manually".into());
                }
                thread::sleep(Duration::from_millis(500));
                row = self.wait(order, None)?;
            }
        }
        eprintln!(
            "Cleanup {}: {}, remaining {} / {}",
            order.cloid, row.status, row.order.sz, row.order.orig_sz
        );
        Ok(())
    }
}

fn resting_oid(receipt: &OrderReceipt) -> Result<u64> {
    if let OrderReceipt::Resting { oid } = receipt {
        return Ok(*oid);
    }
    Err(format!("fill detected: {receipt:?}").into())
}

fn budget(orders: &[Order; 2], shares: NonZeroU64, max: &str) -> Result<BigDecimal> {
    // Plain decimal only: reject exponent inputs before arbitrary-precision arithmetic.
    if max.len() > 40 || !max.bytes().all(|c| c.is_ascii_digit() || c == b'.') {
        return Err("invalid max notional".into());
    }
    let max: BigDecimal = max.parse()?;
    if orders[0].price == orders[1].price {
        return Err("replacement price must differ".into());
    }
    let worst = (&orders[0].price + &orders[1].price) * BigDecimal::from(shares.get());
    if worst > max {
        return Err(format!("combined order notional {worst} exceeds cap {max}").into());
    }
    Ok(worst)
}

fn check_balance(
    balances: &[outcome_hip4::read::Balance],
    quote: &str,
    needed: &BigDecimal,
) -> Result<()> {
    let available = match balances.iter().find(|row| row.coin == quote) {
        Some(row) => row.total.parse::<BigDecimal>()? - row.hold.parse::<BigDecimal>()?,
        None => BigDecimal::from(0),
    };
    if &available < needed {
        return Err(format!(
            "insufficient spot {quote}: available {available}, need {needed} before fees"
        )
        .into());
    }
    println!("Spendable {quote}: {available}; larger buy requires {needed} before fees");
    Ok(())
}

fn verify_agent(info: &InfoClient, agent: Address, account: Address) -> Result<()> {
    let role = info.read(
        &json!({"type":"userRole", "user":format!("{agent:#x}")}),
        Ok,
    )?;
    let owner = role
        .pointer("/data/user")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<Address>().ok());
    if role["role"] != "agent" || owner != Some(account) {
        return Err(
            format!("testnet agent {agent:#x} is not registered to account {account:#x}").into(),
        );
    }
    Ok(())
}

fn required(name: &str) -> Result<String> {
    env::var(name).map_err(|_| format!("set {name} (see TESTNET.md)").into())
}

struct Terms {
    outcome: u64,
    side: Side,
    prices: [String; 2],
    shares: NonZeroU64,
}

fn from_ask(outcome: u64, side: Side, ask: &str) -> Result<Option<Terms>> {
    let ask: BigDecimal = ask.parse()?;
    if ask <= 0 || ask >= 1 {
        return Err("invalid outcome ask".into());
    }
    // Half the ask, rounded down to a five-decimal tick.
    let ticks = (ask * BigDecimal::from(50_000))
        .to_u64()
        .ok_or("invalid ask ticks")?;
    if ticks < 2 {
        return Ok(None);
    }
    let lower = ticks - 1;
    let shares = 100_000u64.div_ceil(lower).try_into()?;
    Ok(Some(Terms {
        outcome,
        side,
        shares,
        prices: [ticks, lower].map(|p| format!("0.{p:05}")),
    }))
}

fn terms(info: &InfoClient, meta: &outcome_hip4::OutcomeMeta) -> Result<Terms> {
    let overrides = [
        "HL_TESTNET_OUTCOME",
        "HL_TESTNET_SIDE",
        "HL_TESTNET_PRICE",
        "HL_TESTNET_REPLACEMENT_PRICE",
        "HL_TESTNET_SHARES",
    ];
    if overrides.iter().any(|key| env::var_os(key).is_some()) {
        let outcome = required(overrides[0])?.parse()?;
        if meta.outcome(outcome).is_none() {
            return Err("outcome is not live on testnet".into());
        }
        let side = match required(overrides[1])?.as_str() {
            "first" => Side::First,
            "second" => Side::Second,
            _ => return Err("side must be first or second".into()),
        };
        return Ok(Terms {
            outcome,
            side,
            prices: [required(overrides[2])?, required(overrides[3])?],
            shares: required(overrides[4])?.parse()?,
        });
    }
    let mids = info.all_mids()?;
    for market in &meta.outcomes {
        for side in [Side::First, Side::Second] {
            let coin = side_coin(market.outcome, side);
            if mids.contains_key(&coin)
                && let Some(book) = info.book(&coin)?
                && let Some(ask) = book.levels[1].first()
                && let Some(plan) = from_ask(market.outcome, side, &ask.px)?
            {
                println!("Selected {coin} from testnet book, best ask {}", ask.px);
                return Ok(plan);
            }
        }
    }
    Err("no live quoted outcome with room for two post-only buys".into())
}

#[path = "testnet_trade/fill.rs"]
mod fill;

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let (address, with_fill) = match args.as_slice() {
        [address] => (address, false),
        [address, mode] if mode.is_empty() || mode == "fill" => (address, mode == "fill"),
        _ => return Err("usage: testnet_trade OWNER_ADDRESS [fill]".into()),
    };
    execute(address.parse()?, with_fill)
}

fn execute(account: Address, with_fill: bool) -> Result<()> {
    let signer =
        LocalSigner::from_hex(&fs::read_to_string(required("HL_TESTNET_AGENT_KEY_FILE")?)?)?;
    let info =
        InfoClient::new(network::info_url(Chain::Testnet))?.with_timeout(Duration::from_secs(5))?;
    verify_agent(&info, signer.address(), account)?;
    let meta = info.outcome_meta()?;
    let Terms {
        outcome,
        side,
        prices,
        shares,
    } = terms(&info, &meta)?;
    let side_name = match side {
        Side::First => "first",
        Side::Second => "second",
    };
    let max = match env::var("HL_TESTNET_MAX_NOTIONAL") {
        Ok(value) => value,
        Err(env::VarError::NotPresent) => "3".into(),
        Err(e) => return Err(e.into()),
    };
    let mut orders = [
        Order::new(outcome, side, &prices[0], shares)?,
        Order::new(outcome, side, &prices[1], shares)?,
    ];
    let worst = budget(&orders, shares, &max)?;
    let quote = meta
        .outcome(outcome)
        .ok_or("missing selected outcome")?
        .quote_token
        .as_deref()
        .unwrap_or("USDH");
    let needed = std::cmp::max(&orders[0].price, &orders[1].price) * BigDecimal::from(shares.get());
    check_balance(&info.spot_balances(account)?, quote, &needed)?;
    let coin = side_coin(outcome, side);
    let book = info.book(&coin)?.ok_or("testnet side has no book")?;
    let ask = book.levels[1]
        .first()
        .ok_or("no current ask")?
        .px
        .parse::<BigDecimal>()?;
    if orders.iter().any(|o| o.price >= ask) {
        return Err("a buy price crosses the current ask".into());
    }
    for order in &orders {
        if info.order_status(account, order.cloid)?.is_some() {
            return Err("client ID already exists".into());
        }
    }
    let run = Run {
        info,
        exchange: ExchangeClient::new(Chain::Testnet)?,
        signer,
        account,
        coin,
        shares,
        nonces: NonceCounter::new(),
    };
    let dir = Path::new(".testnet-runs");
    fs::create_dir_all(dir)?;
    let path = dir.join(format!("{:#x}.json", orders[0].cloid));
    let mut journal = fs::File::create_new(&path)?;
    let record = json!({
        "network": "testnet",
        "account": format!("{account:#x}"),
        "signer": format!("{:#x}", run.signer.address()),
        "outcome": outcome,
        "side": side_name,
        "shares": shares,
        "maxNotional": max,
        "orders": orders.each_ref().map(|o| json!({
            "cloid": format!("{:#x}", o.cloid),
            "price": o.limit.price()
        }))
    });
    writeln!(journal, "{record}")?;
    journal.sync_all()?;
    #[cfg(unix)]
    fs::File::open(dir)?.sync_all()?;
    println!(
        "Testnet buy lifecycle, combined notional {worst}. Recovery record: {}\n{record}",
        path.display()
    );
    if let Err(error) = run.lifecycle(&mut orders) {
        eprintln!("Lifecycle stopped: {error}");
        for order in orders.iter_mut().rev().filter(|o| o.attempted) {
            if let Err(e) = run.cleanup(order) {
                eprintln!("UNRESOLVED {}: {e}; use {}", order.cloid, path.display());
            }
        }
        return Err(error);
    }
    println!("PASS: placement, replacement and cancellation verified by account status");
    if with_fill {
        fill::verify(&run, outcome, side, quote, &max.parse()?)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "testnet_trade/tests.rs"]
mod tests;
