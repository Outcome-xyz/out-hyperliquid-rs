//! Settling a whole question.

use crate::deployer::{
    Decimal, Error, Operation, OutcomeDeploy, OutcomeSettlement, SettleQuestion, SettleableOutcome,
    Venue,
};

/// A live question, as settlement needs to see it.
#[derive(Debug, Clone)]
pub struct QuestionToSettle {
    /// The question index.
    pub question: u64,
    /// The question's own name.
    pub name: String,
    /// The question's own description.
    pub description: String,
    /// Every named outcome of the question.
    pub named_outcomes: Vec<u64>,
    /// Those already settled, which must be skipped.
    pub settled_named_outcomes: Vec<u64>,
}

impl QuestionToSettle {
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

/// Settles every unsettled named outcome of a question in one action: `winner` at fraction
/// `1`, the rest at `0`.
///
/// Already-settled outcomes are skipped, so this is safe to re-raise after a partial
/// settlement — which is the point, since a question settles as a single action and a
/// retry must not re-settle what already landed.
///
/// `live` supplies the name, description and side names each settlement has to echo back
/// verbatim; it may contain entries for outcomes that are already settled.
///
/// # Errors
///
/// - [`Error::WinnerNotUnsettled`] if `winner` is not among the unsettled outcomes, which
///   includes the case where it has already been settled.
/// - [`Error::MissingOutcomeMetadata`] if `live` lacks an entry for any unsettled outcome.
/// - [`Error::SideCount`] if any outcome does not have exactly two sides.
pub fn settle_question(
    venue: Venue,
    question: &QuestionToSettle,
    live: &[SettleableOutcome],
    winner: u64,
) -> Result<OutcomeDeploy, Error> {
    let remaining = question.unsettled();
    if !remaining.contains(&winner) {
        return Err(Error::WinnerNotUnsettled {
            winner,
            unsettled: remaining,
        });
    }

    let missing: Vec<u64> = remaining
        .iter()
        .copied()
        .filter(|id| !live.iter().any(|outcome| outcome.outcome == *id))
        .collect();
    if !missing.is_empty() {
        return Err(Error::MissingOutcomeMetadata { outcomes: missing });
    }

    let mut settlements = Vec::with_capacity(remaining.len());
    for id in remaining {
        let outcome = live
            .iter()
            .find(|outcome| outcome.outcome == id)
            .ok_or(Error::MissingOutcomeMetadata { outcomes: vec![id] })?;
        let fraction = if id == winner {
            Decimal::one()
        } else {
            Decimal::zero()
        };
        settlements.push(OutcomeSettlement::new(outcome, fraction)?);
    }

    let batch = SettleQuestion {
        question: question.question,
        outcome_settlements: settlements,
        name_and_description: [question.name.clone(), question.description.clone()],
    };
    batch.validate()?;
    Ok(OutcomeDeploy::new(venue, Operation::SettleQuestion2(batch)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outcome(id: u64) -> SettleableOutcome {
        SettleableOutcome {
            outcome: id,
            name: format!("o{id}"),
            description: "d".to_owned(),
            side_names: vec!["Yes".to_owned(), "No".to_owned()],
        }
    }

    fn question() -> QuestionToSettle {
        QuestionToSettle {
            question: 182,
            name: "q".to_owned(),
            description: "d".to_owned(),
            named_outcomes: vec![7003, 7004, 7005],
            settled_named_outcomes: vec![],
        }
    }

    fn venue() -> Venue {
        Venue::new("zzz").unwrap()
    }

    #[test]
    fn already_settled_outcomes_are_skipped() {
        let mut q = question();
        q.settled_named_outcomes = vec![7003];
        let live = [outcome(7003), outcome(7004), outcome(7005)];
        let action = settle_question(venue(), &q, &live, 7004).unwrap();
        let Operation::SettleQuestion2(settle) = action.operation else {
            panic!("expected settleQuestion2");
        };
        let ids: Vec<u64> = settle
            .outcome_settlements
            .iter()
            .map(|s| s.outcome)
            .collect();
        assert_eq!(ids, vec![7004, 7005]);
    }

    #[test]
    fn the_winner_pays_one_and_everyone_else_zero() {
        let live = [outcome(7003), outcome(7004), outcome(7005)];
        let action = settle_question(venue(), &question(), &live, 7004).unwrap();
        let Operation::SettleQuestion2(settle) = action.operation else {
            panic!("expected settleQuestion2");
        };
        for settlement in &settle.outcome_settlements {
            let expected = if settlement.outcome == 7004 { "1" } else { "0" };
            assert_eq!(settlement.settle_fraction.as_str(), expected);
        }
    }

    #[test]
    fn an_already_settled_winner_is_refused() {
        let mut q = question();
        q.settled_named_outcomes = vec![7004];
        let live = [outcome(7003), outcome(7004), outcome(7005)];
        assert!(matches!(
            settle_question(venue(), &q, &live, 7004),
            Err(Error::WinnerNotUnsettled { .. })
        ));
    }

    #[test]
    fn missing_metadata_is_refused_before_building() {
        let live = [outcome(7003), outcome(7004)];
        assert!(matches!(
            settle_question(venue(), &question(), &live, 7004),
            Err(Error::MissingOutcomeMetadata { .. })
        ));
    }

    #[test]
    fn a_one_sided_outcome_is_refused() {
        let mut odd = outcome(7004);
        odd.side_names = vec!["Only".to_owned()];
        let live = [outcome(7003), odd, outcome(7005)];
        assert!(matches!(
            settle_question(venue(), &question(), &live, 7004),
            Err(Error::SideCount { .. })
        ));
    }
}
