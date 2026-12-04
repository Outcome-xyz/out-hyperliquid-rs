//! Public market and account snapshots. Requests require no wallet signature.
//! Amounts remain decimal strings; consumers choose their exact arithmetic policy.

mod market;
pub use market::{Candle, MarketPrice, SpotContext};
mod portfolio;
pub use portfolio::{Activity, LedgerUpdate, Position};
mod account;
pub use account::{Balance, Fill, OpenOrder, OrderStatus};

use std::{io::Read, time::Duration};

use reqwest::blocking::Client;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::json;

use crate::{OutcomeMeta, Template};

const DEFAULT_RESPONSE_LIMIT: u64 = 8 * 1024 * 1024;

/// Public Outcome payout service, as published in the TypeScript SDK.
pub const REWARDS_URL: &str = "https://pd-liquidity-rewards-payouts.outcome-e91.workers.dev";

/// Read transport/protocol failure. HTTP status remains available on the source.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Request, HTTP status, or response decoding failed.
    #[error(transparent)]
    Http(#[from] reqwest::Error),
    /// The response does not have the required protocol shape.
    #[error("invalid response: {0}")]
    Protocol(String),
    /// Wire JSON decoding failed.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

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

/// Authoritative settlement specification and first-side payout fraction.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettledOutcome {
    /// Final outcome specification.
    pub spec: crate::Outcome,
    /// Decimal first-side payout fraction; no rounding is performed.
    pub settle_fraction: String,
    /// Protocol settlement detail, possibly a template marker.
    pub details: String,
    /// Parent question, when this is a named or fallback outcome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<SettlementQuestion>,
}

/// Parent identity as reported by `settledOutcome`; active and settled indexes differ.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QuestionReference {
    /// Index in the active question registry.
    Active(u64),
    /// Archived settled-question index.
    Settled(u64),
}

/// Authoritative parent contract retained alongside its outcome's settlement.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettlementQuestion {
    /// Registry namespace and index.
    pub question: QuestionReference,
    /// Published parent name.
    pub name: String,
    /// Published parent contract definition.
    pub description: String,
}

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

/// Synchronous read client with a finite timeout and no automatic retries.
/// Calling from async code requires a blocking task.
#[derive(Debug, Clone)]
pub struct InfoClient {
    client: Client,
    endpoint: String,
    max_response_bytes: u64,
}

impl InfoClient {
    /// Create a client for an `/info` URL. Only read request variants are exposed.
    /// # Errors
    /// Returns a transport error if TLS/client setup fails.
    pub fn new(endpoint: impl Into<String>) -> Result<Self, Error> {
        Ok(Self {
            client: client()?,
            endpoint: endpoint.into(),
            max_response_bytes: DEFAULT_RESPONSE_LIMIT,
        })
    }

    /// Set a hard response-body limit. Defaults to 8 MiB; oversized reads fail.
    #[must_use]
    pub fn with_response_limit(mut self, max_bytes: u64) -> Self {
        self.max_response_bytes = max_bytes;
        self
    }

    fn post<T: DeserializeOwned>(&self, request: &serde_json::Value) -> Result<T, Error> {
        let response = self
            .client
            .post(&self.endpoint)
            .json(request)
            .send()?
            .error_for_status()?;
        decode(response, self.max_response_bytes)
    }

    /// Fetch event metadata and the template registry once for local discovery.
    /// # Errors
    /// Returns transport or decoding errors from either read.
    pub fn event_catalog(&self) -> Result<crate::events::EventCatalog, Error> {
        let meta = self.outcome_meta()?;
        let templates = self.templates()?;
        Ok(crate::events::EventCatalog::from_snapshot(
            &meta, &templates,
        ))
    }

    /// Retrieve all live protocol outcomes and questions, across venues.
    /// # Errors
    /// Returns HTTP/JSON errors, including missing snapshot arrays.
    pub fn outcome_meta(&self) -> Result<OutcomeMeta, Error> {
        let value: serde_json::Value = self.post(&json!({"type":"outcomeMeta"}))?;
        if !value
            .get("outcomes")
            .is_some_and(serde_json::Value::is_array)
            || !value
                .get("questions")
                .is_some_and(serde_json::Value::is_array)
        {
            return Err(Error::Protocol(
                "outcomeMeta requires outcomes and questions arrays".into(),
            ));
        }
        Ok(serde_json::from_value(value)?)
    }

    /// Read native token metadata for resolving quote-token identities.
    /// # Errors
    /// Returns bounded HTTP/JSON errors; `tokens` must be present.
    pub fn spot_meta(&self) -> Result<SpotMeta, Error> {
        self.post(&json!({"type":"spotMeta"}))
    }

