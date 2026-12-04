//! Typed `/info` requests, shared by the blocking and async clients.
//!
//! Response types are `#[non_exhaustive]` and have no public constructors: build test
//! fixtures with `serde_json::from_value`.
//!
//! Each request owns its payload and its response decoding, so both transports read the
//! same wire contract and a new request never needs transport changes.

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::Address;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Book, Error, SettledOutcome, SpotMeta, Trade};
use crate::{OutcomeMeta, Template};

mod sealed {
    pub trait Sealed {}
}

/// One `/info` request and the decoding of its response.
///
/// Sealed: this trait's methods may change without a major version, and new requests may
/// be added. Existing request types keep their constructors; a request that gains a
/// parameter gets a new type or constructor rather than a changed one. Send any of them with
/// `InfoClient::request` or `AsyncInfoClient::request`.
pub trait Request: sealed::Sealed {
    /// The decoded response.
    type Output;

    /// The `type` tag sent to `/info`, also reported to an [`Observer`](super::Observer).
    fn kind(&self) -> &'static str;

    /// The JSON body to POST.
    #[doc(hidden)]
    fn payload(&self) -> Value;

    /// Decodes the response body.
    #[doc(hidden)]
    /// # Errors
    /// Returns [`Error::Json`] or [`Error::Protocol`] when the body does not match the contract.
    fn decode(&self, body: Value) -> Result<Self::Output, Error>;
}

/// All live outcomes and questions, across venues.
#[derive(Debug, Clone, Copy, Default)]
pub struct OutcomeMetaRequest;

impl sealed::Sealed for OutcomeMetaRequest {}

impl Request for OutcomeMetaRequest {
    type Output = OutcomeMeta;
    fn kind(&self) -> &'static str {
        "outcomeMeta"
    }
    fn payload(&self) -> Value {
        json!({"type": "outcomeMeta"})
    }
    fn decode(&self, body: Value) -> Result<OutcomeMeta, Error> {
        if !body.get("outcomes").is_some_and(Value::is_array)
            || !body.get("questions").is_some_and(Value::is_array)
        {
            return Err(Error::Protocol(
                "outcomeMeta requires outcomes and questions arrays".into(),
            ));
        }
        Ok(serde_json::from_value(body)?)
    }
}

/// The current template registry.
#[derive(Debug, Clone, Copy, Default)]
pub struct TemplatesRequest;

impl sealed::Sealed for TemplatesRequest {}

impl Request for TemplatesRequest {
    type Output = Vec<Template>;
    fn kind(&self) -> &'static str {
        "outcomeTemplates"
    }
    fn payload(&self) -> Value {
        json!({"type": "outcomeTemplates"})
    }
    fn decode(&self, body: Value) -> Result<Vec<Template>, Error> {
        Ok(serde_json::from_value(body)?)
    }
}

/// Native token metadata.
#[derive(Debug, Clone, Copy, Default)]
pub struct SpotMetaRequest;

impl sealed::Sealed for SpotMetaRequest {}

impl Request for SpotMetaRequest {
    type Output = SpotMeta;
    fn kind(&self) -> &'static str {
        "spotMeta"
    }
    fn payload(&self) -> Value {
        json!({"type": "spotMeta"})
    }
    fn decode(&self, body: Value) -> Result<SpotMeta, Error> {
        Ok(serde_json::from_value(body)?)
    }
}

/// An authoritative settled outcome. `None` means unknown or unsettled.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct SettledOutcomeRequest {
    /// The outcome index.
    pub outcome: u64,
}

impl SettledOutcomeRequest {
    /// The settlement of `outcome`.
    #[must_use]
    pub fn new(outcome: u64) -> Self {
        Self { outcome }
    }
}

impl sealed::Sealed for SettledOutcomeRequest {}

impl Request for SettledOutcomeRequest {
    type Output = Option<SettledOutcome>;
    fn kind(&self) -> &'static str {
        "settledOutcome"
    }
    fn payload(&self) -> Value {
        json!({"type": "settledOutcome", "outcome": self.outcome})
    }
    fn decode(&self, body: Value) -> Result<Option<SettledOutcome>, Error> {
        let result: Option<SettledOutcome> = serde_json::from_value(body)?;
        if result
            .as_ref()
            .is_some_and(|r| r.spec.outcome != self.outcome)
        {
            return Err(Error::Protocol(
                "settled outcome differs from request".into(),
            ));
        }
        Ok(result)
    }
}

