//! Print snapshots and trades for a public coin, continuing after a disconnect.
use outcome_hip4_client::ws::{Error, MarketStream, Subscription};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let coin = std::env::args().nth(1).ok_or("pass a coin, e.g. BTC")?;
    let mut stream = MarketStream::new("wss://api.hyperliquid.xyz/ws");
    stream
        .subscribe(Subscription::Book { coin: coin.clone() })
        .await?;
    stream.subscribe(Subscription::Trades { coin }).await?;
    loop {
        match stream.next_event().await {
            Ok(event) => println!("{event:?}"),
            Err(Error::Disconnected(reason)) => eprintln!("reconnecting: {reason}"),
            Err(err) => return Err(err.into()),
        }
    }
}
