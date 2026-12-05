//! Classifying live outcomes into standalone markets and question groups.

mod meta;
pub use meta::{DeployerEntry, Outcome, OutcomeMeta, Question, SideSpec};

use std::collections::{BTreeMap, BTreeSet};

/// A question and its live outcomes: the fallback first, then the named outcomes in order.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct QuestionGroup<'a> {
    /// The question.
    pub question: &'a Question,
    /// Its live outcomes. Settled named outcomes are no longer live and are absent.
    pub members: Vec<&'a Outcome>,
}

/// Live outcomes split by role.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct Classified<'a> {
    /// Outcomes that belong to no question.
    pub standalone: Vec<&'a Outcome>,
    /// Questions with at least one live member among the classified outcomes.
    pub questions: Vec<QuestionGroup<'a>>,
}

/// How many live outcomes each role holds. Every live outcome occupies one deployer slot,
/// and question outcomes include the protocol-created fallback.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct RoleCounts {
    /// Standalone outcomes.
    pub standalone: usize,
    /// Outcomes belonging to a question, fallbacks included.
    pub question: usize,
}

impl Classified<'_> {
    /// Counts outcomes by role.
    #[must_use]
    pub fn role_counts(&self) -> RoleCounts {
        RoleCounts {
            standalone: self.standalone.len(),
            question: self.questions.iter().map(|group| group.members.len()).sum(),
        }
    }
}

/// Splits `outcomes` into standalones and question groups.
///
/// An outcome is a question member when it is a question's fallback or one of its named
/// outcomes. Each live outcome is counted once: duplicate ids collapse, and an outcome
/// claimed by two questions stays with the first. Questions none of whose outcomes are in `outcomes` are omitted, so passing one
/// venue's outcomes yields that venue's questions only.
pub fn classify<'a>(
    outcomes: impl IntoIterator<Item = &'a Outcome>,
    questions: &'a [Question],
) -> Classified<'a> {
    let by_id: BTreeMap<u64, &Outcome> = outcomes.into_iter().map(|o| (o.outcome, o)).collect();
    let mut grouped = BTreeSet::new();
    let mut groups = Vec::new();
    for question in questions {
        // `insert` doubles as the dedup: an id listed twice, or claimed by an earlier
        // question, occupies one deployer slot and is counted once.
        let members: Vec<&Outcome> = question
            .fallback_outcome
            .iter()
            .chain(&question.named_outcomes)
            .filter_map(|id| by_id.get(id).copied())
            .filter(|outcome| grouped.insert(outcome.outcome))
            .collect();
        if members.is_empty() {
            continue;
        }
        groups.push(QuestionGroup { question, members });
    }
    let standalone = by_id
        .into_values()
        .filter(|outcome| !grouped.contains(&outcome.outcome))
        .collect();
    Classified {
        standalone,
        questions: groups,
    }
}

impl OutcomeMeta {
    /// The live outcomes registered under `venue`.
    #[must_use]
    pub fn venue_outcomes(&self, venue: &str) -> Vec<&Outcome> {
        self.outcomes
            .iter()
            .filter(|outcome| outcome.venue.as_deref() == Some(venue))
            .collect()
    }

    /// One venue's live outcomes, classified.
    #[must_use]
    pub fn classify_venue(&self, venue: &str) -> Classified<'_> {
        classify(self.venue_outcomes(venue), &self.questions)
    }

    /// The deployer entry holding `venue`.
    #[must_use]
    pub fn deployer_of_venue(&self, venue: &str) -> Option<&crate::DeployerEntry> {
        self.deployers
            .as_ref()?
            .iter()
            .find(|entry| entry.venue == venue)
    }
}

