//! The `outcomeMeta` payload: live outcomes, questions and deployers.
//!
//! These are read types. Optionality here is deliberate and follows what the wire actually
//! does rather than what it is documented to do — unknown fields are ignored, and a field
//! that has been observed absent is an [`Option`] even where the reference calls it
//! required. The alternative is a deserialisation failure that takes out an entire snapshot
//! because one outcome grew a field or dropped one.

use serde::{Deserialize, Serialize};

/// One side of a two-sided outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SideSpec {
    /// The side's name, as deployed.
    pub name: String,
    /// Spot token index backing the side, when the wire carries one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<u64>,
}

/// A live outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    /// Protocol-assigned index.
    pub outcome: u64,
    /// `template:<id>` for a template deployment.
    pub name: String,
    /// Pipe-joined `keyword:value` pairs.
    #[cfg_attr(
        feature = "templates",
        doc = "Decode with [`read_deployed_outcome`](crate::read_deployed_outcome)."
    )]
    #[cfg_attr(
        not(feature = "templates"),
        doc = "Decode with `read_deployed_outcome` (the `templates` feature)."
    )]
    #[serde(default)]
    pub description: String,
    /// The outcome's sides. Settlement requires exactly two, but the wire is not checked
    /// here; a malformed outcome should still deserialise so it can be reported.
    #[serde(default)]
    pub side_specs: Vec<SideSpec>,
    /// Quote token symbol. Absent on the wire for older outcomes, where callers default to
    /// `USDH` — honouring it per-outcome is what makes a venue mainnet-safe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote_token: Option<String>,
    /// Venue of the deployer that registered it. Absent for protocol outcomes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub venue: Option<String>,
    /// Fee scale it was deployed with, as a decimal string.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deployer_fee_scale: Option<String>,
}

/// A question: a container for named outcomes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    /// Protocol-assigned index.
    pub question: u64,
    /// `template:<id>` for a template deployment.
    pub name: String,
    /// Pipe-joined `keyword:value` pairs. A question's outcomes inherit its times.
    #[serde(default)]
    pub description: String,
    /// The protocol-created fallback outcome, the "none of these" side.
    ///
    /// Optional despite the reference calling it required: the TypeScript SDK guards against
    /// it being absent or null at runtime, so the wire evidently does not always carry it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_outcome: Option<u64>,
    /// The named outcomes, in display order.
    #[serde(default)]
    pub named_outcomes: Vec<u64>,
    /// Those already settled.
    #[serde(default)]
    pub settled_named_outcomes: Vec<u64>,
}

impl Question {
    /// Every outcome of this question, the fallback included.
    #[must_use]
    pub fn all_outcomes(&self) -> Vec<u64> {
        let mut all = self.named_outcomes.clone();
        all.extend(self.fallback_outcome);
        all
    }

    /// The named outcomes still awaiting settlement, in their original order.
    #[must_use]
    pub fn unsettled(&self) -> Vec<u64> {
        self.named_outcomes
            .iter()
            .copied()
            .filter(|id| !self.settled_named_outcomes.contains(id))
            .collect()
    }
}

/// An active outcome deployer and the venue it deploys under.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeployerEntry {
    /// Master account that holds the stake. Lowercase on the wire.
    pub deployer: String,
    /// Two to four lowercase letters, globally unique and never released.
    pub venue: String,
    /// Published operation names and their authorized addresses, in wire order.
    /// Older snapshots omit this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub_deployers: Option<Vec<(String, Vec<String>)>>,
}

/// The `outcomeMeta` response.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutcomeMeta {
    /// Every live outcome.
    #[serde(default)]
    pub outcomes: Vec<Outcome>,
    /// Every live question.
    #[serde(default)]
    pub questions: Vec<Question>,
    /// Active deployers and their venues.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deployers: Option<Vec<DeployerEntry>>,
    /// Protocol-wide fee scale, as a decimal string.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fee_scale: Option<String>,
}

impl OutcomeMeta {
    /// Finds an outcome by index.
    #[must_use]
    pub fn outcome(&self, id: u64) -> Option<&Outcome> {
        self.outcomes.iter().find(|outcome| outcome.outcome == id)
    }

    /// Finds a question by index.
    #[must_use]
    pub fn question(&self, id: u64) -> Option<&Question> {
        self.questions
            .iter()
            .find(|question| question.question == id)
    }

    /// The venue a deployer address holds, if it is active.
    #[must_use]
    pub fn venue_of(&self, deployer: &str) -> Option<&str> {
        let wanted = deployer.to_lowercase();
        self.deployers.as_ref()?.iter().find_map(|entry| {
            (entry.deployer.to_lowercase() == wanted).then_some(entry.venue.as_str())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_fields_do_not_break_a_snapshot() {
        // The live payload grows fields without warning. Ignoring them is what keeps one
        // new field from taking out an entire snapshot.
        let json = r#"{
            "outcomes": [{
                "outcome": 13065,
                "name": "template:binaryPrice4",
                "description": "perp:BTC|threshold:50000",
                "sideSpecs": [{"name": "Yes", "token": 7}, {"name": "No"}],
                "somethingNew": {"nested": true}
            }],
            "questions": [],
            "anotherNewField": 1
        }"#;
        let meta: OutcomeMeta = serde_json::from_str(json).unwrap();
        let outcome = &meta.outcomes[0];
        assert_eq!(outcome.outcome, 13065);
        assert_eq!(outcome.side_specs[0].token, Some(7));
        assert_eq!(outcome.side_specs[1].token, None);
        assert_eq!(outcome.quote_token, None);
    }

    #[test]
    fn a_question_without_a_fallback_still_deserialises() {
        let json = r#"{"question": 182, "name": "template:x", "namedOutcomes": [1, 2]}"#;
        let question: Question = serde_json::from_str(json).unwrap();
        assert_eq!(question.fallback_outcome, None);
        assert_eq!(question.all_outcomes(), vec![1, 2]);
        assert_eq!(question.description, "");
    }

    #[test]
    fn a_null_venue_reads_as_absent() {
        let json =
            r#"{"outcome": 1, "name": "n", "description": "", "sideSpecs": [], "venue": null}"#;
        let outcome: Outcome = serde_json::from_str(json).unwrap();
        assert_eq!(outcome.venue, None);
    }

    #[test]
    fn unsettled_skips_what_already_settled() {
        let question = Question {
            question: 182,
            name: "template:x".to_owned(),
            description: String::new(),
            fallback_outcome: Some(9),
            named_outcomes: vec![1, 2, 3],
            settled_named_outcomes: vec![2],
        };
        assert_eq!(question.unsettled(), vec![1, 3]);
        assert_eq!(question.all_outcomes(), vec![1, 2, 3, 9]);
    }

    #[test]
    fn deployer_lookup_ignores_address_casing() {
        let meta = OutcomeMeta {
            deployers: Some(vec![DeployerEntry {
                deployer: "0xa8d106881abe9a0b6ffd367788d6af91439d37f6".to_owned(),
                venue: "zzz".to_owned(),
                sub_deployers: None,
            }]),
            ..OutcomeMeta::default()
        };
        assert_eq!(
            meta.venue_of("0xA8D106881ABE9A0B6FFD367788D6AF91439D37F6"),
            Some("zzz")
        );
        assert_eq!(
            meta.venue_of("0x0000000000000000000000000000000000000000"),
            None
        );
    }
}
