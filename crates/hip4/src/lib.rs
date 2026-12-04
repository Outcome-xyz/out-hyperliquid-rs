//! Core types for Hyperliquid HIP-4: the template registry, keyword validation and
//! rendering, the `outcomeMeta` read types, and decoding a deployed market back into what it
//! is about.
//!
//! Blocking HTTP reads and retail trading are enabled by default. Disable default
//! features for offline parsing and action building. Enable `deployer` for venue administration.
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
//! use outcome_hip4::{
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

#[cfg(feature = "local-signer")]
pub use outcome_hyperliquid::signer;
pub use outcome_hyperliquid::{network, signing};
pub mod actions;
#[cfg(feature = "deployer")]
pub mod deployer;
#[cfg(feature = "http")]
mod exchange;
#[cfg(all(feature = "http", feature = "deployer"))]
pub use exchange::{DeployAcceptance, deploy_acceptance, may_send};
#[cfg(feature = "http")]
pub use exchange::{ExchangeClient, ExchangeError, SignerError};
#[cfg(all(feature = "async", feature = "deployer"))]
mod nonblocking;
#[cfg(all(feature = "async", feature = "deployer"))]
pub use nonblocking::AsyncExchangeClient;
#[cfg(all(feature = "http", feature = "ws"))]
pub mod chart;
pub mod market_data;
#[cfg(feature = "rewards")]
pub mod rewards;
#[cfg(feature = "http")]
pub mod trading;
#[cfg(feature = "ws")]
pub mod ws;
