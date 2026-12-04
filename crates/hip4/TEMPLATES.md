# Offline HIP-4 templates

With default features disabled, you can decode saved `outcomeMeta` snapshots into `OutcomeMeta`, `Outcome` and `Question` and classify the markets they contain.

The default-enabled `templates` feature adds template parsing and rendering, keyword validation, date stamps and event discovery. To use these offline, set `default-features = false, features = ["templates"]`. Public timestamps use `time::OffsetDateTime`. Stamp formatting converts the instant to UTC before choosing the day and minute.

```rust
use outcome_hip4::{instance_description, parse_instance_description, render};

let values = [("perp".to_owned(), "BTC".to_owned()), ("threshold".to_owned(), "50000".to_owned())].into();
assert_eq!(render("Will {perp} close above {threshold}?", &values), "Will BTC close above 50000?");
assert_eq!(instance_description(&values), "perp:BTC|threshold:50000"); // what the market carries on chain
assert_eq!(parse_instance_description("perp:BTC|threshold:50000", None), values);
```

## Template APIs

The crate root re-exports the template, keyword, stamp and metadata APIs. The event catalog lives in the public `events` module.

| Source module | Purpose |
| --- | --- |
| `template` | The `outcomeTemplates` registry. A `Template` is a market shape with `{keyword}` placeholders. `validate_instance` reports every problem with a set of values at once. `render` fills the text. `instance_description` produces the on-chain description. |
| `keyword` | Reading a deployed outcome back. `read_deployed_outcome` recovers the template and values. `canonical_keywords` maps names that differ between template generations (`underlying` → `perp`, `targetPrice` → `threshold`). Helpers extract the asset, threshold, event time and resolution deadline. |
| `stamp` | Template date stamps (`YYYYMMDD`, `YYYYMMDD-HHMM`), always UTC. |
| `meta` | The `outcomeMeta` read types: outcomes, questions, deployers, venue permissions. |
| `events` | An event catalog built from one metadata snapshot: categories, search, pagination and lookup by ID, with optional midpoints. |

## Decoding deployed descriptions

`instance_description` writes sorted `keyword:value` pairs separated by `|`. When reading a deployed description, pass the template’s declared keyword names to `parse_instance_description`. A deployer can append a `metadata=` routing tag whose body also contains `key:value` segments. Declared names help discard tag fields. A tag field with the same name as a declared keyword remains ambiguous. Without declared names the parser retains later key/value segments.

Use `canonical_keywords` for older template generations. Keep event time and resolution deadline separate when both are present. For example, kickoff determines when a match begins, while its resolution deadline determines when the result is due.

[Template tests](tests/templates.rs) cover validation, rendering and round trips. [Event fixtures](tests/parity/events.json) cover discovery from a metadata snapshot.
