//! Reading an action back.
//!
//! A propose-review-sign flow stores an action, shows it to a human, and signs it later.
//! The property that matters is that the bytes signed are the bytes reviewed: an action
//! that goes through storage must hash to exactly what it hashed to before.
//!
//! Deserialization is deliberately strict. A stored record is the only evidence of what was
//! approved, so a garbled one should fail loudly rather than load as something slightly
//! different. What it cannot judge in isolation — ranges, sortedness, counts —
//! [`OutcomeDeploy::revalidate`] covers.

use outcome_hip4::deployer::{
    Decimal, DeployerActivation, Error, OutcomeDeploy, SettleableOutcome, SubDeployerEntry,
    SubDeployerVariant, TemplateInstance, Venue, fee_scale, settle_fraction,
};
use outcome_hyperliquid::signing::{Context, connection_id};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::json;

const NONCE: u64 = 1_755_530_000_000;

fn hash<T: Serialize>(action: &T) -> String {
    format!(
        "0x{:x}",
        connection_id(action, Context::new(NONCE)).unwrap()
    )
}

fn venue() -> Venue {
    Venue::new("zzz").unwrap()
}

fn kw(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

fn addr(hex: &str) -> alloy_primitives::Address {
    hex.parse().unwrap()
}

/// Storage round trip: serialise, read back, and confirm the hash is untouched.
fn survives_storage<T: Serialize + DeserializeOwned>(action: &T) -> T {
    let stored = serde_json::to_string(action).unwrap();
    let loaded: T = serde_json::from_str(&stored).unwrap();
    assert_eq!(
        hash(action),
        hash(&loaded),
        "an action read back must hash to what it hashed to before"
    );
    assert_eq!(stored, serde_json::to_string(&loaded).unwrap());
    loaded
}

fn every_action() -> Vec<OutcomeDeploy> {
    let settleable = SettleableOutcome {
        outcome: 13065,
        name: "template:binaryPrice4".to_owned(),
        description: "perp:BTC|threshold:50000".to_owned(),
        side_names: vec!["template:Yes".to_owned(), "template:No".to_owned()],
    };
    vec![
        OutcomeDeploy::register_standalone_outcome(
            venue(),
            "binaryPrice4",
            kw(&[("perp", "BTC"), ("threshold", "50000")]),
            fee_scale("1.5").unwrap(),
        )
        .unwrap(),
        OutcomeDeploy::register_question(
            venue(),
            TemplateInstance::new(
                "sportsContestResult",
                kw(&[("participantA", "Brazil")]),
                fee_scale("0").unwrap(),
            )
            .unwrap(),
            vec![TemplateInstance::named("sportsContestDraw", []).unwrap()],
        )
        .unwrap(),
        OutcomeDeploy::register_and_associate_named_outcome(
            venue(),
            182,
            TemplateInstance::named("sportsContestParticipant", kw(&[("participant", "Spain")]))
                .unwrap(),
        ),
        OutcomeDeploy::settle_outcome(venue(), &settleable, settle_fraction("1").unwrap()).unwrap(),
        OutcomeDeploy::set_sub_deployers(
            venue(),
            vec![SubDeployerEntry::grant(
                SubDeployerVariant::SettleOutcome,
                addr("0xab04c8d8372d83ec939570fd2d956d0bb31aace3"),
            )],
        )
        .unwrap(),
    ]
}

#[test]
fn every_action_survives_storage_unchanged() {
    for action in every_action() {
        let loaded = survives_storage(&action);
        assert!(
            loaded.revalidate().is_ok(),
            "a freshly built action always passes"
        );
    }
    for activation in [
        DeployerActivation::Activate(venue()),
        DeployerActivation::Deactivate,
    ] {
        survives_storage(&activation);
    }
}

/// `Operation::name` is the wire key, and each grant's published name is its serde name.
#[test]
fn operation_names_and_grants_match_the_wire() {
    for action in every_action() {
        let wire = serde_json::to_value(&action).unwrap();
        let key = wire["operation"]
            .as_object()
            .unwrap()
            .keys()
            .next()
            .unwrap()
            .clone();
        assert_eq!(action.operation.name(), key);
        if let Some(grant) = action.operation.required_grant() {
            assert_eq!(
                serde_json::to_value(grant).unwrap(),
                json!(grant.published_name())
            );
        } else {
            assert_eq!(key, "setSubDeployers");
        }
    }
}

/// Each operation needs exactly the grant the published deployer reference names for it.
#[test]
fn every_operation_requires_its_documented_grant() {
    let expected = [
        Some(SubDeployerVariant::RegisterStandaloneOutcomeFromTemplate),
        Some(SubDeployerVariant::RegisterQuestionFromTemplate),
        Some(SubDeployerVariant::RegisterAndAssociateNamedOutcomeFromTemplate),
        Some(SubDeployerVariant::SettleOutcome),
        None,
    ];
    let actual: Vec<_> = every_action()
        .iter()
        .map(|action| action.operation.required_grant())
        .collect();
    assert_eq!(actual, expected);
    let settle_question = outcome_hip4::deployer::settle_question(
        venue(),
        &outcome_hip4::deployer::QuestionToSettle {
            question: 182,
            name: "q".into(),
            description: String::new(),
            named_outcomes: vec![1, 2],
            settled_named_outcomes: vec![],
        },
        &[1, 2].map(|outcome| SettleableOutcome {
            outcome,
            name: "o".into(),
            description: String::new(),
            side_names: vec!["Yes".into(), "No".into()],
        }),
        1,
    )
    .unwrap();
    assert_eq!(
        settle_question.operation.required_grant(),
        Some(SubDeployerVariant::SettleQuestion)
    );
    assert_eq!(
        SubDeployerVariant::SettleQuestion.published_name(),
        "settleQuestion"
    );
}

/// The two activation forms are different actions and must not be confused on the way in.
/// `deactivate: null` is a present field holding null, not an absent one.
#[test]
fn activation_and_deactivation_read_back_distinctly() {
    let activate: DeployerActivation = serde_json::from_value(
        json!({"type": "activateOutcomeDeployer", "activate": {"venueName": "zzz"}}),
    )
    .unwrap();
    assert!(matches!(activate, DeployerActivation::Activate(v) if v.as_str() == "zzz"));

    let deactivate: DeployerActivation =
        serde_json::from_value(json!({"type": "activateOutcomeDeployer", "deactivate": null}))
            .unwrap();
    assert!(matches!(deactivate, DeployerActivation::Deactivate));

    for bad in [
        json!({"type": "activateOutcomeDeployer"}),
        json!({"type": "activateOutcomeDeployer", "activate": {"venueName": "zzz"}, "deactivate": null}),
        json!({"type": "somethingElse", "deactivate": null}),
    ] {
        assert!(
            serde_json::from_value::<DeployerActivation>(bad.clone()).is_err(),
            "{bad} should not read back"
        );
    }
}

/// A record whose tag says something else is not this action. Relabelling it silently would
/// mean signing something other than what was stored.
#[test]
fn a_wrong_action_tag_is_refused() {
    let mut stored: serde_json::Value = serde_json::to_value(&every_action()[0]).unwrap();
    stored["type"] = json!("spotDeploy");
    assert!(serde_json::from_value::<OutcomeDeploy>(stored).is_err());
}

/// `details` is empty by protocol. A stored settlement carrying anything else was not
/// produced by this crate and must not be signed.
#[test]
fn a_non_empty_details_is_refused() {
    let mut stored: serde_json::Value = serde_json::to_value(&every_action()[3]).unwrap();
    assert_eq!(stored["operation"]["settleOutcome"]["details"], json!(""));
    stored["operation"]["settleOutcome"]["details"] = json!("note");
    assert!(serde_json::from_value::<OutcomeDeploy>(stored).is_err());
}

/// A decimal that would be rewritten on the way out is refused on the way in, because
/// rewriting it would change the hash of an action someone already approved.
#[test]
fn a_non_canonical_decimal_is_refused() {
    let mut stored: serde_json::Value = serde_json::to_value(&every_action()[0]).unwrap();
    let scale =
        &mut stored["operation"]["registerStandaloneOutcomeFromTemplate"]["deployerFeeScale"];
    assert_eq!(*scale, json!("1.5"));
    *scale = json!("1.50");
    let error = serde_json::from_value::<OutcomeDeploy>(stored).unwrap_err();
    assert!(error.to_string().contains("canonical"), "{error}");
}

#[test]
fn an_invalid_venue_is_refused() {
    let mut stored: serde_json::Value = serde_json::to_value(&every_action()[0]).unwrap();
    stored["venue"] = json!("spot");
    assert!(serde_json::from_value::<OutcomeDeploy>(stored).is_err());
}

/// An operation this version does not know is refused rather than passed through. The
/// alternative would be signing an action we cannot show a reviewer the meaning of.
#[test]
fn an_unknown_operation_is_refused() {
    let stored = json!({
        "type": "outcomeDeploy",
        "venue": "zzz",
        "operation": { "someFutureOperation": { "whatever": 1 } }
    });
    assert!(serde_json::from_value::<OutcomeDeploy>(stored).is_err());
}

// ---------------------------------------------------------------------------
// What deserialization cannot judge on its own
// ---------------------------------------------------------------------------

/// A bare `Decimal` carries no range, so an out-of-range fraction parses. `revalidate` is
/// what catches it — and it matters, since the fraction decides which side gets paid.
#[test]
fn an_out_of_range_fraction_parses_but_fails_revalidation() {
    let mut stored: serde_json::Value = serde_json::to_value(&every_action()[3]).unwrap();
    stored["operation"]["settleOutcome"]["settleFraction"] = json!("5");

    let loaded: OutcomeDeploy = serde_json::from_value(stored).unwrap();
    assert!(matches!(
        loaded.revalidate(),
        Err(Error::DecimalRange { .. })
    ));
}

#[test]
fn an_out_of_range_fee_scale_fails_revalidation() {
    let mut stored: serde_json::Value = serde_json::to_value(&every_action()[0]).unwrap();
    stored["operation"]["registerStandaloneOutcomeFromTemplate"]["deployerFeeScale"] = json!("11");
    let loaded: OutcomeDeploy = serde_json::from_value(stored).unwrap();
    assert!(matches!(
        loaded.revalidate(),
        Err(Error::DecimalRange { .. })
    ));
}

/// Reading does not re-sort keywords: the point of reading an action back is to reproduce
/// the bytes that were reviewed, and reordering them would defeat that. So an unsorted
/// stored action loads faithfully and is reported by `revalidate` instead.
#[test]
fn unsorted_keywords_load_faithfully_and_are_reported() {
    let mut stored: serde_json::Value = serde_json::to_value(&every_action()[0]).unwrap();
    stored["operation"]["registerStandaloneOutcomeFromTemplate"]["keywordToValue"] =
        json!([["threshold", "50000"], ["perp", "BTC"]]);

    let loaded: OutcomeDeploy = serde_json::from_value(stored.clone()).unwrap();
    assert_eq!(
        serde_json::to_value(&loaded).unwrap(),
        stored,
        "the bytes must be reproduced exactly, unsorted and all"
    );
    assert!(matches!(
        loaded.revalidate(),
        Err(Error::KeywordsUnsorted { .. })
    ));
}

#[test]
fn an_empty_question_fails_revalidation() {
    let mut stored: serde_json::Value = serde_json::to_value(&every_action()[1]).unwrap();
    stored["operation"]["registerQuestionFromTemplate"]["namedOutcomeTemplateInstances"] =
        json!([]);
    let loaded: OutcomeDeploy = serde_json::from_value(stored).unwrap();
    assert!(matches!(
        loaded.revalidate(),
        Err(Error::QuestionOutcomeCount { found: 0 })
    ));
}

/// An address stored checksummed comes back lowercase, which is the only form the exchange
/// hashes. Storage should not be able to smuggle a casing change into a signature.
#[test]
fn a_checksummed_address_is_normalised_on_the_way_in() {
    let stored = json!({
        "type": "outcomeDeploy",
        "venue": "zzz",
        "operation": { "setSubDeployers": [{
            "variant": "settleOutcome",
            "user": "0xAb04C8D8372d83Ec939570fD2d956d0BB31aACe3",
            "allowed": true
        }]}
    });
    let loaded: OutcomeDeploy = serde_json::from_value(stored).unwrap();
    let written = serde_json::to_value(&loaded).unwrap();
    assert_eq!(
        written["operation"]["setSubDeployers"][0]["user"],
        json!("0xab04c8d8372d83ec939570fd2d956d0bb31aace3")
    );
}

/// Reading an action back must reproduce the reference hash, not merely its own.
#[test]
fn a_stored_action_still_matches_its_reference_vector() {
    let vectors: serde_json::Value =
        serde_json::from_str(include_str!("parity/deployer-vectors.json")).unwrap();
    let action = OutcomeDeploy::register_standalone_outcome(
        venue(),
        "binaryPrice4",
        kw(&[
            ("perp", "BTC"),
            ("priceDescription", "Bitcoin"),
            ("seconds", "60"),
            ("threshold", "50000"),
            ("time", "20260901-1200"),
        ]),
        Decimal::zero(),
    )
    .unwrap();

    let reference = vectors["l1ActionHash"]["registerStandaloneOutcome"]
        .as_str()
        .unwrap();
    assert_eq!(hash(&action), reference);
    assert_eq!(hash(&survives_storage(&action)), reference);
}

#[test]
fn stored_question_settlements_require_distinct_binary_outcomes_and_one_winner() {
    for (entries, valid) in [
        (vec![(1, "1"), (2, "0")], true),
        (vec![(1, "1"), (1, "0")], false),
        (vec![(1, "1"), (2, "0.5")], false),
        (vec![(1, "1"), (2, "1")], false),
        (vec![(1, "0")], false),
        (vec![], false),
    ] {
        let settlements: Vec<_> = entries
            .iter()
            .map(|(id, fraction)| {
                json!({
                    "outcome": id, "settleFraction": fraction, "details": "",
                    "nameAndDescription": ["name", "description"], "sideNames": ["Yes", "No"]
                })
            })
            .collect();
        let stored = json!({"type":"outcomeDeploy","venue":"abc","operation":{"settleQuestion2":{
            "question":7, "nameAndDescription":["q","d"], "outcomeSettlements":settlements
        }}});
        let action: OutcomeDeploy = serde_json::from_value(stored).unwrap();
        assert_eq!(action.revalidate().is_ok(), valid, "{entries:?}");
    }
}
