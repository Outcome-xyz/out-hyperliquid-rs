//! Account history and marked outcome positions.
use std::{
    collections::HashMap,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use alloy_primitives::Address;
use bigdecimal::{BigDecimal, RoundingMode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Balance, Error, Fill, InfoClient};
use crate::{
    OutcomeMeta,
    events::{EventCatalog, EventQuery},
};

/// One non-funding ledger event. Delta fields depend on the exchange's event type.
#[derive(Debug, Deserialize)]
pub struct LedgerUpdate {
    /// Unix milliseconds.
    pub time: u64,
    /// Exchange transaction hash.
    pub hash: String,
    /// Exchange-tagged delta, including fields for new or unknown event types.
    pub delta: serde_json::Map<String, Value>,
}

/// Outcome trade activity from a bounded exchange fill window.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    /// Trade ID.
    pub id: String,
    /// Activity kind, currently trade.
    pub r#type: &'static str,
    /// Numeric outcome ID as text.
    pub market_id: String,
    /// Original instrument name.
    pub outcome: String,
    /// buy or sell.
    pub side: &'static str,
    /// Execution price.
    pub price: String,
    /// Executed shares.
    pub size: String,
    /// Unix milliseconds.
    pub timestamp: u64,
}

/// A marked position for a nonzero outcome balance.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Position {
    /// Outcome ID.
    pub market_id: String,
    /// Metadata event title.
    pub event_title: String,
    /// Rendered event title.
    pub parsed_event_title: String,
    /// Wire market question.
    pub market_question: String,
    /// Rendered market question.
    pub parsed_market_question: String,
    /// Balance coin as returned by the exchange.
    pub outcome: String,
    /// Wire side name or a fallback for an unknown market.
    pub outcome_name: String,
    /// Rendered side name.
    pub parsed_outcome_name: String,
    /// Six-place share balance.
    pub shares: String,
    /// Average entry price per share.
    pub avg_cost: String,
    /// Midprice, or zero when absent (pinned SDK convention).
    pub current_price: String,
    /// Marked value minus entry notional.
    pub unrealized_pnl: String,
    /// Payout if this side wins.
    pub potential_payout: String,
    /// The account adapter reports held positions as active.
    pub event_status: &'static str,
}

fn instrument(coin: &str) -> Option<(u64, Option<usize>)> {
    let digits = coin.strip_prefix(['@', '#', '+'])?;
    if !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if coin.starts_with('@') {
        return Some((digits.parse().ok()?, None));
    }
    let (id, side) = digits.split_at_checked(digits.len().checked_sub(1)?)?;
    let index = match side {
        "0" => 0,
        "1" => 1,
        _ => return None,
    };
    Some((id.parse().ok()?, Some(index)))
}

fn decimal(s: &str) -> Result<BigDecimal, Error> {
    // Exchange amounts use plain decimal notation. Reject exponents before formatting.
    let unsigned = s.strip_prefix('-').unwrap_or(s);
    let valid = |d: &str| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit());
    if !unsigned
        .split_once('.')
        .map_or_else(|| valid(unsigned), |(w, f)| valid(w) && valid(f))
    {
        return Err(Error::Protocol("invalid portfolio decimal".into()));
    }
    s.parse()
        .map_err(|_| Error::Protocol("invalid portfolio decimal".into()))
}

fn fixed(d: &BigDecimal) -> String {
    d.with_scale_round(6, RoundingMode::HalfUp)
        .to_plain_string()
}

fn marked_positions(
    balances: Vec<Balance>,
    mids: &HashMap<String, String>,
    meta: &OutcomeMeta,
    catalog: &EventCatalog,
) -> Result<Vec<Position>, Error> {
    let names: HashMap<_, _> = catalog
        .list(EventQuery {
            limit: usize::MAX,
            ..EventQuery::default()
        })
        .flat_map(|e| e.markets.iter().map(move |m| (m.outcome, (e, m))))
        .collect();
    let raw: HashMap<_, _> = meta.outcomes.iter().map(|o| (o.outcome, o)).collect();
    let mut positions = Vec::new();
    for b in balances {
        let Some((id, side)) = instrument(&b.coin) else {
            continue;
        };
        let shares = decimal(&b.total)?;
        if shares == 0 {
            continue;
        }
        let entry = decimal(&b.entry_ntl)?;
        let mid_coin = b.coin.strip_prefix('+').map(|s| format!("#{s}"));
        let current_price = mids
            .get(mid_coin.as_deref().unwrap_or(&b.coin))
            .map_or("0", String::as_str);
        let pnl = decimal(current_price)? * &shares - &entry;
        let names = names.get(&id);
        let raw = raw.get(&id);
        let fallback = || side.map_or_else(|| b.coin.clone(), |i| format!("Side {i}"));
        let outcome_name = side
            .and_then(|i| raw?.side_specs.get(i))
            .map_or_else(fallback, |s| s.name.clone());
        let parsed_outcome_name = side
            .and_then(|i| names?.1.sides.get(i))
            .map_or_else(|| outcome_name.clone(), |s| s.name.clone());
        positions.push(Position {
            market_id: id.to_string(),
            event_title: names.map_or("", |(e, _)| &e.title).to_owned(),
            parsed_event_title: names.map_or("", |(e, _)| &e.display_title).to_owned(),
            market_question: raw
                .map_or("", |o| {
                    if o.name == "Recurring" {
                        names.map_or("", |(_, m)| &m.name)
                    } else {
                        &o.name
                    }
                })
                .to_owned(),
            parsed_market_question: names.map_or("", |(_, m)| &m.name).to_owned(),
            shares: fixed(&shares),
            avg_cost: fixed(&(&entry / &shares)),
            potential_payout: fixed(&shares),
            current_price: current_price.to_owned(),
            unrealized_pnl: fixed(&pnl),
            outcome_name,
            parsed_outcome_name,
            outcome: b.coin,
            event_status: "active",
        });
    }
    Ok(positions)
}

