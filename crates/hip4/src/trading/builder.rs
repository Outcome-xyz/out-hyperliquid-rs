//! Builder fee routing for order placement.
use super::{Address, ExchangeClient, ExchangeError, Serialize, Value, json};
use outcome_hyperliquid::signing::LowerAddress;

/// One order-level builder and its optional split of collected fees.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct BuilderFee {
    b: LowerAddress,
    f: u32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    s: Vec<Split>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
struct Split {
    b: LowerAddress,
    s: u32,
}

impl BuilderFee {
    /// Set the builder and fee in tenths of a basis point (10 means one basis point).
    #[must_use]
    pub fn new(builder: Address, fee: u32) -> Self {
        Self {
            b: LowerAddress(builder),
            f: fee,
            s: Vec::new(),
        }
    }

    /// Override the fee while retaining the same builder and splits.
    #[must_use]
    pub const fn with_rate(mut self, fee: u32) -> Self {
        self.f = fee;
        self
    }

    /// Replace all splits. Each share is in thousandths of one percent of the builder fee.
    /// An empty slice clears the splits. The primary builder receives the remainder.
    /// # Errors
    /// At most five positive shares may total up to 100,000 units.
    pub fn with_splits(mut self, splits: &[(Address, u32)]) -> Result<Self, ExchangeError> {
        if splits.len() > 5
            || splits.iter().any(|(_, share)| *share == 0)
            || splits
                .iter()
                .map(|(_, share)| u64::from(*share))
                .sum::<u64>()
                > 100_000
        {
            return Err(ExchangeError::InvalidBuilder("invalid builder fee splits"));
        }
        self.s = splits
            .iter()
            .map(|&(addr, share)| Split {
                b: LowerAddress(addr),
                s: share,
            })
            .collect();
        Ok(self)
    }
}

impl ExchangeClient {
    /// Configure the builder for subsequent placements. A cloned client shares its HTTP pool.
    #[must_use]
    pub fn with_builder_fee(mut self, builder: Option<BuilderFee>) -> Self {
        self.builder = builder;
        self
    }
}

pub(super) fn placement(orders: Vec<Value>, builder: Option<&BuilderFee>) -> Value {
    let mut action = json!({"type":"order","orders":[],"grouping":"na"});
    action["orders"] = Value::Array(orders);
    if let Some(builder) = builder {
        action["builder"] = json!(builder);
    }
    action
}