    /// Retrieve an authoritative settled outcome. Null means unknown or unsettled.
    /// # Errors
    /// Returns transport/JSON errors or an identity mismatch.
    pub fn settled_outcome(&self, outcome: u64) -> Result<Option<SettledOutcome>, Error> {
        let result: Option<SettledOutcome> =
            self.post(&json!({"type":"settledOutcome","outcome":outcome}))?;
        if result.as_ref().is_some_and(|r| r.spec.outcome != outcome) {
            return Err(Error::Protocol(
                "settled outcome differs from request".into(),
            ));
        }
        Ok(result)
    }

    /// Retrieve the current template registry.
    /// # Errors
    /// Returns HTTP/JSON errors.
    pub fn templates(&self) -> Result<Vec<Template>, Error> {
        self.post(&json!({"type":"outcomeTemplates"}))
    }

    /// Read a per-side book. Null means no snapshot is available.
    /// # Errors
    /// Returns HTTP/JSON errors or an identity mismatch.
    pub fn book(&self, coin: &str) -> Result<Option<Book>, Error> {
        let book: Option<Book> = self.post(&json!({"type":"l2Book","coin":coin}))?;
        if book.as_ref().is_some_and(|b| b.coin != coin) {
            return Err(Error::Protocol("book coin differs from request".into()));
        }
        Ok(book)
    }

    /// Read the exchange's bounded recent-trade sample.
    /// # Errors
    /// Returns HTTP/JSON errors or an identity mismatch.
    pub fn trades(&self, coin: &str) -> Result<Vec<Trade>, Error> {
        let trades: Vec<Trade> = self.post(&json!({"type":"recentTrades","coin":coin}))?;
        if trades.iter().any(|t| t.coin != coin) {
            return Err(Error::Protocol("trade coin differs from request".into()));
        }
        Ok(trades)
    }
}

fn client() -> Result<Client, reqwest::Error> {
    Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()
}

fn decode<T: DeserializeOwned>(
    response: reqwest::blocking::Response,
    max_bytes: u64,
) -> Result<T, Error> {
    if response.content_length().is_some_and(|n| n > max_bytes) {
        return Err(Error::Protocol("response exceeds byte limit".into()));
    }
    let mut bytes = Vec::new();
    response
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Protocol("response body read failed".into()))?;
    if bytes.len() as u64 > max_bytes {
        return Err(Error::Protocol("response exceeds byte limit".into()));
    }
    Ok(serde_json::from_slice(&bytes)?)
}

/// Separate public payout reader; no Monarch administrative access.
#[derive(Debug, Clone)]
pub struct RewardsClient {
    client: Client,
    base: String,
    max_response_bytes: u64,
}

impl RewardsClient {
    /// Construct a payout client with an explicit public base URL.
    /// # Errors
    /// Returns an error if client setup fails.
    pub fn new(base: impl Into<String>) -> Result<Self, Error> {
        Ok(Self {
            client: client()?,
            base: base.into().trim_end_matches('/').into(),
            max_response_bytes: DEFAULT_RESPONSE_LIMIT,
        })
    }
    /// Set a hard response-body limit. Defaults to 8 MiB; oversized reads fail.
    #[must_use]
    pub fn with_response_limit(mut self, max_bytes: u64) -> Self {
        self.max_response_bytes = max_bytes;
        self
    }
    /// Read programme totals.
    /// # Errors
    /// Returns HTTP/JSON errors.
    pub fn totals(&self) -> Result<RewardTotals, Error> {
        let response = self
            .client
            .get(format!("{}/v1/rewards", self.base))
            .send()?
            .error_for_status()?;
        decode(response, self.max_response_bytes)
    }
    /// Read the latest 500 finalized periods. This is not a complete history.
    /// # Errors
    /// Returns HTTP/JSON errors.
    pub fn periods(&self) -> Result<RewardPeriods, Error> {
        let response = self
            .client
            .get(format!("{}/v1/rewards/periods?limit=500", self.base))
            .send()?
            .error_for_status()?;
        decode(response, self.max_response_bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coin_names_and_exact_wire_values() {
        assert_eq!(side_coin(123, Side::First), "#1230");
        assert_eq!(side_coin(u64::MAX, Side::Second), "#184467440737095516151");
        let b: Book = serde_json::from_str(
            r##"{"coin":"#1230","time":1,"levels":[[{"px":"0.123456789012345678","sz":"1234567890.1","n":2}],[]]}"##,
        )
        .unwrap();
        assert_eq!(b.levels[0][0].px, "0.123456789012345678");
        assert!(serde_json::from_str::<Book>(r#"{"coin":"x","time":1,"levels":[[]]}"#).is_err());
        assert!(serde_json::from_str::<RewardPeriods>("{}").is_err());
    }
}
