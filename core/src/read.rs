//! Public market and account snapshots. Requests require no wallet signature.
//! Amounts remain decimal strings; consumers choose their exact arithmetic policy.

mod market;
pub use market::{Candle, MarketPrice, SpotContext};
mod portfolio;
pub use portfolio::{Activity, LedgerUpdate, Position};
mod account;
mod body;
#[cfg(feature = "async")]
mod nonblocking;
mod observe;
mod request;

pub use account::{Balance, Fill, OpenOrder, OrderStatus};
#[cfg(feature = "async")]
pub use nonblocking::AsyncInfoClient;
pub(crate) use observe::Hook;

/// Plumbing shared with `outcome-hip4-client`. Not part of the public API.
#[doc(hidden)]
pub mod internal {
    #[cfg(feature = "async")]
    pub use super::body::read_capped_async;
    pub use super::body::{BodyFailure, io_timed_out, read_capped};
    pub use super::observe::Hook;
}
pub use observe::{Call, CallResult, Endpoint, Observer};
pub use request::{
    AbstractionMode, AllMidsRequest, AllPerpMetasRequest, BookRequest, DeployerLimits,
    DeployerLimitsRequest, ExchangeStatus, ExchangeStatusRequest, OutcomeContext,
    OutcomeContextsRequest, OutcomeMetaRequest, PerpAsset, PerpDex, PerpDexsRequest, PerpMeta,
    RateBudget, Request, SettledOutcomeRequest, SpotMetaRequest, TemplatesRequest, TradesRequest,
    UnknownMode, UserAbstractionRequest, UserRateLimitRequest, live_perps,
};

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::{Duration, Instant},
};

use alloy_primitives::Address;
use observe::read_result;

use reqwest::blocking::Client;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{OutcomeMeta, Template};

const DEFAULT_RESPONSE_LIMIT: u64 = 8 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(15);

/// Public Outcome payout service, as published in the TypeScript SDK.
pub const REWARDS_URL: &str = "https://pd-liquidity-rewards-payouts.outcome-e91.workers.dev";

/// Read transport/protocol failure. HTTP status remains available on the source.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The call ran past its timeout, before or after the headers arrived. Every timeout,
    /// blocking or async, is reported here and never as [`Error::Http`].
    #[error("request timed out")]
    Timeout,
    /// Request, HTTP status, or response decoding failed.
    #[error(transparent)]
    Http(reqwest::Error),
    /// The response does not have the required protocol shape.
    #[error("invalid response: {0}")]
    Protocol(String),
    /// Wire JSON decoding failed.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        if error.is_timeout() {
            Self::Timeout
        } else {
            Self::Http(error)
        }
    }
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
/// Calling from async code requires a blocking task, or [`AsyncInfoClient`] with the
/// `async` feature.
#[derive(Debug, Clone)]
pub struct InfoClient {
    client: Client,
    endpoint: String,
    max_response_bytes: u64,
    timeout: Duration,
    hook: Hook,
}

impl InfoClient {
    /// Create a client for an `/info` URL. Only read request variants are exposed.
    /// # Errors
    /// Returns a transport error if TLS/client setup fails.
    pub fn new(endpoint: impl Into<String>) -> Result<Self, Error> {
        Ok(Self {
            client: client(TIMEOUT)?,
            endpoint: endpoint.into(),
            max_response_bytes: DEFAULT_RESPONSE_LIMIT,
            timeout: TIMEOUT,
            hook: Hook::default(),
        })
    }

    /// Set a hard response-body limit. Defaults to 8 MiB; oversized reads fail.
    #[must_use]
    pub fn with_response_limit(mut self, max_bytes: u64) -> Self {
        self.max_response_bytes = max_bytes;
        self
    }

    /// Replace the default 15-second timeout. It bounds connecting and the headers, and
    /// reading stops once it has passed, so a call takes at most twice this long.
    /// # Errors
    /// Returns a transport error if the client cannot be rebuilt.
    pub fn with_timeout(mut self, timeout: Duration) -> Result<Self, Error> {
        self.client = client(timeout)?;
        self.timeout = timeout;
        Ok(self)
    }