/// A per-side book. `None` means no snapshot is available.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct BookRequest {
    /// The per-side coin, for example `#1230`.
    pub coin: String,
}

impl BookRequest {
    /// The book of one side coin.
    #[must_use]
    pub fn new(coin: impl Into<String>) -> Self {
        Self { coin: coin.into() }
    }
}

impl sealed::Sealed for BookRequest {}

impl Request for BookRequest {
    type Output = Option<Book>;
    fn kind(&self) -> &'static str {
        "l2Book"
    }
    fn payload(&self) -> Value {
        json!({"type": "l2Book", "coin": self.coin})
    }
    fn decode(&self, body: Value) -> Result<Option<Book>, Error> {
        let book: Option<Book> = serde_json::from_value(body)?;
        if book.as_ref().is_some_and(|b| b.coin != self.coin) {
            return Err(Error::Protocol("book coin differs from request".into()));
        }
        Ok(book)
    }
}

/// The exchange's bounded recent-trade sample.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct TradesRequest {
    /// The per-side coin.
    pub coin: String,
}

impl TradesRequest {
    /// Recent trades of one side coin.
    #[must_use]
    pub fn new(coin: impl Into<String>) -> Self {
        Self { coin: coin.into() }
    }
}

impl sealed::Sealed for TradesRequest {}

impl Request for TradesRequest {
    type Output = Vec<Trade>;
    fn kind(&self) -> &'static str {
        "recentTrades"
    }
    fn payload(&self) -> Value {
        json!({"type": "recentTrades", "coin": self.coin})
    }
    fn decode(&self, body: Value) -> Result<Vec<Trade>, Error> {
        let trades: Vec<Trade> = serde_json::from_value(body)?;
        if trades.iter().any(|t| t.coin != self.coin) {
            return Err(Error::Protocol("trade coin differs from request".into()));
        }
        Ok(trades)
    }
}

/// A deployer's remaining outcome allowance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct DeployerLimits {
    /// Outcomes the venue may still register today.
    pub n_daily_outcomes_remaining: u64,
    /// Further outcomes the venue may hold live at once.
    pub n_active_outcomes_remaining: u64,
}

/// The remaining allowance of one venue: `None` when the exchange knows no such venue.
/// Negative values are refused by decoding.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct DeployerLimitsRequest {
    /// The venue name.
    pub venue: String,
}

impl DeployerLimitsRequest {
    /// The allowance of `venue`.
    #[must_use]
    pub fn new(venue: impl Into<String>) -> Self {
        Self {
            venue: venue.into(),
        }
    }
}

impl sealed::Sealed for DeployerLimitsRequest {}

impl Request for DeployerLimitsRequest {
    type Output = Option<DeployerLimits>;
    fn kind(&self) -> &'static str {
        "outcomeDeployerLimits"
    }
    fn payload(&self) -> Value {
        json!({"type": "outcomeDeployerLimits", "venue": self.venue})
    }
    fn decode(&self, body: Value) -> Result<Option<DeployerLimits>, Error> {
        Ok(serde_json::from_value(body)?)
    }
}

/// Exchange status, read for its server clock.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ExchangeStatus {
    /// Server time in Unix milliseconds.
    pub time: u64,
}

/// The exchange's status and server clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct ExchangeStatusRequest;

impl sealed::Sealed for ExchangeStatusRequest {}

impl Request for ExchangeStatusRequest {
    type Output = ExchangeStatus;
    fn kind(&self) -> &'static str {
        "exchangeStatus"
    }
    fn payload(&self) -> Value {
        json!({"type": "exchangeStatus"})
    }
    fn decode(&self, body: Value) -> Result<ExchangeStatus, Error> {
        Ok(serde_json::from_value(body)?)
    }
}

/// One address's request budget.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct RateBudget {
    /// Cumulative traded volume, as a decimal string.
    pub cum_vlm: String,
    /// Requests used.
    pub n_requests_used: u64,
    /// Request cap.
    pub n_requests_cap: u64,
    /// Requests available above the cap.
    pub n_requests_surplus: u64,
}

/// An address's request budget. `None` when the address has no record.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct UserRateLimitRequest {
    /// The address.
    pub user: Address,
}

