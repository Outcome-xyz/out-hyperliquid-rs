//! The `outcomeTemplates` registry.
//!
//! A template is a market shape with `{keyword}` placeholders in its name, description and
//! side names. Deploying one means supplying a value for every keyword it declares.
//! Everything here is pure: pass the registry in as fetched.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

use crate::{Error, parse_stamp, stamp_has_time};

/// The value grammar the registry declares for a keyword.
///
/// An unrecognised hint is kept rather than rejected: the registry is live and can publish a
/// hint this version has never seen. Only the generic checks apply to one.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Deserialize)]
#[serde(from = "String")]
pub enum KeywordHint {
    /// `YYYYMMDD`, UTC.
    Date,
    /// `YYYYMMDD-HHMM`, UTC.
    DateTime,
    /// A perp name, checkable against `meta.universe`.
    HlPerp,
    /// Free text, at most 10 characters.
    ShortString,
    /// Free text. Spelled `string` on the wire.
    Text,
    /// An unsigned decimal with no exponent and no trailing zeros.
    UDecimal,
    /// An unsigned integer with no sign and no leading zeros.
    UInt,
    /// A hint this version does not know about.
    Unknown(String),
}

impl KeywordHint {
    /// The hint as the registry spells it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Date => "date",
            Self::DateTime => "dateTime",
            Self::HlPerp => "hlPerp",
            Self::ShortString => "shortString",
            Self::Text => "string",
            Self::UDecimal => "uDecimal",
            Self::UInt => "uInt",
            Self::Unknown(raw) => raw,
        }
    }

    /// Whether this version recognises the hint.
    #[must_use]
    pub fn is_known(&self) -> bool {
        !matches!(self, Self::Unknown(_))
    }
}

impl From<String> for KeywordHint {
    fn from(raw: String) -> Self {
        match raw.as_str() {
            "date" => Self::Date,
            "dateTime" => Self::DateTime,
            "hlPerp" => Self::HlPerp,
            "shortString" => Self::ShortString,
            "string" => Self::Text,
            "uDecimal" => Self::UDecimal,
            "uInt" => Self::UInt,
            _ => Self::Unknown(raw),
        }
    }
}

impl From<&str> for KeywordHint {
    fn from(raw: &str) -> Self {
        Self::from(raw.to_owned())
    }
}

impl Serialize for KeywordHint {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl core::fmt::Display for KeywordHint {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Every hint the registry publishes today.
pub const KNOWN_HINTS: &[KeywordHint] = &[
    KeywordHint::Date,
    KeywordHint::DateTime,
    KeywordHint::HlPerp,
    KeywordHint::ShortString,
    KeywordHint::Text,
    KeywordHint::UDecimal,
    KeywordHint::UInt,
];

/// Which of the three roles a template plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RoleKind {
    /// A two-sided market deployed on its own.
    StandaloneOutcome,
    /// A container for named outcomes.
    Question,
    /// One named outcome of a question.
    QuestionOutcome,
}

/// A template's role, normalised from the two shapes the registry uses.
///
/// The wire form is either the bare string `"question"` or a single-key object such as
/// `{"questionOutcome": {"parent": "sportsContestResult"}}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Role {
    /// A two-sided market, with the side names it deploys with.
    StandaloneOutcome {
        /// Side names as published. They may carry placeholders of their own: for example
        /// `sportsContestWinner3` settles to `{shortNameA}` and `{shortNameB}`.
        side_names: Option<[String; 2]>,
    },
    /// A container for named outcomes.
    Question,
    /// One named outcome, deployed under a question template.
    QuestionOutcome {
        /// The question template this one deploys under.
        parent: Option<String>,
    },
}

impl Role {
    /// Which of the three roles this is.
    #[must_use]
    pub fn kind(&self) -> RoleKind {
        match self {
            Self::StandaloneOutcome { .. } => RoleKind::StandaloneOutcome,
            Self::Question => RoleKind::Question,
            Self::QuestionOutcome { .. } => RoleKind::QuestionOutcome,
        }
    }

    /// The question template a named outcome deploys under.
    #[must_use]
    pub fn parent_id(&self) -> Option<&str> {
        match self {
            Self::QuestionOutcome { parent } => parent.as_deref(),
            _ => None,
        }
    }

    /// The two side names, defaulting to `Yes` / `No` when the template publishes none.
    #[must_use]
    pub fn side_names(&self) -> [String; 2] {
        match self {
            Self::StandaloneOutcome {
                side_names: Some(names),
            } => names.clone(),
            _ => ["Yes".to_owned(), "No".to_owned()],
        }
    }
}

