//! Stream one public coin's book and trades, or live outcome market data.
use outcome_hip4_client::ws::{Error, MarketStream, Subscription};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1).peekable();
    let url = if args.next_if(|a| a == "--testnet").is_some() {
        "wss://api.hyperliquid-testnet.xyz/ws"
    } else {
        "wss://api.hyperliquid.xyz/ws"
    };
    let args: Vec<_> = args.collect();
    let mut stream = MarketStream::new(url);
    match args.as_slice() {
        [coin] => {
            stream
                .subscribe(Subscription::Book { coin: coin.clone() })
                .await?;
            stream
                .subscribe(Subscription::Trades { coin: coin.clone() })
                .await?;
        }
        [mode, coin, interval] if mode == "candle" => {
            stream
                .subscribe(Subscription::Candle {
                    coin: coin.clone(),
                    interval: interval.clone(),
                })
                .await?;
        }
        [mode, id] if mode == "market" => {
            let outcome = id.parse()?;
            for feed in [
                Subscription::Price { outcome },
                Subscription::AssetContext {
                    coin: format!("#{outcome}0"),
                },
                Subscription::Catalog,
            ] {
                stream.subscribe(feed).await?;
            }
        }
        _ => {
            return Err(
                "usage: stream [--testnet] COIN | market OUTCOME_ID | candle COIN INTERVAL".into(),
            );
        }
    }
    loop {
        match stream.next_event().await {
            Ok(event) => println!("{event:?}"),
            Err(Error::Disconnected(reason)) => eprintln!("reconnecting: {reason}"),
            Err(err) => return Err(err.into()),
        }
    }
}