impl UserRateLimitRequest {
    /// The request budget of `user`.
    #[must_use]
    pub fn new(user: Address) -> Self {
        Self { user }
    }
}

impl sealed::Sealed for UserRateLimitRequest {}

impl Request for UserRateLimitRequest {
    type Output = Option<RateBudget>;
    fn kind(&self) -> &'static str {
        "userRateLimit"
    }
    fn payload(&self) -> Value {
        json!({"type": "userRateLimit", "user": format!("{:#x}", self.user)})
    }
    fn decode(&self, body: Value) -> Result<Option<RateBudget>, Error> {
        Ok(serde_json::from_value(body)?)
    }
}

/// An account's abstraction mode.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AbstractionMode {
    /// `"default"`.
    Default,
    /// `"disabled"`.
    Disabled,
    /// Any other published mode. Only decoding or `From<&str>` builds it, so it never
    /// holds a known mode.
    Other(UnknownMode),
}

/// A published abstraction mode this SDK does not know yet.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct UnknownMode(String);

impl std::fmt::Display for AbstractionMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for AbstractionMode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for AbstractionMode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(Self::parse)
    }
}

impl From<&str> for AbstractionMode {
    /// Known modes always map to their variant, so `Other` never holds one.
    fn from(mode: &str) -> Self {
        Self::parse(mode.to_owned())
    }
}

impl AbstractionMode {
    fn parse(mode: String) -> Self {
        match mode.as_str() {
            "default" => Self::Default,
            "disabled" => Self::Disabled,
            _ => Self::Other(UnknownMode(mode)),
        }
    }

    /// The mode as published.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Default => "default",
            Self::Disabled => "disabled",
            Self::Other(mode) => &mode.0,
        }
    }
}

/// An account's abstraction mode. `None` when the exchange returns no mode.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct UserAbstractionRequest {
    /// The address.
    pub user: Address,
}

impl UserAbstractionRequest {
    /// The abstraction mode of `user`.
    #[must_use]
    pub fn new(user: Address) -> Self {
        Self { user }
    }
}

impl sealed::Sealed for UserAbstractionRequest {}

impl Request for UserAbstractionRequest {
    type Output = Option<AbstractionMode>;
    fn kind(&self) -> &'static str {
        "userAbstraction"
    }
    fn payload(&self) -> Value {
        json!({"type": "userAbstraction", "user": format!("{:#x}", self.user)})
    }
    fn decode(&self, body: Value) -> Result<Option<AbstractionMode>, Error> {
        Ok(serde_json::from_value(body)?)
    }
}

/// Market context for one outcome side coin. Amounts stay decimal strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct OutcomeContext {
    /// Per-side coin, for example `#1230`.
    pub coin: String,
    /// 24-hour notional volume.
    pub day_ntl_vlm: String,
    /// 24-hour volume in shares.
    pub day_base_vlm: String,
    /// Minted shares on this side.
    pub circulating_supply: String,
    /// Mark price.
    pub mark_px: String,
    /// Mid price; absent with an empty book.
    #[serde(default)]
    pub mid_px: Option<String>,
    /// Previous day's price.
    #[serde(default)]
    pub prev_day_px: Option<String>,
}

/// Contexts for every outcome side coin, keyed by coin, from `spotMetaAndAssetCtxs`.
/// Empty when no outcome is live; a protocol error only when the contexts array is missing.
#[derive(Debug, Clone, Copy, Default)]
pub struct OutcomeContextsRequest;

impl sealed::Sealed for OutcomeContextsRequest {}

impl Request for OutcomeContextsRequest {
    type Output = BTreeMap<String, OutcomeContext>;
    fn kind(&self) -> &'static str {
        "spotMetaAndAssetCtxs"
    }
    fn payload(&self) -> Value {
        json!({"type": "spotMetaAndAssetCtxs"})
    }
    fn decode(&self, body: Value) -> Result<BTreeMap<String, OutcomeContext>, Error> {
        let Value::Array(mut pair) = body else {
            return Err(Error::Protocol("spotMetaAndAssetCtxs is not a pair".into()));
        };
        let Some(Value::Array(contexts)) = (pair.len() > 1).then(|| pair.swap_remove(1)) else {
            return Err(Error::Protocol(
                "spotMetaAndAssetCtxs omitted asset contexts".into(),
            ));
        };
        let mut out = BTreeMap::new();
        for context in contexts {
            if context
                .get("coin")
                .and_then(Value::as_str)
                .is_some_and(|coin| coin.starts_with('#'))
            {
                let context: OutcomeContext = serde_json::from_value(context)?;
                if out.contains_key(&context.coin) {
                    return Err(Error::Protocol(format!(
                        "spotMetaAndAssetCtxs repeats {}",
                        context.coin
                    )));
                }
                out.insert(context.coin.clone(), context);
            }
        }
        Ok(out)
    }
}