/// The object form of a role, used only while deserialising.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RoleObject {
    standalone_outcome: Option<StandaloneRole>,
    /// Carries fields this SDK does not read; presence is what matters.
    question: Option<QuestionRole>,
    question_outcome: Option<QuestionOutcomeRole>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StandaloneRole {
    side_names: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct QuestionRole {}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct QuestionOutcomeRole {
    parent: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawRole {
    Named(String),
    Object(Box<RoleObject>),
}

impl<'de> Deserialize<'de> for Role {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match RawRole::deserialize(deserializer)? {
            // An unrecognised string falls back to a standalone outcome, which is what the
            // registry's oldest entries are.
            RawRole::Named(name) => match name.as_str() {
                "question" => Self::Question,
                "questionOutcome" => Self::QuestionOutcome { parent: None },
                _ => Self::StandaloneOutcome { side_names: None },
            },
            // Precedence matters: a malformed object carrying more than one key resolves the
            // same way the TypeScript SDK resolves it.
            RawRole::Object(object) => {
                if let Some(outcome) = object.question_outcome {
                    Self::QuestionOutcome {
                        parent: outcome.parent,
                    }
                } else if object.question.is_some() {
                    Self::Question
                } else {
                    Self::StandaloneOutcome {
                        side_names: object
                            .standalone_outcome
                            .and_then(|role| role.side_names)
                            .and_then(|names| <[String; 2]>::try_from(names).ok()),
                    }
                }
            }
        })
    }
}

/// One entry of the `outcomeTemplates` registry.
#[derive(Debug, Clone, Deserialize)]
pub struct Template {
    /// Registry id, for example `binaryPrice4`.
    pub id: String,
    /// What the template deploys.
    pub role: Role,
    /// May carry `{keyword}` placeholders.
    pub name: String,
    /// May carry `{keyword}` placeholders.
    pub description: String,
    /// `[keyword, hint]` pairs, in the order the registry publishes them.
    pub keywords: Vec<(String, KeywordHint)>,
}

impl Template {
    /// The hint declared for a keyword, if it declares one.
    #[must_use]
    pub fn hint_of(&self, keyword: &str) -> Option<&KeywordHint> {
        self.keywords
            .iter()
            .find(|(key, _)| key == keyword)
            .map(|(_, hint)| hint)
    }

    /// The keyword names this template declares.
    #[must_use]
    pub fn declared(&self) -> BTreeSet<String> {
        self.keywords.iter().map(|(key, _)| key.clone()).collect()
    }

    /// Placeholders the template uses but never declares as a keyword.
    ///
    /// A non-empty result is a template that cannot be fully instantiated, which is a fault
    /// in the registry rather than in the caller's values.
    #[must_use]
    pub fn unfillable_placeholders(&self) -> Vec<String> {
        let declared = self.declared();
        let mut seen = BTreeSet::new();
        let sides = self.role.side_names();
        for text in [&self.name, &self.description, &sides[0], &sides[1]] {
            for placeholder in placeholders_in(text) {
                if !declared.contains(&placeholder) {
                    seen.insert(placeholder);
                }
            }
        }
        seen.into_iter().collect()
    }
}

/// Finds a template by id.
#[must_use]
pub fn find<'a>(templates: &'a [Template], id: &str) -> Option<&'a Template> {
    templates.iter().find(|template| template.id == id)
}

/// Finds a template by id, or reports what the registry does hold.
///
/// # Errors
///
/// Returns [`Error::UnknownTemplate`] when no template has that id.
pub fn require<'a>(templates: &'a [Template], id: &str) -> Result<&'a Template, Error> {
    find(templates, id).ok_or_else(|| Error::UnknownTemplate {
        id: id.to_owned(),
        available: templates
            .iter()
            .map(|template| template.id.as_str())
            .collect::<Vec<_>>()
            .join(", "),
    })
}

/// The named outcome templates that belong to a question template.
#[must_use]
pub fn named_outcome_templates<'a>(
    templates: &'a [Template],
    question_template_id: &str,
) -> Vec<&'a Template> {
    templates
        .iter()
        .filter(|template| template.role.parent_id() == Some(question_template_id))
        .collect()
}

// ---------------------------------------------------------------------------
// Keyword values
// ---------------------------------------------------------------------------

/// How far ahead a dated keyword may point.
pub const MAX_KEYWORD_HORIZON_DAYS: i64 = 366;
/// Longest permitted keyword value.
pub const MAX_KEYWORD_LENGTH: usize = 100;
/// Longest permitted `shortString` value.
pub const MAX_SHORT_STRING_LENGTH: usize = 10;

