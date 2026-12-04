//! Qualified perpetual subscriptions with reconnect and replay.
use serde::Serialize;

pub use outcome_hyperliquid::ws::{Error, Frame};

/// Exchange channels for public perpetual market data.
#[derive(Clone, Debug, Serialize, Ord, PartialOrd, Eq, PartialEq)]
#[serde(tag = "type")]
pub enum Subscription {
    /// Current mids for one perp DEX.
    #[serde(rename = "allMids")]
    Mids {
        /// DEX name, or the empty name for the default DEX.
        dex: String,
    },
    /// Order book for a qualified coin.
    #[serde(rename = "l2Book")]
    Book {
        /// Published coin identifier.
        coin: String,
    },
    /// Trade batches for a qualified coin.
    #[serde(rename = "trades")]
    Trades {
        /// Published coin identifier.
        coin: String,
    },
    /// Candles for a coin and interval.
    #[serde(rename = "candle")]
    Candle {
        /// Published coin identifier.
        coin: String,
        /// Exchange interval, such as 1h.
        interval: String,
    },
}
/// A reconnecting session for HIP-3 feeds.
pub type MarketStream = outcome_hyperliquid::ws::Session<Subscription>;
