//! Outcome coins and two-sided prices.
pub use outcome_hyperliquid::market_data::*;
use std::{collections::HashMap, time::SystemTime};
/// Side of a binary outcome. The index is part of its coin name.
#[derive(Debug, Clone, Copy)]
pub enum Side {
    /// First published side (index zero).
    First,
    /// Second published side (index one).
    Second,
}

/// Per-side probability coin, not an outcome-level AMM coin.
#[must_use]
pub fn side_coin(outcome: u64, side: Side) -> String {
    let index = match side {
        Side::First => 0,
        Side::Second => 1,
    };
    format!("#{outcome}{index}")
}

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
