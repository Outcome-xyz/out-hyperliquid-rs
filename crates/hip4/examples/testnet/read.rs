//! Bounded, wallet-free test of HIP-4 HTTP and WebSocket market data on testnet.
use bigdecimal::BigDecimal;
use outcome_hip4::{
    network,
    read::{Book, InfoClient, MarketPrice, Side, side_coin},
    signing::Chain,
    ws::{Event, MarketStream, Subscription},
};
use std::{error::Error, time::Duration};

fn validate_book(book: &Book) -> Result<(), Box<dyn Error>> {
    let mut best = [None, None];
    for (side, levels) in book.levels.iter().enumerate() {
        for level in levels {
            let price: BigDecimal = level.px.parse()?;
            if price <= 0
                || price >= 1
                || price.normalized().fractional_digit_count() > 5
                || level.sz.parse::<BigDecimal>()? <= 0
            {
                return Err(format!("invalid {} book level {level:?}", book.coin).into());
            }
            let top = best[side].get_or_insert_with(|| price.clone());
            if (side == 0 && price > *top) || (side == 1 && price < *top) {
                *top = price;
            }
        }
    }
    match best {
        [None, None] => Err(format!("empty {} book", book.coin).into()),
        [Some(bid), Some(ask)] if bid >= ask => {
            Err(format!("{} best bid {bid} meets or exceeds ask {ask}", book.coin).into())
        }
        _ => Ok(()),
    }
}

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
                let Some(book) = info.book(&coin)? else {
                    continue;
                };
                if book.levels.iter().all(Vec::is_empty) {
                    continue;
                }
                validate_book(&book)?;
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
            let mut stream = MarketStream::new(outcome_hip4::network::TESTNET_WS_URL);
            stream
                .subscribe(Subscription::Book { coin: coin.clone() })
                .await?;
            loop {
                if let Event::Book(book) = stream.next_event().await?
                    && book.coin == coin
                {
                    validate_book(&book)?;
                    println!(
                        "PASS: received testnet WebSocket book for {coin} at {}",
                        book.time
                    );
                    return Ok::<_, Box<dyn Error>>(());
                }
            }
        })
        .await??;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn checks_all_levels_and_accepts_one_sided_books() {
        let level = |px, sz| json!({"px":px,"sz":sz,"n":1});
        let check = |levels| {
            validate_book(
                &serde_json::from_value(json!({"coin":"#10","time":1,"levels":levels})).unwrap(),
            )
        };
        let bid = level("0.4", "2");
        assert!(check(json!([[bid], []])).is_ok());
        assert!(check(json!([[], []])).is_err());
        assert!(check(json!([[bid], [bid]])).is_err());
        assert!(check(json!([[bid, level("0", "2")], []])).is_err());
        assert!(check(json!([[], [level("0.6", "0")]])).is_err());
    }
}
