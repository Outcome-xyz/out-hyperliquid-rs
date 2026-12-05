//! Browse and search a snapshot of HIP-4 events without a transport or wallet.
use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Serialize;

use crate::{
    KeywordHint, Outcome, OutcomeMeta, Template, find, parse_instance_description, parse_stamp,
    placeholders_in, render, template_id_of_outcome,
};

/// Event discovery categories.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    /// Questions and non-recurring standalone outcomes.
    Custom,
    /// Standalone outcomes named Recurring.
    Recurring,
}

impl Category {
    /// All categories in SDK display order.
    pub const ALL: [Self; 2] = [Self::Custom, Self::Recurring];

    /// Stable category ID used in filters.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Custom => "custom",
            Self::Recurring => "recurring",
        }
    }
}

/// A tradeable side within an event.
#[derive(Debug, Serialize)]
pub struct EventSide {
    /// Last midpoint supplied via [`EventCatalog::update_midpoints`], if quoted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub midpoint: Option<String>,
    /// Display name with template placeholders filled when available.
    pub name: String,
    /// Coin to pass to the book or trades endpoint.
    pub coin: String,
}

/// A market belonging to this event.
#[derive(Debug, Serialize)]
pub struct EventMarket {
    /// Numeric outcome ID for trading.
    pub outcome: u64,
    /// Display name, including the fallback label for template questions.
    pub name: String,
    /// Tradeable sides in exchange order.
    pub sides: Vec<EventSide>,
}

/// Discovery fields of a prediction event.
#[derive(Debug, Serialize)]
pub struct Event {
    /// Question IDs start with q; standalone outcome IDs start with o.
    pub id: String,
    /// Searchable title as returned by the event adapter.
    pub title: String,
    /// Human-readable title with template values filled.
    pub display_title: String,
    /// Searchable event description.
    pub description: String,
    /// Event category.
    pub category: Category,
    /// True for standalone outcomes and questions with unsettled named outcomes.
    pub active: bool,
    /// Available named markets in metadata order, followed by any fallback.
    pub markets: Vec<EventMarket>,
}

/// List filters. An unfiltered page contains up to 50 events.
#[derive(Clone, Copy, Debug)]
pub struct EventQuery<'a> {
    /// Case-insensitive substring in the title or description.
    pub query: &'a str,
    /// Restrict results to one category.
    pub category: Option<Category>,
    /// Include only active events.
    pub active_only: bool,
    /// Skip this many matching events.
    pub offset: usize,
    /// Maximum events to return.
    pub limit: usize,
}

impl Default for EventQuery<'_> {
    fn default() -> Self {
        Self {
            query: "",
            category: None,
            active_only: false,
            offset: 0,
            limit: 50,
        }
    }
}

/// One snapshot, reusable across searches, pages and ID lookups.
#[derive(Debug)]
pub struct EventCatalog(Vec<Event>);

impl EventCatalog {
    #[cfg(feature = "http")]
    pub(crate) fn into_events(self) -> Vec<Event> {
        self.0
    }

    /// Group questions first, then unclaimed standalone outcomes, preserving metadata order.
    #[must_use]
    pub fn from_snapshot(meta: &OutcomeMeta, templates: &[Template]) -> Self {
        let outcomes: HashMap<_, _> = meta.outcomes.iter().map(|o| (o.outcome, o)).collect();
        let mut claimed = HashSet::new();
        let mut events = Vec::new();
        for q in &meta.questions {
            let markets = q
                .named_outcomes
                .iter()
                .chain(&q.fallback_outcome)
                .inspect(|id| {
                    claimed.insert(**id);
                })
                .filter_map(|id| outcomes.get(id))
                .map(|o| market(o, templates, Some(o.outcome) == q.fallback_outcome))
                .collect();
            events.push(Event {
                id: format!("q{}", q.question),
                title: q.name.clone(),
                display_title: DisplayFields::new(&q.name, &q.description, templates)
                    .title(&q.name),
                description: q.description.clone(),
                category: Category::Custom,
                active: q
                    .named_outcomes
                    .iter()
                    .any(|id| !q.settled_named_outcomes.contains(id)),
                markets,
            });
        }
        for o in meta
            .outcomes
            .iter()
            .filter(|o| !claimed.contains(&o.outcome))
        {
            let m = market(o, templates, false);
            let (category, title, description) = if o.name == "Recurring" {
                let (title, desc) = recurring(o);
                (Category::Recurring, title, desc)
            } else {
                (Category::Custom, o.name.clone(), o.description.clone())
            };
            let display_title = if category == Category::Recurring {
                title.clone()
            } else {
                m.name.clone()
            };
            events.push(Event {
                id: format!("o{}", o.outcome),
                title,
                display_title,
                description,
                category,
                active: true,
                markets: vec![m],
            });
        }
        Self(events)
    }

