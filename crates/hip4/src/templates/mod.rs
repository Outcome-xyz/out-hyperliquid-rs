//! Outcome templates, keyword decoding and UTC stamps.

mod error;
mod keyword;
mod registry;
mod stamp;

pub use error::Error;
pub use keyword::{
    DeployedOutcome, EVENT_KEYWORDS, KEYWORD_ALIASES, PERP_KEYWORDS, RESOLUTION_DEADLINE_KEYWORDS,
    ScalarBand, THRESHOLD_KEYWORDS, canonical_keywords, canonical_name, event_at_from, perp_from,
    question_by_outcome, read_deployed_outcome, read_deployed_outcomes, resolution_deadline_from,
    scalar_band_from, threshold_from,
};
pub use registry::{
    KNOWN_HINTS, KeywordHint, MAX_KEYWORD_HORIZON_DAYS, MAX_KEYWORD_LENGTH,
    MAX_SHORT_STRING_LENGTH, Role, RoleKind, SeriesFacts, SeriesId, SeriesSplit, Template,
    TemplateProblem, ValidateOptions, assert_instance, find, instance_description,
    named_outcome_templates, parse_instance_description, parse_series_id, placeholders_in, render,
    require, series_facts, split_by_series, superseded_by, template_id_of_outcome,
    validate_instance, validate_keyword_value,
};
pub use stamp::{format_day_stamp, format_stamp, parse_stamp, stamp_has_time};