/// Context for validating keyword values.
#[derive(Debug, Clone, Default)]
pub struct ValidateOptions {
    /// Perp names from `meta.universe`, to check an `hlPerp` value against. When absent the
    /// hint is not checked, since the alternative is refusing every perp.
    pub known_perps: Option<HashSet<String>>,
    /// Clock for the dated hints. Defaults to now.
    pub now: Option<OffsetDateTime>,
    /// Allow a dated keyword in the past, for example when re-reading a settled market.
    pub allow_past_dates: bool,
}

impl ValidateOptions {
    /// Options that accept past dates, for reading rather than deploying.
    #[must_use]
    pub fn for_reading() -> Self {
        Self {
            allow_past_dates: true,
            ..Self::default()
        }
    }

    fn clock(&self) -> OffsetDateTime {
        self.now.unwrap_or_else(OffsetDateTime::now_utc)
    }
}

/// One thing wrong with a proposed instantiation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateProblem {
    /// The keyword or rendered display field at fault.
    pub keyword: String,
    /// What is wrong with it, ready to show a user.
    pub problem: String,
}

/// The problem with one keyword value, or `None` when there is none.
///
/// The numeric grammars are exact rather than lenient. The exchange refuses a sign, an
/// exponent, or a leading or trailing zero; refusing it here costs a correction, while
/// refusing it there costs one of the day's deploys.
///
/// An [`KeywordHint::Unknown`] hint gets the generic checks only.
#[must_use]
pub fn validate_keyword_value(
    hint: &KeywordHint,
    value: &str,
    options: &ValidateOptions,
) -> Option<String> {
    if value.is_empty() {
        return Some("Required".to_owned());
    }
    if value.chars().count() > MAX_KEYWORD_LENGTH {
        return Some(format!("Max {MAX_KEYWORD_LENGTH} characters"));
    }
    // `{` and `}` would be read back as placeholders, and `|` is the separator between
    // `keyword:value` pairs in a deployed description.
    if value.contains(['{', '}', '|']) {
        return Some("Must not contain { } |".to_owned());
    }

    match hint {
        KeywordHint::Date | KeywordHint::DateTime => {
            let wants_time = matches!(hint, KeywordHint::DateTime);
            let expected = if wants_time {
                "YYYYMMDD-HHMM"
            } else {
                "YYYYMMDD"
            };
            let Some(parsed) = parse_stamp(value) else {
                return Some(format!("Use {expected} (UTC)"));
            };
            if stamp_has_time(value) != wants_time {
                return Some(format!("Use {expected} (UTC)"));
            }
            let now = options.clock();
            if !options.allow_past_dates && parsed <= now {
                return Some("Must be in the future".to_owned());
            }
            if parsed - now > Duration::days(MAX_KEYWORD_HORIZON_DAYS) {
                return Some("Must be within one year".to_owned());
            }
            None
        }
        KeywordHint::UInt => (!is_uint(value) || value.parse::<u64>().is_err())
            .then(|| "Expected a u64 with no sign or leading zeros".to_owned()),
        KeywordHint::UDecimal => (!is_udecimal(value))
            .then(|| "Decimal, no sign, exponent, or trailing zeros".to_owned()),
        KeywordHint::ShortString => (value.chars().count() > MAX_SHORT_STRING_LENGTH)
            .then(|| format!("Max {MAX_SHORT_STRING_LENGTH} characters")),
        KeywordHint::HlPerp => match &options.known_perps {
            Some(perps) if !perps.contains(value) => {
                Some(format!("Unknown Hyperliquid perp {value:?}"))
            }
            _ => None,
        },
        KeywordHint::Text | KeywordHint::Unknown(_) => None,
    }
}

/// `^(0|[1-9]\d*)$`
fn is_uint(value: &str) -> bool {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    value == "0" || !value.starts_with('0')
}

/// `^(0|[1-9]\d*)(\.\d*[1-9])?$` — no trailing zeros in the fraction.
fn is_udecimal(value: &str) -> bool {
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    if !is_uint(whole) {
        return false;
    }
    match fraction {
        None => true,
        Some(fraction) => {
            !fraction.is_empty()
                && fraction.bytes().all(|b| b.is_ascii_digit())
                && !fraction.ends_with('0')
        }
    }
}