impl crate::DeployerEntry {
    /// The operation names `user` may send for this deployer, as published in
    /// `subDeployers` (for example `settleQuestion`, which authorises `settleQuestion2`).
    /// Address comparison ignores case.
    #[must_use]
    pub fn permissions_of(&self, user: &str) -> BTreeSet<&str> {
        self.sub_deployers
            .iter()
            .flatten()
            .filter(|(_, users)| users.iter().any(|u| u.eq_ignore_ascii_case(user)))
            .map(|(variant, _)| variant.as_str())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DeployerEntry;

    fn outcome(id: u64, venue: &str) -> Outcome {
        Outcome {
            outcome: id,
            name: String::new(),
            description: String::new(),
            side_specs: vec![],
            quote_token: None,
            venue: Some(venue.into()),
            deployer_fee_scale: None,
        }
    }

    fn meta() -> OutcomeMeta {
        OutcomeMeta {
            outcomes: vec![
                outcome(1, "out"),
                outcome(2, "out"),
                outcome(3, "out"),
                outcome(4, "out"),
                outcome(9, "zzz"),
                outcome(10, "zzz"),
            ],
            questions: vec![
                Question {
                    question: 7,
                    name: String::new(),
                    description: String::new(),
                    fallback_outcome: Some(4),
                    named_outcomes: vec![2, 3, 99],
                    settled_named_outcomes: vec![99],
                },
                Question {
                    question: 8,
                    name: String::new(),
                    description: String::new(),
                    fallback_outcome: Some(10),
                    named_outcomes: vec![9],
                    settled_named_outcomes: vec![],
                },
            ],
            deployers: Some(vec![DeployerEntry {
                deployer: "0xabc".into(),
                venue: "out".into(),
                sub_deployers: Some(vec![
                    ("settleQuestion".into(), vec!["0xAAA".into()]),
                    ("settleOutcome".into(), vec!["0xbbb".into()]),
                ]),
            }]),
            fee_scale: None,
        }
    }

    #[test]
    fn venue_classification_orders_fallback_first_and_skips_foreign_questions() {
        let meta = meta();
        let classified = meta.classify_venue("out");
        assert_eq!(
            classified
                .standalone
                .iter()
                .map(|o| o.outcome)
                .collect::<Vec<_>>(),
            vec![1]
        );
        assert_eq!(classified.questions.len(), 1);
        let group = &classified.questions[0];
        assert_eq!(group.question.question, 7);
        assert_eq!(
            group.members.iter().map(|o| o.outcome).collect::<Vec<_>>(),
            vec![4, 2, 3]
        );
        assert_eq!(
            classified.role_counts(),
            RoleCounts {
                standalone: 1,
                question: 3
            }
        );
    }

    #[test]
    fn permissions_match_addresses_case_insensitively() {
        let meta = meta();
        let entry = meta.deployer_of_venue("out").unwrap();
        assert_eq!(
            entry
                .permissions_of("0xaaa")
                .into_iter()
                .collect::<Vec<_>>(),
            vec!["settleQuestion"]
        );
        assert!(entry.permissions_of("0xccc").is_empty());
        assert!(meta.deployer_of_venue("nope").is_none());
    }

    #[test]
    fn duplicate_ids_occupy_one_slot() {
        let mut meta = meta();
        meta.outcomes.push(outcome(2, "out"));
        meta.questions[0].named_outcomes = vec![2, 3, 3];
        meta.questions.push(Question {
            question: 11,
            name: String::new(),
            description: String::new(),
            fallback_outcome: None,
            named_outcomes: vec![3],
            settled_named_outcomes: vec![],
        });
        let classified = meta.classify_venue("out");
        assert_eq!(
            classified.questions.len(),
            1,
            "a question with only claimed ids drops"
        );
        assert_eq!(
            classified.questions[0]
                .members
                .iter()
                .map(|o| o.outcome)
                .collect::<Vec<_>>(),
            vec![4, 2, 3]
        );
        assert_eq!(
            classified.role_counts(),
            RoleCounts {
                standalone: 1,
                question: 3
            }
        );
    }

    #[test]
    fn a_question_split_across_venues_keeps_each_venue_to_its_own_outcomes() {
        let mut meta = meta();
        meta.questions[1].fallback_outcome = Some(1);
        let out = meta.classify_venue("out");
        assert!(
            out.standalone.is_empty(),
            "outcome 1 is now the fallback of question 8"
        );
        let split = out
            .questions
            .iter()
            .find(|g| g.question.question == 8)
            .unwrap();
        assert_eq!(
            split.members.iter().map(|o| o.outcome).collect::<Vec<_>>(),
            vec![1]
        );
        let zzz = meta.classify_venue("zzz");
        assert_eq!(
            zzz.standalone.iter().map(|o| o.outcome).collect::<Vec<_>>(),
            vec![10]
        );
        assert_eq!(
            zzz.questions[0]
                .members
                .iter()
                .map(|o| o.outcome)
                .collect::<Vec<_>>(),
            vec![9]
        );
    }
}
