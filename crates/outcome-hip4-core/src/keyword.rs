//! Reading a deployed outcome back.
//!
//! A deployed outcome carries its keyword values in its description, pipe-joined and sorted,
//! and its template in its name. That is enough to recover what the market is about, but two
//! things get in the way.
//!
//! **Template generations disagree on names.** `binaryPrice` says `perp` / `threshold` /
//! `time` where a protocol-generated `class:priceBinary` market says `underlying` /
//! `targetPrice` / `expiry`, and `priceTouch` says `target` where `binaryPrice` says
//! `threshold`. [`canonical_keywords`] resolves these to the names the current registry uses.
//!
//! **A template publishes up to two distinct times**: when the event happens, and the
//! deadline by which a resolution must be published. `sportsContest*` carries both, as
//! `scheduledStart` and `resolutionDeadline`; `binaryPrice` carries only `time`. Conflating
//! them makes every sports market look overdue the moment kickoff passes.
//!
//! The keyword names here were taken from the live registry rather than assumed.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{DateTime, Utc};

use crate::{Outcome, Question, parse_instance_description, parse_stamp, template_id_of_outcome};

/// Keywords that name the same thing under different names, mapped to the one the current
/// registry templates use.
///
/// Protocol-generated `class:` markets are the main source of the older names.
pub const KEYWORD_ALIASES: &[(&str, &str)] = &[
    ("underlying", "perp"),
    ("targetPrice", "threshold"),
    ("expiry", "time"),
];

/// Keywords that name when the event itself happens, most specific first.
pub const EVENT_KEYWORDS: &[&str] = &["time", "scheduledStart", "scheduledDecision"];

/// Keywords that name the deadline for publishing a resolution.
///
/// Where a template carries one, it is the protocol's own number and beats any window a
/// caller supplies.
pub const RESOLUTION_DEADLINE_KEYWORDS: &[&str] = &["resolutionDeadline", "decisionDeadline"];

/// Keywords naming the perp a price market is written against.
pub const PERP_KEYWORDS: &[&str] = &["perp", "underlying"];

/// Keywords naming a single price level.
pub const THRESHOLD_KEYWORDS: &[&str] = &["threshold", "target", "targetPrice"];

/// The canonical name for a keyword, or the keyword itself when it is not an alias.
#[must_use]
pub fn canonical_name(keyword: &str) -> &str {
    KEYWORD_ALIASES
        .iter()
        .find_map(|(alias, canonical)| (*alias == keyword).then_some(*canonical))
        .unwrap_or(keyword)
}

/// Renames aliased keywords to the name the current templates use.
///
/// A canonical name already present wins, so an alias never clobbers the real thing when a
/// description carries both.
#[must_use]
pub fn canonical_keywords(values: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    for (key, value) in values {
        let canonical = canonical_name(key);
        // An alias yields to a canonical name that is already there. No two aliases share a
        // canonical, so the only thing that can already be there is the real keyword.
        if canonical != key.as_str() && out.contains_key(canonical) {
            continue;
        }
        out.insert(canonical.to_owned(), value.clone());
    }
    out
}

/// The first parseable stamp under any of `keys`, in order.
fn first_stamp(values: &BTreeMap<String, String>, keys: &[&str]) -> Option<DateTime<Utc>> {
    keys.iter()
        .find_map(|key| values.get(*key).and_then(|value| parse_stamp(value)))
}

/// When the underlying event happens, from a deployed market's keywords.
///
/// Falls back to the earliest parseable stamp under any keyword that is not a resolution
/// deadline, so a template this SDK has not seen still yields something rather than nothing.
#[must_use]
pub fn event_at_from(values: &BTreeMap<String, String>) -> Option<DateTime<Utc>> {
    let canonical = canonical_keywords(values);
    if let Some(named) = first_stamp(&canonical, EVENT_KEYWORDS) {
        return Some(named);
    }
    canonical
        .iter()
        .filter(|(key, _)| !RESOLUTION_DEADLINE_KEYWORDS.contains(&key.as_str()))
        .filter_map(|(_, value)| parse_stamp(value))
        .min()
}

/// The deadline the template itself publishes for resolving, or `None` when it publishes
/// none.
#[must_use]
pub fn resolution_deadline_from(values: &BTreeMap<String, String>) -> Option<DateTime<Utc>> {
    first_stamp(&canonical_keywords(values), RESOLUTION_DEADLINE_KEYWORDS)
}

/// The first non-empty value under any of `keys`.
fn first_value<'a>(values: &'a BTreeMap<String, String>, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|key| {
        values
            .get(*key)
            .map(String::as_str)
            .filter(|value| !value.is_empty())
    })
}

