//! Bounded, wallet-free test of HIP-4 HTTP and WebSocket market data on testnet.
use outcome_hip4::{
    network,
    read::{InfoClient, MarketPrice, Side, side_coin},
    signing::Chain,
    ws::{Event, MarketStream, Subscription},
};
use std::{error::Error, time::Duration};

fn discover() -> Result<String, Box<dyn Error>> {
    let info =
        InfoClient::new(network::info_url(Chain::Testnet))?.with_timeout(Duration::from_secs(8))?;
    let meta = info.outcome_meta()?;
    let mids = info.all_mids()?;
    for market in &meta.outcomes {
        let price = MarketPrice::from_mids(market.outcome, &mids);
        for (mid, side) in price.midpoints.iter().zip([Side::First, Side::Second]) {
            if let Some(mid) = mid {
                let coin = side_coin(market.outcome, side);
                let book = info.book(&coin)?.ok_or("quoted side has no HTTP book")?;
                println!(
                    "Outcome {}: mids {:?}; {coin} mid {mid}, book time {}",
                    market.outcome, price.midpoints, book.time
                );
                return Ok(coin);
            }
        }
    }
    Err("no quoted live outcome side on testnet".into())
}

fn main() -> Result<(), Box<dyn Error>> {
    let coin = discover()?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(25), async {
            let mut stream = MarketStream::new("wss://api.hyperliquid-testnet.xyz/ws");
            stream
                .subscribe(Subscription::Book { coin: coin.clone() })
                .await?;
            loop {
                if let Event::Book(book) = stream.next_event().await?
                    && book.coin == coin
                {
                    println!(
                        "PASS: received testnet WebSocket book for {coin} at {}",
                        book.time
                    );
                    return Ok::<_, outcome_hip4::ws::Error>(());
                }
            }
        })
        .await??;
        Ok(())
    })
}