/// Everything wrong with a proposed instantiation: missing keywords, keywords the template
/// does not declare, and values that fail their hint.
///
/// Every problem is reported, not just the first. A deployer has a limited number of actions
/// per day, so a round trip per mistake is expensive.
#[must_use]
pub fn validate_instance(
    template: &Template,
    values: &BTreeMap<String, String>,
    options: &ValidateOptions,
) -> Vec<TemplateProblem> {
    let declared: HashMap<&str, &KeywordHint> = template
        .keywords
        .iter()
        .map(|(key, hint)| (key.as_str(), hint))
        .collect();
    let mut problems = Vec::new();

    for (keyword, _) in &template.keywords {
        if !values.contains_key(keyword) {
            problems.push(TemplateProblem {
                keyword: keyword.clone(),
                problem: "Required".to_owned(),
            });
        }
    }
    for (keyword, value) in values {
        let Some(hint) = declared.get(keyword.as_str()) else {
            problems.push(TemplateProblem {
                keyword: keyword.clone(),
                problem: format!("Not a keyword of template {:?}", template.id),
            });
            continue;
        };
        if let Some(problem) = validate_keyword_value(hint, value, options) {
            problems.push(TemplateProblem {
                keyword: keyword.clone(),
                problem,
            });
        }
    }
    let mut check_display = |field: &str, text: &str, limit| {
        // Missing values already have an error; their placeholder length is irrelevant.
        if placeholders_in(text)
            .iter()
            .all(|key| values.contains_key(key))
            && render(text, values).chars().count() > limit
        {
            problems.push(TemplateProblem {
                keyword: field.to_owned(),
                problem: format!("Rendered {field} exceeds {limit} characters"),
            });
        }
    };
    let name_limit = if matches!(template.role, Role::QuestionOutcome { .. }) {
        25
    } else {
        70
    };
    check_display("name", &template.name, name_limit);
    if let Role::StandaloneOutcome {
        side_names: Some([first, second]),
    } = &template.role
    {
        check_display("sideNames[0]", first, 10);
        check_display("sideNames[1]", second, 10);
    }
    problems
}

/// Validates, failing with every problem listed at once.
///
/// # Errors
///
/// Returns [`Error::Instance`] carrying every problem found.
pub fn assert_instance(
    template: &Template,
    values: &BTreeMap<String, String>,
    options: &ValidateOptions,
) -> Result<(), Error> {
    let problems = validate_instance(template, values, options);
    if problems.is_empty() {
        return Ok(());
    }
    Err(Error::Instance {
        id: template.id.clone(),
        problems,
    })
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

/// Substitutes `{keyword}` placeholders, leaving unknown ones in place.
///
/// Leaving them rather than blanking them keeps a half-filled template legible, and makes an
/// unfilled placeholder visible in whatever shows the text.
#[must_use]
pub fn render(text: &str, values: &BTreeMap<String, String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        if let Some(name) = next_placeholder(after) {
            out.push_str(&rest[..open]);
            match values.get(name) {
                Some(value) => out.push_str(value),
                // Left in place, so an unfilled placeholder stays visible.
                None => out.push_str(&rest[open..=open + 1 + name.len()]),
            }
            rest = &after[name.len() + 1..];
        } else {
            // A brace that does not open a placeholder is literal text.
            out.push_str(&rest[..=open]);
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// The placeholder name starting at `after`, which is the text just past a `{`.
fn next_placeholder(after: &str) -> Option<&str> {
    after
        .find('}')
        .map(|close| &after[..close])
        .filter(|name| is_placeholder_name(name))
}

/// `\w+`, matching the placeholder grammar the registry uses.
fn is_placeholder_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// Every `{placeholder}` in a piece of template text, in order, with duplicates kept.
#[must_use]
pub fn placeholders_in(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        if let Some(name) = next_placeholder(after) {
            found.push(name.to_owned());
            rest = &after[name.len() + 1..];
        } else {
            rest = after;
        }
    }
    found
}

// ---------------------------------------------------------------------------
// Instance descriptions
// ---------------------------------------------------------------------------

/// The description a template instance carries on chain: `keyword:value` pairs sorted by
/// keyword and pipe-joined.
///
/// This is what a deployed outcome's `description` holds, so it round-trips with
/// [`parse_instance_description`].
#[must_use]
pub fn instance_description(values: &BTreeMap<String, String>) -> String {
    values
        .iter()
        .map(|(key, value)| format!("{key}:{value}"))
        .collect::<Vec<_>>()
        .join("|")
}

/// Cuts a glued `metadata=` routing tag off one segment.
fn cut_metadata_tag(part: &str) -> &str {
    match part.find("metadata=") {
        Some(at) => part[..at].trim_end(),
        None => part,
    }
}

/// Recovers the keyword values from a deployed outcome's description.
///
/// Deployers glue a routing tag onto a keyword value after a space, as in
/// `threshold:65000 metadata=category:economics|time:20260807-1600`. The tag is cut from the
/// value. Its body can itself contain `|`, so segments after a tag are either tag body
/// (`subCategory:N/A`) or real keywords (`time:…`), and they cannot be told apart by shape.
///
/// Pass the template's declared keyword names to drop the tag body. Without them every later
/// `key:value` segment is kept, which is the safe direction: a stray extra keyword is
/// visible, a silently dropped real one is not.
///
/// Known limitation of the format: a tag-body key equal to a declared keyword would still be
/// read as that keyword. No live collision exists today.
#[must_use]
pub fn parse_instance_description(
    description: &str,
    declared: Option<&BTreeSet<String>>,
) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    let mut seen_tag = false;
    for raw in description.split('|') {
        let part = cut_metadata_tag(raw);
        let Some(at) = part.find(':') else {
            seen_tag |= part != raw;
            continue;
        };
        if at == 0 {
            seen_tag |= part != raw;
            continue;
        }
        let key = &part[..at];
        let keep = !(seen_tag
            && declared.is_some_and(|declared| !declared.is_empty() && !declared.contains(key)));
        seen_tag |= part != raw;
        if keep {
            values.insert(key.to_owned(), part[at + 1..].to_owned());
        }
    }
    values
}

/// The template a deployed outcome came from, read off its name.
#[must_use]
pub fn template_id_of_outcome(name: &str) -> Option<&str> {
    name.strip_prefix("template:")
}

// ---------------------------------------------------------------------------
// Versioning
// ---------------------------------------------------------------------------

/// A template id split into its series and version.
///
/// Ids carry a version as a trailing index: `binaryPrice`, `binaryPrice2`, `binaryPrice4`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeriesId {
    /// The id with its trailing index removed.
    pub base: String,
    /// `1` when the id has no suffix, which is the first of a series.
    pub index: u32,
}