/// The perp a price market is written against.
#[must_use]
pub fn perp_from(values: &BTreeMap<String, String>) -> Option<&str> {
    first_value(values, PERP_KEYWORDS)
}

/// The single price level a market settles against, as published.
///
/// Returned as a string: it is compared with decimal math, never parsed to a float.
#[must_use]
pub fn threshold_from(values: &BTreeMap<String, String>) -> Option<&str> {
    first_value(values, THRESHOLD_KEYWORDS)
}

/// The band of a scalar market, such as `scalePrice` or `sportsScalarMarket`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScalarBand {
    /// Lower bound, as published.
    pub low: String,
    /// Upper bound, as published.
    pub high: String,
}

/// The band of a scalar market, or `None` when it is not one.
#[must_use]
pub fn scalar_band_from(values: &BTreeMap<String, String>) -> Option<ScalarBand> {
    Some(ScalarBand {
        low: values.get("low")?.clone(),
        high: values.get("high")?.clone(),
    })
}

/// A deployed outcome, decoded into what it is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeployedOutcome {
    /// Protocol-assigned index.
    pub outcome_id: u64,
    /// Registry template it came from, or `None` for a market with no template.
    pub template_id: Option<String>,
    /// Keyword values with aliases resolved to current template names.
    pub keywords: BTreeMap<String, String>,
    /// When the underlying event happens.
    pub event_at: Option<DateTime<Utc>>,
    /// The template's own resolution deadline, where it publishes one.
    pub resolution_deadline: Option<DateTime<Utc>>,
    /// The perp a price market is written against.
    pub perp: Option<String>,
    /// The single price level it settles against.
    pub threshold: Option<String>,
    /// The band, for a scalar market.
    pub scalar_band: Option<ScalarBand>,
    /// Venue of the deployer that registered it.
    pub venue: Option<String>,
    /// The two side names, defaulted to `Yes` / `No` when the outcome publishes none.
    pub side_names: [String; 2],
    /// The question this outcome belongs to, or `None` when it is standalone.
    pub question_id: Option<u64>,
    /// Whether it is the protocol-created fallback rather than a named outcome.
    pub is_fallback: bool,
}

/// Index of outcome id to the question it belongs to, the fallback included.
#[must_use]
pub fn question_by_outcome(questions: &[Question]) -> HashMap<u64, &Question> {
    let mut by_outcome = HashMap::new();
    for question in questions {
        for id in question.all_outcomes() {
            by_outcome.insert(id, question);
        }
    }
    by_outcome
}

/// Decodes a live outcome from `outcomeMeta` into what it is about.
///
/// This is the counterpart to registering one: the exchange assigns the id and echoes the
/// instance back as a description, and this reads it home again.
///
/// Pass the parent `question` for an outcome that belongs to one. A question's outcomes carry
/// only their own keywords: registering `sportsContestResult` puts `scheduledStart` and
/// `resolutionDeadline` on the question, while each named outcome gets just
/// `participant:Alpha`, or nothing at all for a draw. Without the parent, such an outcome has
/// no derivable time.
///
/// Inheritance runs one way only. An outcome that states its own time is the authority on it,
/// and the question is consulted solely where the outcome is silent.
///
/// Pass `declared` — the template's keyword names — to drop the body of a glued `metadata=`
/// routing tag; it is handed to [`parse_instance_description`].
#[must_use]
pub fn read_deployed_outcome(
    outcome: &Outcome,
    question: Option<&Question>,
    declared: Option<&BTreeSet<String>>,
) -> DeployedOutcome {
    let keywords = canonical_keywords(&parse_instance_description(
        &outcome.description,
        declared,
    ));
    let parent = question.map(|question| {
        canonical_keywords(&parse_instance_description(&question.description, declared))
    });

    let inherit_stamp = |own: Option<DateTime<Utc>>,
                         from: fn(&BTreeMap<String, String>) -> Option<DateTime<Utc>>| {
        own.or_else(|| parent.as_ref().and_then(from))
    };
    let inherit_value = |own: Option<&str>, from: fn(&BTreeMap<String, String>) -> Option<&str>| {
        own.map(str::to_owned)
            .or_else(|| parent.as_ref().and_then(|p| from(p).map(str::to_owned)))
    };

    let mut sides = outcome.side_specs.iter().map(|side| side.name.clone());
    let side_names = [
        sides.next().unwrap_or_else(|| "Yes".to_owned()),
        sides.next().unwrap_or_else(|| "No".to_owned()),
    ];

    DeployedOutcome {
        outcome_id: outcome.outcome,
        template_id: template_id_of_outcome(&outcome.name).map(str::to_owned),
        event_at: inherit_stamp(event_at_from(&keywords), event_at_from),
        resolution_deadline: inherit_stamp(
            resolution_deadline_from(&keywords),
            resolution_deadline_from,
        ),
        perp: inherit_value(perp_from(&keywords), perp_from),
        threshold: inherit_value(threshold_from(&keywords), threshold_from),
        scalar_band: scalar_band_from(&keywords)
            .or_else(|| parent.as_ref().and_then(scalar_band_from)),
        venue: outcome.venue.clone(),
        side_names,
        question_id: question.map(|question| question.question),
        is_fallback: question.is_some_and(|question| {
            question.fallback_outcome == Some(outcome.outcome)
        }),
        keywords,
    }
}