/// Mid prices keyed by coin, as the exact decimal text published.
#[derive(Debug, Clone, Copy, Default)]
pub struct AllMidsRequest;

impl sealed::Sealed for AllMidsRequest {}

impl Request for AllMidsRequest {
    type Output = std::collections::HashMap<String, String>;
    fn kind(&self) -> &'static str {
        "allMids"
    }
    fn payload(&self) -> Value {
        json!({"type": "allMids"})
    }
    fn decode(&self, body: Value) -> Result<std::collections::HashMap<String, String>, Error> {
        Ok(serde_json::from_value(body)?)
    }
}

/// A builder-deployed perp dex. The first entry of `perpDexs` is `null`, the main dex.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct PerpDex {
    /// Dex name, the prefix of its asset names.
    pub name: String,
}

/// Perp dexes in registry order, `None` for the main dex.
#[derive(Debug, Clone, Copy, Default)]
pub struct PerpDexsRequest;

impl sealed::Sealed for PerpDexsRequest {}

impl Request for PerpDexsRequest {
    type Output = Vec<Option<PerpDex>>;
    fn kind(&self) -> &'static str {
        "perpDexs"
    }
    fn payload(&self) -> Value {
        json!({"type": "perpDexs"})
    }
    fn decode(&self, body: Value) -> Result<Vec<Option<PerpDex>>, Error> {
        Ok(serde_json::from_value(body)?)
    }
}

/// One perp asset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct PerpAsset {
    /// Asset name, prefixed `dex:` outside the main dex.
    pub name: String,
    /// Delisted assets stay in the universe with this set.
    #[serde(default)]
    pub is_delisted: bool,
}

/// One dex's perp universe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PerpMeta {
    /// Assets in index order.
    pub universe: Vec<PerpAsset>,
}

/// Perp universes for every dex, in the same order as `perpDexs`.
#[derive(Debug, Clone, Copy, Default)]
pub struct AllPerpMetasRequest;

impl sealed::Sealed for AllPerpMetasRequest {}

impl Request for AllPerpMetasRequest {
    type Output = Vec<PerpMeta>;
    fn kind(&self) -> &'static str {
        "allPerpMetas"
    }
    fn payload(&self) -> Value {
        json!({"type": "allPerpMetas"})
    }
    fn decode(&self, body: Value) -> Result<Vec<PerpMeta>, Error> {
        Ok(serde_json::from_value(body)?)
    }
}