/// Splits a template id into its series base and version index.
#[must_use]
pub fn parse_series_id(id: &str) -> SeriesId {
    let digits = id.len() - id.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let base = &id[..id.len() - digits];
    // A bare number, or no suffix at all, is the first of its series.
    if digits == 0 || base.is_empty() {
        return SeriesId {
            base: id.to_owned(),
            index: 1,
        };
    }
    SeriesId {
        base: base.to_owned(),
        index: id[id.len() - digits..].parse().unwrap_or(1),
    }
}

/// Which ids a newer version has replaced.
#[derive(Debug, Clone, Default)]
pub struct SeriesFacts {
    /// Ids superseded by a higher index in the same series.
    pub deprecated: BTreeSet<String>,
    /// Series base to the id that supersedes the rest of its series.
    pub current_of: BTreeMap<String, String>,
}

/// Works out which ids a newer version has replaced.
///
/// A lone id carrying a suffix is *not* deprecated: with nothing to compare it to there is no
/// successor to name, and calling it deprecated would hide the only template of its kind.
#[must_use]
pub fn series_facts<I, S>(ids: I) -> SeriesFacts
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut by_base: BTreeMap<String, Vec<(String, u32)>> = BTreeMap::new();
    for id in ids {
        let id = id.as_ref();
        let series = parse_series_id(id);
        by_base
            .entry(series.base)
            .or_default()
            .push((id.to_owned(), series.index));
    }

    let mut facts = SeriesFacts::default();
    for (base, list) in by_base {
        if list.len() < 2 {
            continue;
        }
        let Some(top) = list.iter().max_by_key(|(_, index)| *index) else {
            continue;
        };
        facts.current_of.insert(base, top.0.clone());
        for (id, _) in &list {
            if id != &top.0 {
                facts.deprecated.insert(id.clone());
            }
        }
    }
    facts
}

/// The id that replaced this one, or `None` when nothing has.
#[must_use]
pub fn superseded_by<I, S>(id: &str, ids: I) -> Option<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let facts = series_facts(ids);
    if !facts.deprecated.contains(id) {
        return None;
    }
    facts.current_of.get(&parse_series_id(id).base).cloned()
}

/// A registry split into what to offer and what a newer version replaced.
#[derive(Debug, Clone)]
pub struct SeriesSplit<'a> {
    /// Templates to offer.
    pub current: Vec<&'a Template>,
    /// Templates a newer version replaced.
    pub deprecated: Vec<&'a Template>,
}

/// Splits a registry into what to offer and what a newer version replaced.
#[must_use]
pub fn split_by_series(templates: &[Template]) -> SeriesSplit<'_> {
    let facts = series_facts(templates.iter().map(|template| template.id.as_str()));
    let (deprecated, current) = templates
        .iter()
        .partition(|template| facts.deprecated.contains(&template.id));
    SeriesSplit {
        current,
        deprecated,
    }
}