    /// Report every call to `observer`, for metrics or tracing.
    #[must_use]
    pub fn with_observer(mut self, observer: Arc<dyn Observer>) -> Self {
        self.hook = Hook::new(observer);
        self
    }

    /// Send any typed request.
    /// # Errors
    /// Returns HTTP errors, or the request's own decoding errors.
    pub fn request<R: Request>(&self, request: &R) -> Result<R::Output, Error> {
        let started = Instant::now();
        let result = self
            .send(&request.payload())
            .and_then(|body| request.decode(body));
        self.hook.emit(
            Endpoint::Info,
            request.kind(),
            read_result(&result),
            started.elapsed(),
        );
        result
    }

    fn send(&self, payload: &serde_json::Value) -> Result<serde_json::Value, Error> {
        let deadline = Instant::now() + self.timeout;
        let response = self
            .client
            .post(&self.endpoint)
            .json(payload)
            .send()?
            .error_for_status()?;
        decode(response, self.max_response_bytes, deadline)
    }

    fn post<T: DeserializeOwned>(&self, payload: &serde_json::Value) -> Result<T, Error> {
        let started = Instant::now();
        let result = self
            .send(payload)
            .and_then(|body| Ok(serde_json::from_value(body)?));
        let kind = payload
            .get("type")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown");
        self.hook.emit(
            Endpoint::Info,
            kind,
            read_result(&result),
            started.elapsed(),
        );
        result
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

    /// Listed perp names across every dex, from `perpDexs` and `allPerpMetas`.
    /// # Errors
    /// Returns HTTP/JSON errors, or a protocol error if the two reads disagree.
    pub fn live_perps(&self) -> Result<BTreeSet<String>, Error> {
        let dexs = self.request(&PerpDexsRequest)?;
        let metas = self.request(&AllPerpMetasRequest)?;
        live_perps(&dexs, &metas)
    }
}

/// Typed convenience reads, generated identically for the blocking and async clients.
macro_rules! typed_reads {
    ($($(#[$doc:meta])* fn $name:ident($($arg:ident: $ty:ty),*) -> $out:ty = $request:expr;)*) => {
        impl InfoClient {
            $($(#[$doc])* pub fn $name(&self, $($arg: $ty),*) -> Result<$out, Error> {
                self.request(&$request)
            })*
        }

        #[cfg(feature = "async")]
        impl AsyncInfoClient {
            $($(#[$doc])* pub async fn $name(&self, $($arg: $ty),*) -> Result<$out, Error> {
                self.request(&$request).await
            })*
        }
    };
}

typed_reads! {
    /// Retrieve all live protocol outcomes and questions, across venues.
    /// # Errors
    /// Returns HTTP/JSON errors, including missing snapshot arrays.
    fn outcome_meta() -> OutcomeMeta = OutcomeMetaRequest;

    /// Read native token metadata for resolving quote-token identities.
    /// # Errors
    /// Returns bounded HTTP/JSON errors; `tokens` must be present.
    fn spot_meta() -> SpotMeta = SpotMetaRequest;

    /// Retrieve an authoritative settled outcome. Null means unknown or unsettled.
    /// # Errors
    /// Returns transport/JSON errors or an identity mismatch.
    fn settled_outcome(outcome: u64) -> Option<SettledOutcome> = SettledOutcomeRequest { outcome };

    /// Retrieve the current template registry.
    /// # Errors
    /// Returns HTTP/JSON errors.
    fn templates() -> Vec<Template> = TemplatesRequest;

    /// Read a per-side book. Null means no snapshot is available.
    /// # Errors
    /// Returns HTTP/JSON errors or an identity mismatch.
    fn book(coin: &str) -> Option<Book> = BookRequest { coin: coin.into() };

    /// Read the exchange's bounded recent-trade sample.
    /// # Errors
    /// Returns HTTP/JSON errors or an identity mismatch.
    fn trades(coin: &str) -> Vec<Trade> = TradesRequest { coin: coin.into() };

    /// Read a venue's remaining deployer allowance; `None` for an unknown venue.
    /// # Errors
    /// Returns HTTP/JSON errors, including a negative allowance.
    fn deployer_limits(venue: &str) -> Option<DeployerLimits> = DeployerLimitsRequest { venue: venue.into() };

    /// Read the exchange status, including the server clock.
    /// # Errors
    /// Returns HTTP/JSON errors.
    fn exchange_status() -> ExchangeStatus = ExchangeStatusRequest;

    /// Read an address's request budget. `None` when it has no record.
    /// # Errors
    /// Returns HTTP/JSON errors.
    fn user_rate_limit(user: Address) -> Option<RateBudget> = UserRateLimitRequest { user };

    /// Read an account's abstraction mode.
    /// # Errors
    /// Returns HTTP/JSON errors.
    fn user_abstraction(user: Address) -> Option<AbstractionMode> = UserAbstractionRequest { user };

    /// Read market contexts for every outcome side coin; empty when none are live.
    /// # Errors
    /// Returns HTTP/JSON errors, or a protocol error if the contexts array is missing.
    fn outcome_contexts() -> BTreeMap<String, OutcomeContext> = OutcomeContextsRequest;

    /// Read mid prices keyed by coin, as published text.
    /// # Errors
    /// Returns HTTP/JSON errors.
    fn all_mids() -> std::collections::HashMap<String, String> = AllMidsRequest;
}

fn client(timeout: Duration) -> Result<Client, reqwest::Error> {
    Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .build()
}

fn decode<T: DeserializeOwned>(
    response: reqwest::blocking::Response,
    max_bytes: u64,
    deadline: Instant,
) -> Result<T, Error> {
    if response.content_length().is_some_and(|n| n > max_bytes) {
        return Err(Error::Protocol("response exceeds byte limit".into()));
    }
    let expected = response.content_length();
    match body::read_capped(response, max_bytes, deadline, expected) {
        Ok(bytes) => parse_limited(&bytes, max_bytes),
        Err(body::BodyFailure::TooLarge) => {
            Err(Error::Protocol("response exceeds byte limit".into()))
        }
        Err(body::BodyFailure::Timeout) => Err(Error::Timeout),
        Err(body::BodyFailure::Transport(error)) => Err(body_error(error)),
    }
}

/// Keeps the transport error behind a failed blocking body read.
fn body_error(error: std::io::Error) -> Error {
    let transport = error
        .into_inner()
        .and_then(|inner| inner.downcast::<reqwest::Error>().ok());
    match transport {
        Some(error) => Error::from(*error),
        None => Error::Protocol("response body read failed".into()),
    }
}

pub(crate) fn parse_limited<T: DeserializeOwned>(bytes: &[u8], max_bytes: u64) -> Result<T, Error> {
    if bytes.len() as u64 > max_bytes {
        return Err(Error::Protocol("response exceeds byte limit".into()));
    }
    Ok(serde_json::from_slice(bytes)?)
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
            client: client(TIMEOUT)?,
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
        let deadline = Instant::now() + TIMEOUT;
        let response = self
            .client
            .get(format!("{}/v1/rewards", self.base))
            .send()?
            .error_for_status()?;
        decode(response, self.max_response_bytes, deadline)
    }
    /// Read the latest 500 finalized periods. This is not a complete history.
    /// # Errors
    /// Returns HTTP/JSON errors.
    pub fn periods(&self) -> Result<RewardPeriods, Error> {
        let deadline = Instant::now() + TIMEOUT;
        let response = self
            .client
            .get(format!("{}/v1/rewards/periods?limit=500", self.base))
            .send()?
            .error_for_status()?;
        decode(response, self.max_response_bytes, deadline)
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