/// Decodes every outcome of an `outcomeMeta` payload, wiring each one to its parent question
/// so a question's outcomes inherit its times.
///
/// `declared` is the optional keyword-name set accepted by [`read_deployed_outcome`]; the
/// same set is used for every outcome.
#[must_use]
pub fn read_deployed_outcomes(
    outcomes: &[Outcome],
    questions: &[Question],
    declared: Option<&BTreeSet<String>>,
) -> Vec<DeployedOutcome> {
    let parents = question_by_outcome(questions);
    outcomes
        .iter()
        .map(|outcome| {
            read_deployed_outcome(outcome, parents.get(&outcome.outcome).copied(), declared)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SideSpec;

    fn values(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    fn outcome(description: &str) -> Outcome {
        Outcome {
            outcome: 13065,
            name: "template:binaryPrice4".to_owned(),
            description: description.to_owned(),
            side_specs: vec![
                SideSpec {
                    name: "Yes".to_owned(),
                    token: None,
                },
                SideSpec {
                    name: "No".to_owned(),
                    token: None,
                },
            ],
            quote_token: None,
            venue: Some("zzz".to_owned()),
            deployer_fee_scale: None,
        }
    }

    #[test]
    fn older_generation_names_resolve_to_current_ones() {
        let canonical = canonical_keywords(&values(&[
            ("underlying", "BTC"),
            ("targetPrice", "50000"),
            ("expiry", "20260901-1200"),
        ]));
        assert_eq!(canonical.get("perp").map(String::as_str), Some("BTC"));
        assert_eq!(canonical.get("threshold").map(String::as_str), Some("50000"));
        assert_eq!(
            canonical.get("time").map(String::as_str),
            Some("20260901-1200")
        );
        assert!(!canonical.contains_key("underlying"));
    }

    #[test]
    fn a_canonical_name_wins_over_its_alias() {
        // Both present: the real keyword is the authority, whichever order they arrive in.
        let canonical = canonical_keywords(&values(&[("perp", "BTC"), ("underlying", "ETH")]));
        assert_eq!(canonical.get("perp").map(String::as_str), Some("BTC"));
    }

    #[test]
    fn the_event_time_is_not_the_resolution_deadline() {
        // Conflating these makes every sports market look overdue at kickoff.
        let keywords = values(&[
            ("scheduledStart", "20260901-1200"),
            ("resolutionDeadline", "20260902-1200"),
        ]);
        assert_eq!(
            event_at_from(&keywords),
            parse_stamp("20260901-1200"),
            "event time comes from scheduledStart"
        );
        assert_eq!(
            resolution_deadline_from(&keywords),
            parse_stamp("20260902-1200")
        );
    }

    #[test]
    fn an_unknown_template_still_yields_an_event_time() {
        // No EVENT_KEYWORDS at all: fall back to the earliest stamp that is not a deadline.
        let keywords = values(&[
            ("somethingNew", "20260903-0900"),
            ("alsoNew", "20260901-0900"),
            ("resolutionDeadline", "20260101-0000"),
        ]);
        assert_eq!(event_at_from(&keywords), parse_stamp("20260901-0900"));
    }

    #[test]
    fn a_question_outcome_inherits_times_but_never_the_reverse() {
        let question = Question {
            question: 182,
            name: "template:sportsContestResult".to_owned(),
            description: "resolutionDeadline:20260902-1200|scheduledStart:20260901-1200"
                .to_owned(),
            fallback_outcome: Some(7099),
            named_outcomes: vec![7003],
            settled_named_outcomes: vec![],
        };

        // A draw outcome carries no keywords of its own at all.
        let mut draw = outcome("");
        draw.outcome = 7003;
        let decoded = read_deployed_outcome(&draw, Some(&question), None);
        assert_eq!(decoded.event_at, parse_stamp("20260901-1200"));
        assert_eq!(decoded.resolution_deadline, parse_stamp("20260902-1200"));
        assert_eq!(decoded.question_id, Some(182));
        assert!(!decoded.is_fallback);

        // An outcome stating its own time overrides the question's.
        let mut dated = outcome("scheduledStart:20260815-0800");
        dated.outcome = 7003;
        let decoded = read_deployed_outcome(&dated, Some(&question), None);
        assert_eq!(decoded.event_at, parse_stamp("20260815-0800"));
        assert_eq!(
            decoded.resolution_deadline,
            parse_stamp("20260902-1200"),
            "still inherited, since the outcome states none"
        );
    }

    #[test]
    fn the_fallback_outcome_is_flagged() {
        let question = Question {
            question: 182,
            name: "template:x".to_owned(),
            description: String::new(),
            fallback_outcome: Some(7099),
            named_outcomes: vec![7003],
            settled_named_outcomes: vec![],
        };
        let mut fallback = outcome("");
        fallback.outcome = 7099;
        assert!(read_deployed_outcome(&fallback, Some(&question), None).is_fallback);
    }

    #[test]
    fn a_standalone_outcome_decodes_without_a_question() {
        let decoded = read_deployed_outcome(
            &outcome("perp:BTC|threshold:50000|time:20260901-1200"),
            None,
            None,
        );
        assert_eq!(decoded.template_id.as_deref(), Some("binaryPrice4"));
        assert_eq!(decoded.perp.as_deref(), Some("BTC"));
        assert_eq!(decoded.threshold.as_deref(), Some("50000"));
        assert_eq!(decoded.event_at, parse_stamp("20260901-1200"));
        assert_eq!(decoded.question_id, None);
        assert!(!decoded.is_fallback);
        assert_eq!(decoded.venue.as_deref(), Some("zzz"));
        assert_eq!(decoded.side_names, ["Yes".to_owned(), "No".to_owned()]);
    }

    #[test]
    fn a_market_with_no_template_has_no_template_id() {
        let mut protocol = outcome("class:priceBinary|underlying:BTC|targetPrice:50000");
        protocol.name = "BTC above 50000".to_owned();
        let decoded = read_deployed_outcome(&protocol, None, None);
        assert_eq!(decoded.template_id, None);
        // The older names still resolve.
        assert_eq!(decoded.perp.as_deref(), Some("BTC"));
        assert_eq!(decoded.threshold.as_deref(), Some("50000"));
    }

    #[test]
    fn missing_sides_default_rather_than_panic() {
        let mut bare = outcome("");
        bare.side_specs = vec![];
        assert_eq!(
            read_deployed_outcome(&bare, None, None).side_names,
            ["Yes".to_owned(), "No".to_owned()]
        );

        bare.side_specs = vec![SideSpec {
            name: "Over".to_owned(),
            token: None,
        }];
        assert_eq!(
            read_deployed_outcome(&bare, None, None).side_names,
            ["Over".to_owned(), "No".to_owned()]
        );
    }

    #[test]
    fn a_scalar_band_is_recovered() {
        let decoded = read_deployed_outcome(&outcome("high:120|low:100"), None, None);
        assert_eq!(
            decoded.scalar_band,
            Some(ScalarBand {
                low: "100".to_owned(),
                high: "120".to_owned()
            })
        );
    }

    #[test]
    fn every_outcome_is_wired_to_its_parent() {
        let question = Question {
            question: 182,
            name: "template:sportsContestResult".to_owned(),
            description: "scheduledStart:20260901-1200".to_owned(),
            fallback_outcome: Some(7099),
            named_outcomes: vec![7003, 7004],
            settled_named_outcomes: vec![],
        };
        let outcomes: Vec<Outcome> = [7003, 7004, 7099, 13065]
            .into_iter()
            .map(|id| {
                let mut o = outcome("");
                o.outcome = id;
                o
            })
            .collect();

        let decoded = read_deployed_outcomes(&outcomes, std::slice::from_ref(&question), None);
        assert_eq!(decoded[0].question_id, Some(182));
        assert_eq!(decoded[1].question_id, Some(182));
        assert!(decoded[2].is_fallback);
        assert_eq!(decoded[3].question_id, None, "standalone, no parent");
        assert_eq!(decoded[0].event_at, parse_stamp("20260901-1200"));
        assert_eq!(decoded[3].event_at, None);
    }
}
