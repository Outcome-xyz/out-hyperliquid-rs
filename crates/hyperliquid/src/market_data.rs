//! Exchange market data wire types.
use serde::{Deserialize, Serialize};

/// One price level, with amounts preserved exactly as published.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Level {
    /// Price in quote tokens per share.
    pub px: String,
    /// Shares available.
    pub sz: String,
    /// Number of constituent orders.
    pub n: u64,
}

/// Up to 20 price levels per side, not the complete exchange depth.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Book {
    /// Requested coin.
    pub coin: String,
    /// Exchange timestamp, milliseconds since Unix epoch.
    pub time: i64,
    /// Bids, then asks. Exactly two sides are required.
    pub levels: [Vec<Level>; 2],
}

/// A public recent trade. This is a bounded sample, not a volume window.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Trade {
    /// Per-side coin.
    pub coin: String,
    /// Exchange side tag, retained for forward compatibility.
    pub side: String,
    /// Price.
    pub px: String,
    /// Size in shares.
    pub sz: String,
    /// Exchange timestamp in milliseconds.
    pub time: i64,
    /// Exchange trade identifier.
    pub tid: u64,
}

/// Native spot token registry. Token indexes are distinct from spot-pair indexes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpotMeta {
    /// Native token definitions, indexed by the explicit `index` field.
    pub tokens: Vec<SpotToken>,
}

/// Native token identity, preserving the protocol's stable token ID.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotToken {
    /// Explicit token index; never inferred from array position.
    pub index: u32,
    /// Published symbol.
    pub name: String,
    /// Native token identifier, distinct from the symbol and index.
    pub token_id: String,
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
