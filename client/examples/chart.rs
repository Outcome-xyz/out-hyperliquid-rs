//! Find a market and show both midprices and one side's two-week hourly candle history.
use outcome_hip4_client::{
    events::EventQuery,
    read::{InfoClient, Side},
};
use std::time::{SystemTime, UNIX_EPOCH};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [network, query, side] = args.as_slice() else {
        return Err("usage: chart mainnet|testnet QUERY first|second".into());
    };
    let endpoint = match network.as_str() {
        "mainnet" => "https://api.hyperliquid.xyz/info",
        "testnet" => "https://api.hyperliquid-testnet.xyz/info",
        _ => return Err("choose mainnet or testnet".into()),
    };
    let side = match side.as_str() {
        "first" => Side::First,
        "second" => Side::Second,
        _ => return Err("choose first or second".into()),
    };
    let client = InfoClient::new(endpoint)?;
    let catalog = client.priced_event_catalog()?;
    let (event, market) = catalog
        .list(EventQuery {
            query,
            active_only: true,
            ..EventQuery::default()
        })
        .find_map(|e| e.markets.first().map(|m| (e, m)))
        .ok_or("no matching market")?;
    println!("{}  {}  {}", event.id, market.outcome, market.name);
    for s in &market.sides {
        println!(
            "{}  {}  mid {}",
            s.coin,
            s.name,
            s.midpoint.as_deref().unwrap_or("unquoted")
        );
    }
    let end: u64 = SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_millis()
        .try_into()?;
    let candles = client.candles(
        market.outcome,
        side,
        "1h",
        end.saturating_sub(14 * 86_400_000),
        end,
    )?;
    println!("{} hourly candles", candles.len());
    for c in candles {
        println!(
            "{}  O {}  H {}  L {}  C {}  V {}",
            c.open_time, c.open, c.high, c.low, c.close, c.volume
        );
    }
    Ok(())
}
