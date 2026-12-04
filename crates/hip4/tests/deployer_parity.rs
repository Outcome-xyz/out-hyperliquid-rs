//! Parity for the **typed** actions, against the Hyperliquid Python SDK.
//!
//! The signing crate's parity test proves the encoder, feeding it hand-written
//! insertion-ordered JSON. This one proves the modelling: it builds each action through the
//! public API and checks that what the structs serialise to hashes to the reference value.
//!
//! That distinction is the whole point. `hypersdk` 0.2.18 has a byte-correct encoder and
//! still gets HIP-4 wrong, because its action types omit the `venue` field and the
//! `operation` wrapper — a bug an encoder test cannot see. See
//! [`the_bare_variant_shape_is_not_what_we_sign`].
//!
//! Regenerate with:
//!
//! ```text
//! python3 tests/parity/generate-deployer-vectors.py > tests/parity/deployer-vectors.json
//! ```

use outcome_hip4::deployer::{
    Decimal, DeployerActivation, OutcomeDeploy, QuestionToSettle, SettleableOutcome,
    SubDeployerEntry, SubDeployerVariant, TemplateInstance, Venue, fee_scale, settle_fraction,
    settle_question,
};
use outcome_hyperliquid::signing::{Context, connection_id};
use serde::Serialize;
use serde_json::{Value, json};

const LEADER: &str = "0x251fd19df63a83652eea93a6a5e451aa5ce81e4c";
const AGENT: &str = "0xab04c8d8372d83ec939570fd2d956d0bb31aace3";
const NONCE: u64 = 1_755_530_000_000;

fn vectors() -> Value {
    serde_json::from_str(include_str!("parity/deployer-vectors.json")).unwrap()
}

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

// ---------------------------------------------------------------------------
// Each action, built the way a caller would build it.
// ---------------------------------------------------------------------------

fn register_standalone() -> OutcomeDeploy {
    OutcomeDeploy::register_standalone_outcome(
        venue(),
        "binaryPrice4",
        kw(&[
            // Deliberately out of order: the builder sorts, as the exchange requires.
            ("time", "20260901-1200"),
            ("perp", "BTC"),
            ("threshold", "50000"),
            ("priceDescription", "Bitcoin"),
            ("seconds", "60"),
        ]),
        fee_scale("0").unwrap(),
    )
    .unwrap()
}

fn register_question() -> OutcomeDeploy {
    OutcomeDeploy::register_question(
        venue(),
        TemplateInstance::new(
            "sportsContestResult",
            kw(&[("participantA", "Brazil"), ("participantB", "Spain")]),
            fee_scale("1.5").unwrap(),
        )
        .unwrap(),
        vec![
            TemplateInstance::named("sportsContestParticipant", kw(&[("participant", "Brazil")]))
                .unwrap(),
            // No keywords at all: the empty list still has to encode as an empty array.
            TemplateInstance::named("sportsContestDraw", []).unwrap(),
        ],
    )
    .unwrap()
}

fn register_associate() -> OutcomeDeploy {
    OutcomeDeploy::register_and_associate_named_outcome(
        venue(),
        182,
        TemplateInstance::named("sportsContestParticipant", kw(&[("participant", "Spain")]))
            .unwrap(),
    )
}

fn set_sub_deployers() -> OutcomeDeploy {
    OutcomeDeploy::set_sub_deployers(
        venue(),
        vec![
            SubDeployerEntry::grant(SubDeployerVariant::SettleOutcome, addr(AGENT)),
            SubDeployerEntry::revoke(SubDeployerVariant::SettleQuestion, addr(LEADER)),
        ],
    )
    .unwrap()
}

fn settle_outcome() -> OutcomeDeploy {
    let outcome = SettleableOutcome {
        outcome: 13065,
        name: "template:binaryPrice4".to_owned(),
        description: "perp:BTC|threshold:50000|time:20260901-1200".to_owned(),
        side_names: vec!["template:Yes".to_owned(), "template:No".to_owned()],
    };
    OutcomeDeploy::settle_outcome(venue(), &outcome, settle_fraction("1").unwrap()).unwrap()
}

fn settle_a_question() -> OutcomeDeploy {
    let live: Vec<SettleableOutcome> = [7003, 7004, 7005]
        .into_iter()
        .map(|outcome| SettleableOutcome {
            outcome,
            name: "Chicken".to_owned(),
            description: "N/A".to_owned(),
            side_names: vec!["Yes".to_owned(), "No".to_owned()],
        })
        .collect();
    let question = QuestionToSettle {
        question: 182,
        name: "What will Hypurr eat most of?".to_owned(),
        description: "A food journal".to_owned(),
        named_outcomes: vec![7003, 7004, 7005],
        settled_named_outcomes: vec![],
    };
    settle_question(venue(), &question, &live, 7004).unwrap()
}

