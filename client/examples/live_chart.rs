//! Follow hourly testnet candles for an outcome side or a perpetual.
use outcome_hip4_client::{
    chart::{Error, Instrument, PriceFeed},
    read::Side,
    ws,
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let instrument = match args.as_slice() {
        [kind, coin] if kind == "perp" => Instrument::Perpetual(coin.clone()),
        [id, side] => Instrument::Outcome(
            id.parse()?,
            match side.as_str() {
                "first" => Side::First,
                "second" => Side::Second,
                _ => return Err("choose first or second".into()),
            },
        ),
        _ => return Err("usage: live_chart OUTCOME_ID first|second | perp COIN".into()),
    };
    let mut feed = PriceFeed::new(
        "https://api.hyperliquid-testnet.xyz/info",
        "wss://api.hyperliquid-testnet.xyz/ws",
        instrument,
        "1h",
        14 * 86_400_000,
    )
    .await?;
    loop {
        match feed.next_snapshot().await {
            Ok(chart) => println!(
                "{} candles, latest {:?}, midpoint {:?}",
                chart.candles.len(),
                chart.candles.last(),
                chart.midpoint
            ),
            Err(Error::Stream(ws::Error::Disconnected(reason))) => {
                eprintln!("reconnecting: {reason}");
            }
            Err(err) => return Err(err.into()),
        }
    }
}
