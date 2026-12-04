//! Read HIP-4 markets and accounts, trade outcome shares, and administer venues.
//! Blocking HTTP is enabled by default. This public read needs no wallet.
//!
//! ```no_run
//! # #[cfg(feature = "http")]
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! use outcome_hip4::read::InfoClient;
//!
//! let info = InfoClient::new(outcome_hip4::network::MAINNET_INFO_URL)?;
//! for market in info.outcome_meta()?.outcomes {
//!     println!("{} {}", market.outcome, market.name);
//! }
//! # Ok(())
//! # }
//! # #[cfg(not(feature = "http"))] fn main() {}
//! ```
//!
//! Use `ExchangeClient` for retail orders and share conversions. Enable `ws` for
//! live market data or `deployer` for registration and settlement. `async` adds
//! async reads and, with `deployer`, async deployer submissions. `rewards` adds
//! the public payout service. With default features disabled, [`actions`] and market
//! decoding remain available offline; add `templates` for `events` discovery, template
//! parsing and keyword or stamp decoding, which read dates through chrono.

#[cfg(feature = "templates")]
mod error;
#[cfg(feature = "templates")]
pub mod events;
#[cfg(feature = "templates")]
mod keyword;
mod markets;
mod meta;
#[cfg(feature = "templates")]
mod stamp;
#[cfg(feature = "templates")]
mod template;

/// Optional public read-only HTTP clients and wire responses.
#[cfg(feature = "http")]
pub mod read;

#[cfg(feature = "templates")]
pub use error::Error;
#[cfg(feature = "templates")]
pub use keyword::{
    DeployedOutcome, EVENT_KEYWORDS, KEYWORD_ALIASES, PERP_KEYWORDS, RESOLUTION_DEADLINE_KEYWORDS,
    ScalarBand, THRESHOLD_KEYWORDS, canonical_keywords, canonical_name, event_at_from, perp_from,
    question_by_outcome, read_deployed_outcome, read_deployed_outcomes, resolution_deadline_from,
    scalar_band_from, threshold_from,
};
pub use markets::{Classified, QuestionGroup, RoleCounts, classify};
pub use meta::{DeployerEntry, Outcome, OutcomeMeta, Question, SideSpec};
#[cfg(feature = "templates")]
pub use stamp::{format_day_stamp, format_stamp, parse_stamp, stamp_has_time};
#[cfg(feature = "templates")]
pub use template::{
    KNOWN_HINTS, KeywordHint, MAX_KEYWORD_HORIZON_DAYS, MAX_KEYWORD_LENGTH,
    MAX_SHORT_STRING_LENGTH, Role, RoleKind, SeriesFacts, SeriesId, SeriesSplit, Template,
    TemplateProblem, ValidateOptions, assert_instance, find, instance_description,
    named_outcome_templates, parse_instance_description, parse_series_id, placeholders_in, render,
    require, series_facts, split_by_series, superseded_by, template_id_of_outcome,
    validate_instance, validate_keyword_value,
};

#[cfg(feature = "local-signer")]
pub use outcome_hip::signer;
pub use outcome_hip::{network, signing};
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
