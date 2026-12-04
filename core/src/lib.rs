//! Core types for Hyperliquid HIP-4: the template registry, keyword validation and
//! rendering, the `outcomeMeta` read types, and decoding a deployed market back into what it
//! is about.
//!
//! The default build is pure and offline — no network, no keys. The optional `http`
//! feature adds synchronous, read-only public clients under the `read` module.
//!
//! # The two halves
//!
//! **Deploying**: a [`Template`] is a market shape with `{keyword}`
//! placeholders. [`validate_instance`] says everything wrong with a proposed set of values
//! at once, [`render`] fills the text, and [`instance_description`] produces the description
//! the market will carry on chain.
//!
//! **Reading it back**: [`read_deployed_outcome`] is the inverse. The exchange
//! assigns an id and echoes the instance back as a pipe-joined description;
//! [`parse_instance_description`] recovers the values and [`canonical_keywords`] resolves
//! the names that older template generations spell differently.
//!
//! The two round-trip, which is what [`instance_description`] and
//! [`parse_instance_description`] are tested against.
//!
//! # Example
//!
//! ```
//! use std::collections::BTreeMap;
//! use outcome_hip4_core::{
//!     ValidateOptions, instance_description, parse_instance_description, render,
//! };
//!
//! let values: BTreeMap<String, String> = [
//!     ("perp".to_owned(), "BTC".to_owned()),
//!     ("threshold".to_owned(), "50000".to_owned()),
//! ]
//! .into();
//!
//! assert_eq!(
//!     render("Will {perp} close above {threshold}?", &values),
//!     "Will BTC close above 50000?"
//! );
//!
//! // Sorted and pipe-joined, which is what the deployed market carries.
//! let description = instance_description(&values);
//! assert_eq!(description, "perp:BTC|threshold:50000");
//! assert_eq!(parse_instance_description(&description, None), values);
//! # let _ = ValidateOptions::default();
//! ```

mod error;
pub mod events;
mod keyword;
mod markets;
mod meta;
mod stamp;
mod template;

/// Optional public read-only HTTP clients and wire responses.
#[cfg(feature = "http")]
pub mod read;

pub use error::Error;
pub use keyword::{
    DeployedOutcome, EVENT_KEYWORDS, KEYWORD_ALIASES, PERP_KEYWORDS, RESOLUTION_DEADLINE_KEYWORDS,
    ScalarBand, THRESHOLD_KEYWORDS, canonical_keywords, canonical_name, event_at_from, perp_from,
    question_by_outcome, read_deployed_outcome, read_deployed_outcomes, resolution_deadline_from,
    scalar_band_from, threshold_from,
};
pub use markets::{Classified, QuestionGroup, RoleCounts, classify};
pub use meta::{DeployerEntry, Outcome, OutcomeMeta, Question, SideSpec};
pub use stamp::{format_day_stamp, format_stamp, parse_stamp, stamp_has_time};
pub use template::{
    KNOWN_HINTS, KeywordHint, MAX_KEYWORD_HORIZON_DAYS, MAX_KEYWORD_LENGTH,
    MAX_SHORT_STRING_LENGTH, Role, RoleKind, SeriesFacts, SeriesId, SeriesSplit, Template,
    TemplateProblem, ValidateOptions, assert_instance, find, instance_description,
    named_outcome_templates, parse_instance_description, parse_series_id, placeholders_in, render,
    require, series_facts, split_by_series, superseded_by, template_id_of_outcome,
    validate_instance, validate_keyword_value,
};
