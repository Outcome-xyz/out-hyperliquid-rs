//! The registry: parsing it, validating against it, rendering from it, and the
//! description round trip.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Duration, Utc};
use outcome_hip4_core::{
    Error, KeywordHint, Role, RoleKind, Template, ValidateOptions, assert_instance, find,
    instance_description, named_outcome_templates, parse_instance_description, parse_series_id,
    parse_stamp, placeholders_in, render, require, series_facts, split_by_series, superseded_by,
    template_id_of_outcome, validate_instance, validate_keyword_value,
};
use serde_json::json;

fn values(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

fn declared(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

fn now() -> DateTime<Utc> {
    parse_stamp("20260901-0000").unwrap()
}

fn deploying() -> ValidateOptions {
    ValidateOptions {
        now: Some(now()),
        ..ValidateOptions::default()
    }
}

fn template(value: serde_json::Value) -> Template {
    serde_json::from_value(value).unwrap()
}

// ---------------------------------------------------------------------------
// Registry parsing
// ---------------------------------------------------------------------------

/// The role arrives in two shapes, a bare string and a single-key object. Both have to land
/// on the same normalised enum.
#[test]
fn both_role_wire_shapes_parse() {
    let question = template(json!({
        "id": "sportsContestResult", "role": "question",
        "name": "{participantA} v {participantB}", "description": "d",
        "keywords": [["participantA", "shortString"], ["participantB", "shortString"]]
    }));
    assert_eq!(question.role, Role::Question);
    assert_eq!(question.role.kind(), RoleKind::Question);
    assert_eq!(question.role.parent_id(), None);

    let child = template(json!({
        "id": "sportsContestParticipant",
        "role": { "questionOutcome": { "parent": "sportsContestResult" } },
        "name": "{participant}", "description": "d",
        "keywords": [["participant", "shortString"]]
    }));
    assert_eq!(child.role.kind(), RoleKind::QuestionOutcome);
    assert_eq!(child.role.parent_id(), Some("sportsContestResult"));

    let standalone = template(json!({
        "id": "binaryPrice4",
        "role": { "standaloneOutcome": { "sideNames": ["template:Yes", "template:No"] } },
        "name": "n", "description": "d", "keywords": []
    }));
    assert_eq!(standalone.role.kind(), RoleKind::StandaloneOutcome);
    assert_eq!(
        standalone.role.side_names(),
        ["template:Yes".to_owned(), "template:No".to_owned()]
    );
}

/// The registry is live and can publish shapes this version has not seen. None of them
/// should fail the whole fetch.
#[test]
fn unrecognised_registry_shapes_degrade_rather_than_fail() {
    let odd_role = template(json!({
        "id": "x", "role": "somethingNew", "name": "n", "description": "d", "keywords": []
    }));
    assert_eq!(
        odd_role.role.kind(),
        RoleKind::StandaloneOutcome,
        "an unknown role string falls back to the oldest kind"
    );

    let odd_hint = template(json!({
        "id": "x", "role": "standaloneOutcome", "name": "n", "description": "d",
        "keywords": [["k", "colour"]]
    }));
    let hint = odd_hint.hint_of("k").unwrap();
    assert_eq!(hint, &KeywordHint::Unknown("colour".to_owned()));
    assert!(!hint.is_known());
    assert_eq!(hint.as_str(), "colour");
    assert_eq!(
        validate_keyword_value(hint, "anything", &deploying()),
        None,
        "an unknown hint gets the generic checks only"
    );

    // A standalone role publishing the wrong number of side names falls back to Yes/No
    // rather than panicking on the array conversion.
    let odd_sides = template(json!({
        "id": "x", "role": { "standaloneOutcome": { "sideNames": ["Only"] } },
        "name": "n", "description": "d", "keywords": []
    }));
    assert_eq!(
        odd_sides.role.side_names(),
        ["Yes".to_owned(), "No".to_owned()]
    );
}

#[test]
fn the_wire_name_for_the_string_hint_is_string() {
    let hint = KeywordHint::from("string");
    assert_eq!(hint, KeywordHint::Text);
    assert_eq!(hint.as_str(), "string");
    assert_eq!(serde_json::to_value(&hint).unwrap(), json!("string"));
}

// ---------------------------------------------------------------------------
// Lookup
// ---------------------------------------------------------------------------

fn registry() -> Vec<Template> {
    vec![
        template(json!({
            "id": "sportsContestResult", "role": "question", "name": "n", "description": "d",
            "keywords": [["scheduledStart", "dateTime"]]
        })),
        template(json!({
            "id": "sportsContestParticipant",
            "role": { "questionOutcome": { "parent": "sportsContestResult" } },
            "name": "n", "description": "d", "keywords": [["participant", "shortString"]]
        })),
        template(json!({
            "id": "sportsContestDraw",
            "role": { "questionOutcome": { "parent": "sportsContestResult" } },
            "name": "n", "description": "d", "keywords": []
        })),
        template(json!({
            "id": "binaryPrice4", "role": "standaloneOutcome",
            "name": "Will {perp} exceed {threshold}?", "description": "d",
            "keywords": [["perp", "hlPerp"], ["threshold", "uDecimal"], ["time", "dateTime"]]
        })),
    ]
}

#[test]
fn a_missing_template_reports_what_the_registry_does_hold() {
    let registry = registry();
    assert!(find(&registry, "binaryPrice4").is_some());
    assert!(find(&registry, "binaryPrice9").is_none());

    let error = require(&registry, "binaryPrice9").unwrap_err();
    let message = error.to_string();
    assert!(matches!(error, Error::UnknownTemplate { .. }));
    assert!(
        message.contains("binaryPrice4") && message.contains("sportsContestResult"),
        "the error should show the drift, got: {message}"
    );
}

#[test]
fn a_questions_children_are_found_by_parent() {
    let registry = registry();
    let children: Vec<&str> = named_outcome_templates(&registry, "sportsContestResult")
        .iter()
        .map(|t| t.id.as_str())
        .collect();
    assert_eq!(children, ["sportsContestParticipant", "sportsContestDraw"]);
    assert!(named_outcome_templates(&registry, "binaryPrice4").is_empty());
}

// ---------------------------------------------------------------------------
// Keyword values
// ---------------------------------------------------------------------------

#[test]
fn the_numeric_grammars_are_exact() {
    let uint = KeywordHint::UInt;
    for good in ["0", "1", "250", "99999"] {
        assert_eq!(
            validate_keyword_value(&uint, good, &deploying()),
            None,
            "{good}"
        );
    }
    for bad in ["-1", "+1", "01", "00", "1.0", "1e3", " 1", "abc", ""] {
        assert!(
            validate_keyword_value(&uint, bad, &deploying()).is_some(),
            "uInt should refuse {bad:?}"
        );
    }

    let decimal = KeywordHint::UDecimal;
    for good in ["0", "0.5", "250", "50000", "1.25"] {
        assert_eq!(
            validate_keyword_value(&decimal, good, &deploying()),
            None,
            "{good}"
        );
    }
    // Trailing zeros are refused, not normalised: the exchange hashes the string it is given.
    for bad in ["77331.00", "1.50", "0.0", "-1", "1e3", "01", ".5", "1.", ""] {
        assert!(
            validate_keyword_value(&decimal, bad, &deploying()).is_some(),
            "uDecimal should refuse {bad:?}"
        );
    }
}

#[test]
fn date_and_datetime_hints_demand_their_own_form() {
    let future = "20261001";
    assert_eq!(
        validate_keyword_value(&KeywordHint::Date, future, &deploying()),
        None
    );
    // A dateTime value under a date hint, and vice versa, are both refused.
    assert!(
        validate_keyword_value(&KeywordHint::Date, "20261001-1200", &deploying()).is_some(),
        "a date hint must not accept a time"
    );
    assert!(
        validate_keyword_value(&KeywordHint::DateTime, future, &deploying()).is_some(),
        "a dateTime hint must not accept a bare day"
    );
}

#[test]
fn dated_keywords_must_be_ahead_but_within_a_year() {
    let hint = KeywordHint::DateTime;
    assert!(
        validate_keyword_value(&hint, "20260801-1200", &deploying()).is_some(),
        "the past is refused when deploying"
    );
    assert_eq!(
        validate_keyword_value(&hint, "20260801-1200", &ValidateOptions::for_reading()),
        None,
        "and allowed when re-reading a settled market"
    );

    let within = format!("{}", (now() + Duration::days(300)).format("%Y%m%d-%H%M"));
    assert_eq!(validate_keyword_value(&hint, &within, &deploying()), None);

    let beyond = format!("{}", (now() + Duration::days(400)).format("%Y%m%d-%H%M"));
    assert!(validate_keyword_value(&hint, &beyond, &deploying()).is_some());
}

/// `{` and `}` would be read back as placeholders and `|` is the separator between
/// `keyword:value` pairs, so a value carrying either would not survive the round trip.
#[test]
fn characters_that_break_the_round_trip_are_refused() {
    for bad in ["a|b", "a{b", "a}b"] {
        assert_eq!(
            validate_keyword_value(&KeywordHint::Text, bad, &deploying()),
            Some("Must not contain { } |".to_owned()),
            "{bad:?}"
        );
    }
}

#[test]
fn length_limits_apply_per_hint() {
    let long = "x".repeat(101);
    assert!(validate_keyword_value(&KeywordHint::Text, &long, &deploying()).is_some());

    let eleven = "x".repeat(11);
    assert!(validate_keyword_value(&KeywordHint::ShortString, &eleven, &deploying()).is_some());
    assert_eq!(
        validate_keyword_value(
            &KeywordHint::ShortString,
            "x".repeat(10).as_str(),
            &deploying()
        ),
        None
    );
}

#[test]
fn a_perp_is_only_checked_when_the_universe_is_supplied() {
    let hint = KeywordHint::HlPerp;
    assert_eq!(
        validate_keyword_value(&hint, "NOTAPERP", &deploying()),
        None,
        "with no universe the hint cannot be checked, and refusing everything would be worse"
    );

    let options = ValidateOptions {
        known_perps: Some(["BTC".to_owned(), "ETH".to_owned()].into()),
        now: Some(now()),
        allow_past_dates: false,
    };
    assert_eq!(validate_keyword_value(&hint, "BTC", &options), None);
    assert!(validate_keyword_value(&hint, "NOTAPERP", &options).is_some());
}

/// Every problem at once. A deployer has a limited number of actions per day, so being told
/// about one mistake at a time is expensive.
#[test]
fn validation_reports_every_problem_together() {
    let registry = registry();
    let binary = find(&registry, "binaryPrice4").unwrap();

    let problems = validate_instance(
        binary,
        &values(&[
            ("threshold", "50000.00"), // trailing zeros
            ("time", "20260101-1200"), // in the past
            ("notAKeyword", "x"),      // undeclared
                                       // and `perp` is missing entirely
        ]),
        &deploying(),
    );

    let found: BTreeSet<&str> = problems.iter().map(|p| p.keyword.as_str()).collect();
    assert_eq!(
        found,
        ["perp", "threshold", "time", "notAKeyword"]
            .into_iter()
            .collect()
    );

    let error = assert_instance(binary, &values(&[("perp", "BTC")]), &deploying()).unwrap_err();
    assert!(matches!(error, Error::Instance { .. }));
    let message = error.to_string();
    assert!(
        message.contains("threshold") && message.contains("time"),
        "{message}"
    );
}

#[test]
fn a_complete_instance_validates_clean() {
    let registry = registry();
    let binary = find(&registry, "binaryPrice4").unwrap();
    let good = values(&[
        ("perp", "BTC"),
        ("threshold", "50000"),
        ("time", "20261001-1200"),
    ]);
    assert_eq!(
        validate_instance(binary, &good, &deploying()),
        Vec::<outcome_hip4_core::TemplateProblem>::new()
    );
    assert!(assert_instance(binary, &good, &deploying()).is_ok());
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

#[test]
fn unknown_placeholders_are_left_in_place() {
    let filled = values(&[("perp", "BTC")]);
    assert_eq!(
        render("Will {perp} exceed {threshold}?", &filled),
        "Will BTC exceed {threshold}?",
        "an unfilled placeholder stays visible rather than blanking out"
    );
    assert_eq!(render("no placeholders", &filled), "no placeholders");
    assert_eq!(render("", &filled), "");
}

#[test]
fn malformed_braces_do_not_eat_the_text() {
    let empty = BTreeMap::new();
    assert_eq!(render("unclosed {perp", &empty), "unclosed {perp");
    assert_eq!(render("{}", &empty), "{}");
    assert_eq!(render("a { b } c", &empty), "a { b } c");
    assert_eq!(render("{{perp}}", &values(&[("perp", "BTC")])), "{BTC}");
}

#[test]
fn placeholders_are_listed_in_order() {
    assert_eq!(
        placeholders_in("{a} then {b} then {a}"),
        ["a".to_owned(), "b".to_owned(), "a".to_owned()]
    );
    assert_eq!(placeholders_in("none here"), Vec::<String>::new());
    assert_eq!(placeholders_in("{}"), Vec::<String>::new());
}

/// A template using a placeholder it never declares cannot be fully instantiated. That is a
/// fault in the registry, not in the caller's values, so it is worth surfacing separately.
#[test]
fn placeholders_a_template_never_declares_are_reported() {
    let broken = template(json!({
        "id": "broken",
        "role": { "standaloneOutcome": { "sideNames": ["{sideA}", "No"] } },
        "name": "Will {perp} exceed {threshold}?",
        "description": "about {perp} and {undeclared}",
        "keywords": [["perp", "hlPerp"]]
    }));
    assert_eq!(
        broken.unfillable_placeholders(),
        [
            "sideA".to_owned(),
            "threshold".to_owned(),
            "undeclared".to_owned()
        ]
    );

    let sound = template(json!({
        "id": "sound", "role": "standaloneOutcome",
        "name": "Will {perp} exceed {threshold}?", "description": "d",
        "keywords": [["perp", "hlPerp"], ["threshold", "uDecimal"]]
    }));
    assert_eq!(sound.unfillable_placeholders(), Vec::<String>::new());
}

// ---------------------------------------------------------------------------
// The description round trip
// ---------------------------------------------------------------------------

#[test]
fn descriptions_round_trip_sorted_and_pipe_joined() {
    let v = values(&[
        ("time", "20260901-1200"),
        ("perp", "BTC"),
        ("threshold", "50000"),
    ]);
    let description = instance_description(&v);
    assert_eq!(description, "perp:BTC|threshold:50000|time:20260901-1200");
    assert_eq!(parse_instance_description(&description, None), v);
    assert_eq!(instance_description(&BTreeMap::new()), "");
}

/// A value may carry a glued `metadata=` routing tag whose body itself contains `|`, so the
/// segments after it cannot be told from real keywords by shape alone. The declared keyword
/// set is what disambiguates them.
#[test]
fn a_glued_metadata_tag_is_cut_from_the_value() {
    let raw = "threshold:65000 metadata=category:economics|subCategory:N/A|time:20260807-1600";

    let without = parse_instance_description(raw, None);
    assert_eq!(without.get("threshold").map(String::as_str), Some("65000"));
    assert_eq!(
        without.get("time").map(String::as_str),
        Some("20260807-1600"),
        "a real keyword after the tag is kept"
    );
    assert_eq!(
        without.get("subCategory").map(String::as_str),
        Some("N/A"),
        "with no declared set, tag body is kept: a stray extra is visible, a dropped real one is not"
    );

    let with = parse_instance_description(raw, Some(&declared(&["threshold", "time"])));
    assert_eq!(with.get("threshold").map(String::as_str), Some("65000"));
    assert_eq!(with.get("time").map(String::as_str), Some("20260807-1600"));
    assert_eq!(with.get("subCategory"), None, "tag body dropped");
}

#[test]
fn an_empty_declared_set_does_not_drop_everything() {
    let raw = "threshold:65000 metadata=category:economics|subCategory:N/A";
    let parsed = parse_instance_description(raw, Some(&BTreeSet::new()));
    assert_eq!(parsed.get("threshold").map(String::as_str), Some("65000"));
    assert_eq!(parsed.get("subCategory").map(String::as_str), Some("N/A"));
}

#[test]
fn malformed_description_segments_are_skipped() {
    let parsed = parse_instance_description("perp:BTC|nocolon|:novalue|threshold:50000", None);
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed.get("perp").map(String::as_str), Some("BTC"));
    assert_eq!(parsed.get("threshold").map(String::as_str), Some("50000"));
    assert!(parse_instance_description("", None).is_empty());
}

#[test]
fn a_value_may_itself_contain_a_colon() {
    let parsed = parse_instance_description("name:BTC:USD|threshold:50000", None);
    assert_eq!(parsed.get("name").map(String::as_str), Some("BTC:USD"));
}

#[test]
fn a_template_id_is_read_off_the_outcome_name() {
    assert_eq!(
        template_id_of_outcome("template:binaryPrice4"),
        Some("binaryPrice4")
    );
    assert_eq!(template_id_of_outcome("BTC above 50000"), None);
    assert_eq!(template_id_of_outcome(""), None);
}

// ---------------------------------------------------------------------------
// Versioning
// ---------------------------------------------------------------------------

#[test]
fn an_id_splits_into_series_and_version() {
    assert_eq!(parse_series_id("binaryPrice").base, "binaryPrice");
    assert_eq!(parse_series_id("binaryPrice").index, 1);
    assert_eq!(parse_series_id("binaryPrice4").base, "binaryPrice");
    assert_eq!(parse_series_id("binaryPrice4").index, 4);
    assert_eq!(parse_series_id("binaryPrice12").index, 12);
    // A bare number has no series base to speak of.
    assert_eq!(parse_series_id("4").base, "4");
    assert_eq!(parse_series_id("4").index, 1);
    assert_eq!(parse_series_id("").base, "");
}

/// A lone id carrying a suffix is not deprecated. With nothing to compare it to there is no
/// successor to name, and calling it deprecated would hide the only template of its kind.
#[test]
fn a_lone_suffixed_id_is_not_deprecated() {
    let facts = series_facts(["binaryPrice4"]);
    assert!(facts.deprecated.is_empty());
    assert_eq!(superseded_by("binaryPrice4", ["binaryPrice4"]), None);
}

#[test]
fn the_highest_index_in_a_series_wins() {
    let ids = ["binaryPrice", "binaryPrice2", "binaryPrice4", "priceTouch"];
    let facts = series_facts(ids);
    assert_eq!(
        facts.deprecated,
        ["binaryPrice".to_owned(), "binaryPrice2".to_owned()]
            .into_iter()
            .collect()
    );
    assert_eq!(
        facts.current_of.get("binaryPrice").map(String::as_str),
        Some("binaryPrice4")
    );
    assert_eq!(
        superseded_by("binaryPrice2", ids).as_deref(),
        Some("binaryPrice4")
    );
    assert_eq!(
        superseded_by("priceTouch", ids),
        None,
        "no series to compare"
    );
    assert_eq!(
        superseded_by("binaryPrice4", ids),
        None,
        "it is the current one"
    );
}

#[test]
fn a_registry_splits_into_current_and_superseded() {
    let registry: Vec<Template> = ["binaryPrice", "binaryPrice4", "priceTouch"]
        .into_iter()
        .map(|id| {
            template(json!({
                "id": id, "role": "standaloneOutcome", "name": "n", "description": "d",
                "keywords": []
            }))
        })
        .collect();

    let split = split_by_series(&registry);
    let current: Vec<&str> = split.current.iter().map(|t| t.id.as_str()).collect();
    let deprecated: Vec<&str> = split.deprecated.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(current, ["binaryPrice4", "priceTouch"]);
    assert_eq!(deprecated, ["binaryPrice"]);
}

#[test]
fn uint_is_bounded_independently_of_decimal() {
    let overflow = "18446744073709551616";
    assert!(
        validate_keyword_value(&KeywordHint::UInt, &u64::MAX.to_string(), &deploying()).is_none()
    );
    assert!(validate_keyword_value(&KeywordHint::UInt, overflow, &deploying()).is_some());
    assert!(validate_keyword_value(&KeywordHint::UDecimal, overflow, &deploying()).is_none());
}

#[test]
fn rendered_display_limits_count_characters_after_interpolation() {
    for (role, limit) in [
        (json!("question"), 70),
        (json!("standaloneOutcome"), 70),
        (json!("questionOutcome"), 25),
    ] {
        let template = template(
            json!({"id":"t","role":role,"name":"x{v}","description":"","keywords":[["v","string"]]}),
        );
        for (len, valid) in [(limit - 1, true), (limit, false)] {
            let values = values(&[("v", &"é".repeat(len))]);
            assert_eq!(
                assert_instance(&template, &values, &deploying()).is_ok(),
                valid
            );
        }
    }
    let template = template(
        json!({"id":"t","role":{"standaloneOutcome":{"sideNames":["x{v}","{v}y"]}},
        "name":"market","description":"","keywords":[["v","string"]]}),
    );
    assert!(assert_instance(&template, &values(&[("v", "123456789")]), &deploying()).is_ok());
    let errors = validate_instance(&template, &values(&[("v", "1234567890")]), &deploying());
    assert_eq!(
        errors
            .iter()
            .map(|e| e.keyword.as_str())
            .collect::<Vec<_>>(),
        ["sideNames[0]", "sideNames[1]"]
    );
}

#[test]
fn deployer_grants_round_trip_current_and_legacy_snapshots() {
    // Excerpt of the 2026-12-03 mainnet outcomeMeta response.
    let mut entry = json!({"deployer":"0x08e9c89f46dccee91bdb85c6532eb93a4c335efe","venue":"skew",
        "subDeployers":[["settleQuestion",["0x1c867861e0cffb0eba07d9d94f716189c130dac6"]]]});
    for grants in [entry.get("subDeployers").cloned(), Some(json!([])), None] {
        entry.as_object_mut().unwrap().remove("subDeployers");
        if let Some(grants) = grants {
            entry["subDeployers"] = grants;
        }
        let snapshot = json!({"outcomes":[],"questions":[],"deployers":[entry]});
        let meta: outcome_hip4_core::OutcomeMeta =
            serde_json::from_value(snapshot.clone()).unwrap();
        assert_eq!(serde_json::to_value(meta).unwrap(), snapshot);
    }
}
