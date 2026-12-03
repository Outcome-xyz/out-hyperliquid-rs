//! Replay discovery output captured from the pinned TypeScript SDK.
use outcome_hip4_core::{
    OutcomeMeta, Template,
    events::{Category, EventCatalog, EventQuery},
};
use serde::Deserialize;

#[derive(Deserialize)]
struct Fixture {
    meta: OutcomeMeta,
    templates: Vec<Template>,
    events: Vec<serde_json::Value>,
    pages: Vec<Page>,
    categories: Vec<String>,
}

#[derive(Deserialize)]
struct Page {
    params: Params,
    ids: Vec<String>,
}

#[derive(Deserialize)]
struct Params {
    query: Option<String>,
    category: Option<String>,
    active: Option<bool>,
    offset: Option<usize>,
    limit: Option<usize>,
}

#[test]
fn discovery_matches_typescript() {
    let source = match std::env::var_os("HIP4_EVENT_FIXTURE") {
        Some(path) => std::fs::read_to_string(path).unwrap(),
        None => include_str!("../../docs/parity/events.json").to_owned(),
    };
    let f: Fixture = serde_json::from_str(&source).unwrap();
    let catalog = EventCatalog::from_snapshot(&f.meta, &f.templates);
    assert_eq!(Category::ALL.map(Category::id).as_slice(), f.categories);
    let events: Vec<_> = catalog
        .list(EventQuery {
            limit: usize::MAX,
            ..Default::default()
        })
        .collect();
    assert_eq!(events.len(), f.events.len());
    for (event, expected) in events.iter().zip(f.events) {
        assert_eq!(
            serde_json::to_value(event).unwrap(),
            expected,
            "event {}",
            event.id
        );
        assert!(std::ptr::eq(*event, catalog.get(&event.id).unwrap()));
    }
    assert!(catalog.get("missing").is_none());
    for page in f.pages {
        let p = page.params;
        let query = EventQuery {
            query: p.query.as_deref().unwrap_or(""),
            category: p
                .category
                .map(|s| Category::ALL.into_iter().find(|c| c.id() == s).unwrap()),
            active_only: p.active.unwrap_or(false),
            offset: p.offset.unwrap_or(0),
            limit: p.limit.unwrap_or(EventQuery::default().limit),
        };
        assert_eq!(
            catalog
                .list(query)
                .map(|e| e.id.as_str())
                .collect::<Vec<_>>(),
            page.ids
        );
    }
}
