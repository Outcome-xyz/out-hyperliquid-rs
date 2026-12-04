//! Pull-driven historical and live OHLCV charts.
use crate::{
    read::{Candle, InfoClient, Side, side_coin},
    ws::{Event, MarketStream, Subscription},
};
use bigdecimal::BigDecimal;
use std::time::{SystemTime, UNIX_EPOCH};

/// Source of chart updates.
#[derive(Clone, Debug)]
pub enum Instrument {
    /// Update the selected side's historical candles with live midpoint observations.
    Outcome(u64, Side),
    /// Use the exchange's live OHLCV and track the quoted midpoint separately.
    Perpetual(String),
}

/// Historical bars and the most recently received midpoint.
#[derive(Default, Debug)]
pub struct ChartSnapshot {
    /// Exchange timestamps are milliseconds. Midpoint-only bars carry zero volume and trades.
    pub candles: Vec<Candle>,
    /// Latest midpoint on this connection, when available.
    pub midpoint: Option<String>,
}

/// Errors from chart configuration, historical reads or streaming.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A fixed-duration chart interval or input value was invalid.
    #[error("{0}")]
    Invalid(String),
    /// Fetching historical candles failed.
    #[error(transparent)]
    History(#[from] crate::read::Error),
    /// A blocking history task failed.
    #[error(transparent)]
    Task(#[from] tokio::task::JoinError),
    /// The socket disconnected or returned invalid data.
    #[error(transparent)]
    Stream(#[from] crate::ws::Error),
}

/// A chart that reloads history after each connection. Drop it to unsubscribe.
pub struct PriceFeed {
    stream: MarketStream,
    endpoint: String,
    instrument: Instrument,
    coin: String,
    interval: String,
    interval_ms: u64,
    lookback_ms: u64,
    needs_history: bool,
    snapshot: ChartSnapshot,
}

impl PriceFeed {
    /// Configure an explicit HTTP info endpoint, WebSocket URL and chart window.
    /// # Errors
    /// Returns an error for unsupported fixed-duration intervals or subscription failure.
    pub async fn new(
        endpoint: &str,
        websocket: &str,
        instrument: Instrument,
        interval: &str,
        lookback_ms: u64,
    ) -> Result<Self, Error> {
        let interval_ms = match interval {
            "1m" => 1,
            "3m" => 3,
            "5m" => 5,
            "15m" => 15,
            "30m" => 30,
            "1h" => 60,
            "2h" => 120,
            "4h" => 240,
            "8h" => 480,
            "12h" => 720,
            "1d" => 1440,
            "3d" => 4320,
            _ => {
                return Err(Error::Invalid(format!(
                    "unsupported fixed chart interval: {interval}"
                )));
            }
        } * 60_000_u64;
        let mut stream = MarketStream::new(websocket);
        let coin = match &instrument {
            Instrument::Outcome(id, side) => {
                stream
                    .subscribe(Subscription::Price { outcome: *id })
                    .await?;
                side_coin(*id, *side)
            }
            Instrument::Perpetual(coin) => {
                stream.subscribe(Subscription::AllMids).await?;
                stream
                    .subscribe(Subscription::Candle {
                        coin: coin.clone(),
                        interval: interval.into(),
                    })
                    .await?;
                coin.clone()
            }
        };
        Ok(Self {
            stream,
            endpoint: endpoint.into(),
            instrument,
            coin,
            interval: interval.into(),
            interval_ms,
            lookback_ms,
            needs_history: false,
            snapshot: ChartSnapshot::default(),
        })
    }

    /// Wait for history or the next relevant update. Continue polling after a disconnect.
    /// Historical requests run on a blocking thread while the socket buffers live frames.
    /// # Errors
    /// Returns network, response, or price parsing errors. A failed history read is retried
    /// when the caller polls again.
    pub async fn next_snapshot(&mut self) -> Result<&ChartSnapshot, Error> {
        loop {
            if self.needs_history {
                let (endpoint, coin, interval) = (
                    self.endpoint.clone(),
                    self.coin.clone(),
                    self.interval.clone(),
                );
                let end = millis(SystemTime::now())?;
                let start = end.saturating_sub(self.lookback_ms);
                self.snapshot.candles = tokio::task::spawn_blocking(move || {
                    InfoClient::new(endpoint)?.candle_snapshot(&coin, &interval, start, end)
                })
                .await??;
                self.needs_history = false;
                return Ok(&self.snapshot);
            }
            match self.stream.next_event().await? {
                Event::Connected => {
                    self.snapshot.midpoint = None;
                    self.needs_history = true;
                    continue;
                }
                Event::Candle(c) => merge_exchange_bar(&mut self.snapshot.candles, c),
                Event::Mids { all, prices } => match &self.instrument {
                    Instrument::Perpetual(_) => {
                        self.snapshot.midpoint = all.and_then(|mut mids| mids.remove(&self.coin));
                    }
                    Instrument::Outcome(_, side) => {
                        let Some(quote) = prices.first() else {
                            continue;
                        };
                        let mid =
                            quote.midpoints[usize::from(matches!(side, Side::Second))].clone();
                        if let Some(px) = &mid {
                            self.apply_mid(px, millis(quote.observed_at)?)?;
                        }
                        self.snapshot.midpoint = mid;
                    }
                },
                _ => continue,
            }
            let start = millis(SystemTime::now())?.saturating_sub(self.lookback_ms);
            let expired = self
                .snapshot
                .candles
                .partition_point(|c| c.open_time < start);
            self.snapshot.candles.drain(..expired.saturating_sub(1));
            return Ok(&self.snapshot);
        }
    }

    fn apply_mid(&mut self, px: &str, time: u64) -> Result<(), Error> {
        let parse = |s: &str| {
            s.parse::<BigDecimal>()
                .map_err(|_| Error::Invalid(format!("invalid midpoint or candle price: {s}")))
        };
        let value = parse(px)?;
        let start = time - time % self.interval_ms;
        if let Some(last) = self.snapshot.candles.last_mut() {
            if last.open_time > start {
                return Ok(());
            }
            if last.open_time == start {
                let (high, low) = (parse(&last.high)?, parse(&last.low)?);
                if value > high {
                    last.high = px.into();
                }
                if value < low {
                    last.low = px.into();
                }
                last.close = px.into();
                return Ok(());
            }
        }
        self.snapshot.candles.push(Candle {
            open_time: start,
            close_time: start.saturating_add(self.interval_ms - 1),
            open: px.into(),
            high: px.into(),
            low: px.into(),
            close: px.into(),
            volume: "0".into(),
            trades: 0,
            coin: self.coin.clone(),
            interval: self.interval.clone(),
        });
        Ok(())
    }
}

fn merge_exchange_bar(bars: &mut Vec<Candle>, candle: Candle) {
    match bars.last_mut() {
        Some(last) if last.open_time == candle.open_time => {
            if candle.trades >= last.trades {
                *last = candle;
            }
        }
        Some(last) if last.open_time > candle.open_time => {}
        _ => bars.push(candle),
    }
}

fn millis(time: SystemTime) -> Result<u64, Error> {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| d.as_millis().try_into().ok())
        .ok_or_else(|| Error::Invalid("timestamp outside Unix millisecond range".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn ticks_update_exact_prices_and_exchange_bars_preserve_volume() {
        let mut feed = PriceFeed::new("", "", Instrument::Outcome(12, Side::Second), "1m", 100_000)
            .await
            .unwrap();
        for (price, ms) in [
            ("0.90", 60_001),
            ("0.123456", 65_000),
            ("0.91", 119_999),
            ("0.5", 120_000),
            ("0.1", 2),
        ] {
            feed.apply_mid(price, ms).unwrap();
        }
        let bars = &mut feed.snapshot.candles;
        assert_eq!(bars.len(), 2);
        let first = &bars[0];
        assert_eq!(
            (&*first.open, &*first.high, &*first.low, &*first.close),
            ("0.90", "0.91", "0.123456", "0.91")
        );
        assert_eq!(
            (first.open_time, first.close_time, first.coin.as_str()),
            (60_000, 119_999, "#121")
        );
        let mut traded = bars[1].clone();
        traded.trades = 7;
        traded.volume = "15".into();
        let stale = bars[1].clone();
        merge_exchange_bar(bars, traded);
        merge_exchange_bar(bars, stale);
        merge_exchange_bar(bars, bars[0].clone());
        assert_eq!((bars.len(), bars[1].volume.as_str()), (2, "15"));
    }
}