/// Listed, tradeable perp names across every dex.
///
/// Names come from `metas`; `dexs` is used only to check the two reads agree on the dex
/// count, since a mismatch means the registry changed between them.
///
/// # Errors
/// Returns [`Error::Protocol`] on a length mismatch or an empty result.
pub fn live_perps(dexs: &[Option<PerpDex>], metas: &[PerpMeta]) -> Result<BTreeSet<String>, Error> {
    if dexs.len() != metas.len() {
        return Err(Error::Protocol(
            "perpDexs and allPerpMetas disagree on the dex count".into(),
        ));
    }
    let names: BTreeSet<String> = metas
        .iter()
        .flat_map(|meta| &meta.universe)
        .filter(|asset| {
            !asset.is_delisted && !asset.name.is_empty() && !asset.name.starts_with('#')
        })
        .map(|asset| asset.name.clone())
        .collect();
    if names.is_empty() {
        return Err(Error::Protocol("the live perp registry was empty".into()));
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deployer_limits_refuse_a_negative_allowance() {
        let ok = DeployerLimitsRequest::new("out")
            .decode(json!({"nDailyOutcomesRemaining": 791, "nActiveOutcomesRemaining": 5}))
            .unwrap()
            .unwrap();
        assert_eq!(
            DeployerLimitsRequest::new("zzzz")
                .decode(Value::Null)
                .unwrap(),
            None
        );
        assert_eq!(ok.n_active_outcomes_remaining, 5);
        assert!(
            DeployerLimitsRequest {
                venue: "out".into()
            }
            .decode(json!({"nDailyOutcomesRemaining": -1, "nActiveOutcomesRemaining": 5}))
            .is_err()
        );
    }

    #[test]
    fn rate_limit_and_abstraction_read_null_as_absent() {
        let user = UserRateLimitRequest {
            user: Address::ZERO,
        };
        assert_eq!(user.decode(Value::Null).unwrap(), None);
        let budget = user
            .decode(json!({"cumVlm":"0.0","nRequestsUsed":91,"nRequestsCap":10000,"nRequestsSurplus":0}))
            .unwrap()
            .unwrap();
        assert_eq!(budget.n_requests_used, 91);
        let mode = UserAbstractionRequest {
            user: Address::ZERO,
        };
        assert_eq!(mode.decode(Value::Null).unwrap(), None);
        assert_eq!(
            mode.decode(json!("disabled")).unwrap(),
            Some(AbstractionMode::Disabled)
        );
        assert_eq!(
            mode.decode(json!("unifiedAccount")).unwrap(),
            Some(AbstractionMode::from("unifiedAccount"))
        );
        assert_eq!(AbstractionMode::from("default"), AbstractionMode::Default);
        assert_eq!(
            AbstractionMode::from("unifiedAccount").as_str(),
            "unifiedAccount"
        );
        assert!(matches!(
            AbstractionMode::from("unifiedAccount"),
            AbstractionMode::Other(_)
        ));
        let mode = AbstractionMode::from("unifiedAccount");
        assert_eq!(
            serde_json::to_value(&mode).unwrap(),
            json!("unifiedAccount")
        );
        assert_eq!(
            serde_json::from_value::<AbstractionMode>(json!("default")).unwrap(),
            AbstractionMode::Default
        );
        assert_eq!(mode.to_string(), "unifiedAccount");
    }

    #[test]
    fn outcome_contexts_keep_only_outcome_coins_and_exact_text() {
        let body = json!([{"tokens": []}, [
            {"coin": "PURR/USDC", "dayNtlVlm": "1", "dayBaseVlm": "1", "circulatingSupply": "1", "markPx": "1"},
            {"coin": "#556630", "dayNtlVlm": "0.0", "dayBaseVlm": "0.0", "circulatingSupply": "4021.0",
             "markPx": "0.5", "midPx": null, "prevDayPx": "0.0", "totalSupply": "1"}
        ]]);
        let contexts = OutcomeContextsRequest.decode(body).unwrap();
        assert_eq!(contexts.len(), 1);
        let context = &contexts["#556630"];
        assert_eq!(context.circulating_supply, "4021.0");
        assert_eq!(context.mid_px, None);
        assert!(OutcomeContextsRequest.decode(json!([{}])).is_err());
        let twice = json!({"coin": "#10", "dayNtlVlm": "0", "dayBaseVlm": "0", "circulatingSupply": "0", "markPx": "0.5"});
        assert!(
            OutcomeContextsRequest
                .decode(json!([{}, [twice.clone(), twice]]))
                .is_err()
        );
    }

    #[test]
    fn live_perps_skip_delisted_and_require_matching_registries() {
        let dexs: Vec<Option<PerpDex>> =
            serde_json::from_value(json!([null, {"name": "xyz", "fullName": "XYZ"}])).unwrap();
        let metas: Vec<PerpMeta> = serde_json::from_value(json!([
            {"universe": [{"name": "BTC", "szDecimals": 5}, {"name": "MATIC", "isDelisted": true}]},
            {"universe": [{"name": "xyz:GOLD"}]}
        ]))
        .unwrap();
        let names = live_perps(&dexs, &metas).unwrap();
        assert_eq!(
            names.into_iter().collect::<Vec<_>>(),
            vec!["BTC".to_owned(), "xyz:GOLD".to_owned()]
        );
        assert!(live_perps(&dexs[..1], &metas).is_err());
        assert!(live_perps(&[], &[]).is_err());
    }

    #[test]
    fn all_mids_keep_the_published_text() {
        let mids = AllMidsRequest
            .decode(json!({"BTC": "97000.5", "#114920": "0.097195"}))
            .unwrap();
        assert_eq!(mids["#114920"], "0.097195");
    }
}