impl InfoClient {
    /// Current mids keyed by exchange instrument (outcome sides use #).
    /// # Errors
    /// Returns HTTP and response decoding errors.
    pub fn all_mids(&self) -> Result<HashMap<String, String>, Error> {
        self.post(&json!({"type":"allMids"}))
    }

    /// Aggregated fills across venues, most recent first, within the exchange's response window.
    /// # Errors
    /// Rejects reversed time bounds and returns HTTP and decoding errors.
    pub fn fills_by_time(&self, user: Address, start: u64, end: u64) -> Result<Vec<Fill>, Error> {
        if start > end {
            return Err(Error::Protocol("start time exceeds end time".into()));
        }
        self.post(&json!({"type":"userFillsByTime","user":format!("{user:#x}"),"startTime":start,"endTime":end,"aggregateByTime":true,"reversed":true,"dex":"ALL_DEXS"}))
    }

    /// Non-funding ledger updates in the exchange's available account history.
    /// # Errors
    /// Returns HTTP and response decoding errors.
    pub fn ledger_updates(&self, user: Address) -> Result<Vec<LedgerUpdate>, Error> {
        self.post(&json!({"type":"userNonFundingLedgerUpdates","user":format!("{user:#x}")}))
    }

    /// Outcome trade activity for a Unix millisecond interval. Exchange history limits apply.
    /// # Errors
    /// Returns invalid time range, HTTP or response errors.
    pub fn activity_by_time(
        &self,
        user: Address,
        start: u64,
        end: u64,
    ) -> Result<Vec<Activity>, Error> {
        let mut activity = Vec::new();
        for f in self.fills_by_time(user, start, end)? {
            let Some((id, _)) = instrument(&f.coin) else {
                continue;
            };
            let side = match f.side.as_str() {
                "B" => "buy",
                "A" => "sell",
                _ => return Err(Error::Protocol("unknown fill side".into())),
            };
            activity.push(Activity {
                id: f.tid.to_string(),
                r#type: "trade",
                market_id: id.to_string(),
                outcome: f.coin,
                side,
                price: f.px,
                size: f.sz,
                timestamp: f.time,
            });
        }
        Ok(activity)
    }

    /// Outcome activity over the last 30 days, subject to the exchange history limits.
    /// # Errors
    /// Returns clock, transport and response errors.
    pub fn activity(&self, user: Address) -> Result<Vec<Activity>, Error> {
        let end = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|d| u64::try_from(d.as_millis()).ok())
            .ok_or_else(|| Error::Protocol("invalid system time".into()))?;
        self.activity_by_time(user, end.saturating_sub(30 * 86_400_000), end)
    }

    /// Fetch positions using current spot balances, mids and event metadata.
    /// # Errors
    /// Returns transport, decoding and decimal errors. Reads are separate exchange snapshots.
    pub fn positions(&self, user: Address) -> Result<Vec<Position>, Error> {
        let balances = self.spot_balances(user)?;
        let mids = self.all_mids()?;
        let meta = self.outcome_meta()?;
        let catalog = EventCatalog::from_snapshot(&meta, &self.templates()?);
        marked_positions(balances, &mids, &meta, &catalog)
    }

    /// Pull-based blocking position updates. The first call to next fetches immediately.
    /// Subsequent polls wait ten seconds after the previous request finishes. Each poll
    /// yields its own result; drop the iterator to stop. No background task is spawned.
    pub fn position_updates(
        &self,
        user: Address,
    ) -> impl Iterator<Item = Result<Vec<Position>, Error>> + '_ {
        let mut finished: Option<Instant> = None;
        std::iter::from_fn(move || {
            if let Some(t) = finished {
                std::thread::sleep(Duration::from_secs(10).saturating_sub(t.elapsed()));
            }
            let value = self.positions(user);
            finished = Some(Instant::now());
            Some(value)
        })
    }
}
