//! Market snapshots for outcome and spot instruments.
use super::{Candle, Error, InfoClient, MarketPrice, Side, SpotContext, side_coin};
use serde_json::json;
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
}