    /// Apply a complete mids snapshot. A side absent from the new snapshot loses its old quote.
    pub fn update_midpoints(&mut self, mids: &HashMap<String, String>) {
        for event in &mut self.0 {
            for market in &mut event.markets {
                for side in &mut market.sides {
                    side.midpoint = mids.get(&side.coin).cloned();
                }
            }
        }
    }

    /// Find a question or standalone event by its complete event ID.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Event> {
        self.0.iter().find(|e| e.id == id)
    }

    /// Apply filters before offset and limit.
    pub fn list(&self, query: EventQuery<'_>) -> impl Iterator<Item = &Event> {
        let needle = query.query.to_lowercase();
        self.0
            .iter()
            .filter(move |e| {
                query.category.is_none_or(|c| e.category == c)
                    && (!query.active_only || e.active)
                    && (needle.is_empty()
                        || e.title.to_lowercase().contains(&needle)
                        || e.description.to_lowercase().contains(&needle))
            })
            .skip(query.offset)
            .take(query.limit)
    }
}

struct DisplayFields<'a> {
    template: Option<&'a Template>,
    values: BTreeMap<String, String>,
}

impl<'a> DisplayFields<'a> {
    fn new(name: &str, description: &str, templates: &'a [Template]) -> Self {
        let template = template_id_of_outcome(name).and_then(|id| find(templates, id));
        let mut values = BTreeMap::new();
        if let Some(t) = template {
            values = parse_instance_description(description, Some(&t.declared()));
            for (key, value) in &mut values {
                let raw = value.trim();
                *value = match (t.hint_of(key), parse_stamp(raw)) {
                    (Some(hint @ (KeywordHint::Date | KeywordHint::DateTime)), Some(date)) => {
                        let month = date.month().to_string();
                        let prefix = format!("{} {}, ", &month[..3], date.day());
                        if *hint == KeywordHint::Date {
                            format!("{prefix}{:04}", date.year())
                        } else {
                            format!("{prefix}{:02}:{:02} UTC", date.hour(), date.minute())
                        }
                    }
                    _ => raw.to_owned(),
                };
            }
        }
        Self { template, values }
    }

    fn fill(&self, text: &str) -> Option<String> {
        placeholders_in(text)
            .iter()
            .all(|k| self.values.contains_key(k))
            .then(|| render(text, &self.values))
    }

    fn title(&self, raw: &str) -> String {
        self.template
            .and_then(|t| self.fill(&t.name))
            .unwrap_or_else(|| raw.to_owned())
    }

    fn side(&self, raw: &str) -> String {
        let Some(text) = raw.strip_prefix("template:") else {
            return raw.to_owned();
        };
        self.fill(text)
            .unwrap_or_else(|| if self.template.is_some() { text } else { raw }.to_owned())
    }
}

fn market(o: &Outcome, templates: &[Template], fallback: bool) -> EventMarket {
    let display = DisplayFields::new(&o.name, &o.description, templates);
    let name = if fallback && o.name.starts_with("template:") {
        "Other".to_owned()
    } else if o.name == "Recurring" {
        recurring(o).1
    } else {
        display.title(&o.name)
    };
    EventMarket {
        outcome: o.outcome,
        name,
        sides: o
            .side_specs
            .iter()
            .enumerate()
            .map(|(i, s)| EventSide {
                midpoint: None,
                name: display.side(&s.name),
                coin: format!("#{}{i}", o.outcome),
            })
            .collect(),
    }
}

fn recurring(o: &Outcome) -> (String, String) {
    let fields: HashMap<_, _> = o
        .description
        .split('|')
        .filter_map(|s| s.split_once(':'))
        .filter(|(k, _)| !k.is_empty())
        .collect();
    if !o.description.contains('|') || fields.is_empty() {
        return (format!("Outcome #{}", o.outcome), o.description.clone());
    }
    let get = |key| fields.get(key).copied();
    let underlying = get("underlying").unwrap_or("???");
    let period = get("period").unwrap_or("");
    let title = match get("class") {
        Some("priceBinary") => format!(
            "{underlying} > ${} ({period})",
            get("targetPrice").unwrap_or("???")
        ),
        class => format!("{underlying} {} ({period})", class.unwrap_or("outcome")),
    };
    (
        title,
        format!(
            "Will {} be above ${} by {}?",
            get("underlying").unwrap_or("asset"),
            get("targetPrice").unwrap_or("?"),
            get("expiry").unwrap_or("unknown")
        ),
    )
}