/// Reports every mismatch at once: a shape change usually breaks more than one action, and
/// seeing which ones survive localises it.
fn check_all(group: &str, cases: &[(&str, String)]) {
    let expected = &vectors()[group];
    let mut failures = Vec::new();
    for (label, got) in cases {
        let want = expected[label]
            .as_str()
            .unwrap_or_else(|| panic!("no vector for {group}/{label}"));
        if got == want {
            println!("ok   {group}/{label}");
        } else {
            failures.push(format!(
                "  {group}/{label}\n    want {want}\n    got  {got}"
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} {group} vectors mismatched:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

#[test]
fn every_typed_action_hashes_to_its_reference_vector() {
    check_all(
        "l1ActionHash",
        &[
            ("registerStandaloneOutcome", hash(&register_standalone())),
            ("registerQuestion", hash(&register_question())),
            (
                "registerAndAssociateNamedOutcome",
                hash(&register_associate()),
            ),
            ("setSubDeployers", hash(&set_sub_deployers())),
            ("settleOutcome", hash(&settle_outcome())),
            ("settleQuestion", hash(&settle_a_question())),
            ("activate", hash(&DeployerActivation::Activate(venue()))),
            ("deactivate", hash(&DeployerActivation::Deactivate)),
        ],
    );
}

/// The exact JSON an action serialises to, pinned against the published HIP-4 deployer
/// actions reference. The hash test above would catch any change to this, but not say what
/// changed.
#[test]
fn the_envelope_is_type_venue_operation() {
    assert_eq!(
        serde_json::to_value(register_standalone()).unwrap(),
        json!({
            "type": "outcomeDeploy",
            "venue": "zzz",
            "operation": {
                "registerStandaloneOutcomeFromTemplate": {
                    "id": "binaryPrice4",
                    "keywordToValue": [
                        ["perp", "BTC"],
                        ["priceDescription", "Bitcoin"],
                        ["seconds", "60"],
                        ["threshold", "50000"],
                        ["time", "20260901-1200"]
                    ],
                    "deployerFeeScale": "0"
                }
            }
        })
    );
}

/// `activateOutcomeDeployer` carries neither a venue field nor an operation wrapper, and
/// deactivation is `null` rather than an empty object.
#[test]
fn activation_carries_neither_wrapper() {
    assert_eq!(
        serde_json::to_value(DeployerActivation::Activate(venue())).unwrap(),
        json!({ "type": "activateOutcomeDeployer", "activate": { "venueName": "zzz" } })
    );
    assert_eq!(
        serde_json::to_value(DeployerActivation::Deactivate).unwrap(),
        json!({ "type": "activateOutcomeDeployer", "deactivate": null })
    );
}

/// A named outcome inherits its question's fee scale, so the field is *absent* rather than
/// zero. Absence is part of the wire shape and changes the hash.
#[test]
fn named_outcomes_omit_the_fee_scale_field() {
    let named = TemplateInstance::named("sportsContestDraw", []).unwrap();
    let json = serde_json::to_value(&named).unwrap();
    assert_eq!(
        json,
        json!({ "id": "sportsContestDraw", "keywordToValue": [] })
    );
    assert!(json.get("deployerFeeScale").is_none());

    let with_fee = TemplateInstance::new("sportsContestDraw", [], Decimal::zero()).unwrap();
    assert_ne!(hash(&named), hash(&with_fee));
}

/// The shape `hypersdk` 0.2.18 emits: `type` plus the variant, with no venue and no
/// `operation` wrapper. It hashes differently, so it is not merely cosmetic — it is a
/// different signature over a different action.
#[test]
fn the_bare_variant_shape_is_not_what_we_sign() {
    let bare = json!({
        "type": "outcomeDeploy",
        "registerStandaloneOutcomeFromTemplate": {
            "id": "binaryPrice4",
            "keywordToValue": [
                ["perp", "BTC"],
                ["priceDescription", "Bitcoin"],
                ["seconds", "60"],
                ["threshold", "50000"],
                ["time", "20260901-1200"]
            ],
            "deployerFeeScale": "0"
        }
    });
    let all = vectors();
    let reference = all["l1ActionHash"]["registerStandaloneOutcome"]
        .as_str()
        .unwrap();
    assert_eq!(hash(&register_standalone()), reference);
    assert_ne!(hash(&bare), reference);
}

/// Keywords are sorted on construction. Sorting after signing would corrupt the request, so
/// the caller is never given the chance to supply an unsorted list.
#[test]
fn keywords_are_sorted_regardless_of_input_order() {
    let forward = TemplateInstance::named("t", kw(&[("a", "1"), ("b", "2"), ("c", "3")])).unwrap();
    let shuffled = TemplateInstance::named("t", kw(&[("c", "3"), ("a", "1"), ("b", "2")])).unwrap();
    assert_eq!(hash(&forward), hash(&shuffled));
    assert_eq!(
        forward
            .keyword_to_value
            .iter()
            .map(|(k, _)| k.as_str())
            .collect::<Vec<_>>(),
        ["a", "b", "c"]
    );
}

/// Addresses reach the wire lowercase even when supplied checksummed.
#[test]
fn sub_deployer_addresses_are_lowercased() {
    let checksummed = "0xAb04C8D8372d83Ec939570fD2d956d0BB31aACe3";
    let entry = SubDeployerEntry::grant(SubDeployerVariant::SettleOutcome, addr(checksummed));
    let json = serde_json::to_value(&entry).unwrap();
    assert_eq!(json["user"], json!(checksummed.to_lowercase()));
    assert_eq!(json["variant"], json!("settleOutcome"));
}

#[test]
fn malformed_inputs_are_refused_before_a_signature_exists() {
    assert!(Venue::new("spot").is_err());
    assert!(fee_scale("10.1").is_err());
    assert!(fee_scale("-1").is_err());
    assert!(settle_fraction("1.5").is_err());
    assert!(settle_fraction("1e0").is_err());
    assert!(TemplateInstance::named("", []).is_err());
    assert!(OutcomeDeploy::register_question(venue(), one_template(), vec![]).is_err());
    assert!(OutcomeDeploy::set_sub_deployers(venue(), vec![]).is_err());
}

fn one_template() -> TemplateInstance {
    TemplateInstance::new("t", [], Decimal::zero()).unwrap()
}
