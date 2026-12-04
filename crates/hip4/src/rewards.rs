//! Public Outcome payout service.
use crate::read::Error;
use serde::{Deserialize, Serialize};
/// Public Outcome payout service, as published in the TypeScript SDK.
pub const REWARDS_URL: &str = "https://pd-liquidity-rewards-payouts.outcome-e91.workers.dev";

/// Public finalized programme totals. Not an active campaign configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RewardTotals {
    /// USDC transferred, as reported by the payout service.
    pub paid_usdc: String,
    /// Finalized USDC owed but not yet sent.
    pub pending_usdc: String,
    /// Awarded USDC, subject to upstream dust/dismissal policy.
    pub awarded_usdc: String,
    /// Number of finalized periods.
    pub reward_periods: u64,
    /// Most recent transfer timestamp, not a snapshot timestamp.
    pub last_paid_at: Option<String>,
}

/// One finalized reward period; never interpreted as current eligibility.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RewardPeriod {
    /// `O<id>` for outcomes or `Q<id>` for questions.
    pub market_id: String,
    /// Published market name.
    pub market_name: String,
    /// Epoch end date when applicable.
    pub epoch_end_date: Option<String>,
    /// Market/epoch tag; unknown values are preserved.
    pub period_type: String,
    /// Finalization timestamp.
    pub finalized_at: String,
    /// Awarded amount in USDC; null is observed on empty periods and means unknown.
    pub awarded_usdc: Option<String>,
    /// Paid amount in USDC.
    pub paid_usdc: String,
    /// Payment state; unknown states are preserved.
    pub state: String,
}

/// Pagination reported by the public payout service.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RewardPage {
    /// Requested maximum rows.
    pub limit: u64,
    /// Starting offset.
    pub offset: u64,
    /// Rows returned.
    pub returned: u64,
    /// Total periods known to the service.
    pub total: u64,
    /// Whether more historical rows exist.
    pub has_more: bool,
}

/// Bounded list of finalized periods; absence is not equivalent to an empty list.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RewardPeriods {
    /// Pagination when the service supplies it.
    pub page: Option<RewardPage>,
    /// Returned periods, newest first; the endpoint caps the list at 500.
    pub periods: Vec<RewardPeriod>,
}

/// Separate public payout reader; no Monarch administrative access.
#[derive(Debug, Clone)]
pub struct RewardsClient {
    client: outcome_hyperliquid::info::InfoClient,
    base: String,
}

impl RewardsClient {
    /// Construct a payout client with an explicit public base URL.
    /// # Errors
    /// Returns an error if client setup fails.
    pub fn new(base: impl Into<String>) -> Result<Self, Error> {
        let base = base.into();
        Ok(Self {
            client: outcome_hyperliquid::info::InfoClient::new(&base)?,
            base: base.trim_end_matches('/').into(),
        })
    }
    /// Set a hard response-body limit. Defaults to 8 MiB; oversized reads fail.
    #[must_use]
    pub fn with_response_limit(mut self, max_bytes: u64) -> Self {
        self.client = self.client.with_response_limit(max_bytes);
        self
    }
    /// Read programme totals.
    /// # Errors
    /// Returns HTTP/JSON errors.
    pub fn totals(&self) -> Result<RewardTotals, Error> {
        self.client.get(&format!("{}/v1/rewards", self.base))
    }
    /// Read the latest 500 finalized periods. This is not a complete history.
    /// # Errors
    /// Returns HTTP/JSON errors.
    pub fn periods(&self) -> Result<RewardPeriods, Error> {
        self.client
            .get(&format!("{}/v1/rewards/periods?limit=500", self.base))
    }
}
