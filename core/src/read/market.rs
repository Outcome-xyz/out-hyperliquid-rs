//! Two-sided outcome prices and historical candles.
use std::{collections::HashMap, time::SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{Error, InfoClient, Side, side_coin};

/// Current midprices in exchange side order. Missing and zero quotes remain distinguishable.
#[derive(Clone, Debug)]
pub struct MarketPrice {
    /// Numeric outcome ID.
    pub outcome: u64,
    /// Midpoints for the first and second outcome side respectively.
    pub midpoints: [Option<String>; 2],
    /// Local observation time; the mids feed carries no exchange timestamp.
    pub observed_at: SystemTime,
}

impl MarketPrice {
    /// Extract both sides from one all-mids snapshot.
    #[must_use]
    pub fn from_mids(outcome: u64, mids: &HashMap<String, String>) -> Self {
        Self {
            outcome,
            midpoints: [Side::First, Side::Second]
                .map(|s| mids.get(&side_coin(outcome, s)).cloned()),
            observed_at: SystemTime::now(),
        }
    }

    /// The side's reported midpoint, or zero following the TypeScript display convention.
    #[must_use]
    pub fn display_price(&self, side: Side) -> &str {
        self.midpoints[usize::from(matches!(side, Side::Second))]
            .as_deref()
            .unwrap_or("0")
    }
}

/// One candle. Exchange timestamps are Unix milliseconds; amounts are exact decimal strings.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Candle {
    /// Start time (inclusive).
    #[serde(rename = "t")]
    pub open_time: u64,
    /// End time (inclusive).
    #[serde(rename = "T")]
    pub close_time: u64,
    /// Exchange instrument.
    #[serde(rename = "s")]
    pub coin: String,
    /// Candle interval (e.g. 1h).
    #[serde(rename = "i")]
    pub interval: String,
    /// Open price.
    #[serde(rename = "o")]
    pub open: String,
    /// High price.
    #[serde(rename = "h")]
    pub high: String,
    /// Low price.
    #[serde(rename = "l")]
    pub low: String,
    /// Close price.
    #[serde(rename = "c")]
    pub close: String,
    /// Base volume.
    #[serde(rename = "v")]
    pub volume: String,
    /// Trades within this interval.
    #[serde(rename = "n")]
    pub trades: u64,
}

/// Spot asset context as published in the single-coin and bulk channels.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotContext {
    /// Instrument named by the exchange.
    pub coin: String,
    /// Mark price.
    pub mark_px: String,
    /// Current midpoint, when quoted.
    pub mid_px: Option<String>,
    /// Previous day's price.
    pub prev_day_px: String,
    /// Daily notional volume.
    pub day_ntl_vlm: String,
    /// Daily base volume.
    pub day_base_vlm: String,
    /// Circulating supply.
    pub circulating_supply: String,
    /// Total supply.
    pub total_supply: String,
}

impl InfoClient {
    /// Load spot contexts in exchange index order, including outcome side coins.
    /// # Errors
    /// Returns transport or response errors.
    pub fn spot_asset_contexts(&self) -> Result<Vec<SpotContext>, Error> {
        let (_, contexts): (serde::de::IgnoredAny, Vec<SpotContext>) =
            self.post(&json!({"type": "spotMetaAndAssetCtxs"}))?;
        Ok(contexts)
    }

    /// Look up a spot context by its index in the exchange context array.
    /// # Errors
    /// Returns transport or response errors.
    pub fn spot_asset_context(&self, index: usize) -> Result<Option<SpotContext>, Error> {
        Ok(self.spot_asset_contexts()?.into_iter().nth(index))
    }

    /// Read both outcome-side prices from the same mids snapshot.
    /// # Errors
    /// Returns transport or response errors.
    pub fn market_price(&self, outcome: u64) -> Result<MarketPrice, Error> {
        Ok(MarketPrice::from_mids(outcome, &self.all_mids()?))
    }

    /// Add current midprices to the sides of each market in a fresh event catalog.
    /// # Errors
    /// Returns transport or response errors for metadata, templates or mids.
    pub fn priced_event_catalog(&self) -> Result<crate::events::EventCatalog, Error> {
        let mut catalog = self.event_catalog()?;
        catalog.update_midpoints(&self.all_mids()?);
        Ok(catalog)
    }

    /// Fetch candles for one outcome side in a Unix-millisecond range.
    /// An empty exchange history produces an empty vector.
    /// # Errors
    /// Rejects reversed time bounds, mismatched instruments or intervals, and exchange errors.
    pub fn candles(
        &self,
        outcome: u64,
        side: Side,
        interval: &str,
        start: u64,
        end: u64,
    ) -> Result<Vec<Candle>, Error> {
        self.candle_snapshot(&side_coin(outcome, side), interval, start, end)
    }

    /// Fetch exchange candles for an arbitrary instrument, including perpetuals.
    /// # Errors
    /// Returns exchange, bounds, or instrument/interval mismatch errors.
    pub fn candle_snapshot(
        &self,
        coin: &str,
        interval: &str,
        start: u64,
        end: u64,
    ) -> Result<Vec<Candle>, Error> {
        if start > end {
            return Err(Error::Protocol("start time exceeds end time".into()));
        }
        let request = json!({
            "type": "candleSnapshot",
            "req": { "coin": coin, "interval": interval, "startTime": start, "endTime": end }
        });
        let candles: Vec<Candle> = self.post(&request)?;
        if candles
            .iter()
            .any(|c| c.coin != coin || c.interval != interval)
        {
            return Err(Error::Protocol(
                "candle response instrument or interval mismatch".into(),
            ));
        }
        Ok(candles)
    }
}
