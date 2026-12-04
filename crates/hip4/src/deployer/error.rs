//! Everything that can be refused before an action is signed.

/// A deployer action that could not be built.
///
/// All of these are caught locally: the point is to fail before a signature exists, since a
/// malformed action that reaches the exchange reports as a signature recovered to the wrong
/// address, which names the outer signer and not what is actually wrong.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A decimal was not a plain unsigned decimal.
    #[error("{what} must be a plain unsigned decimal with no sign or exponent, got {value:?}")]
    Decimal {
        /// The field being validated.
        what: &'static str,
        /// What the caller supplied.
        value: String,
    },

    /// A decimal was outside its permitted range.
    #[error("{what} must be between {low} and {high}, got {value:?}")]
    DecimalRange {
        /// The field being validated.
        what: &'static str,
        /// What the caller supplied.
        value: String,
        /// Inclusive lower bound.
        low: f64,
        /// Inclusive upper bound.
        high: f64,
    },

    /// A venue name was empty, wrongly shaped, or reserved.
    #[error("venue {value:?} is invalid: {problem}")]
    VenueName {
        /// What the caller supplied.
        value: String,
        /// Why it was refused.
        problem: &'static str,
    },

    /// A template instance carried no id.
    #[error("a template id is required")]
    TemplateId,

    /// A question carried no named outcomes, or too many.
    #[error(
        "a question takes 1 to {max} named outcomes, got {found}",
        max = crate::deployer::MAX_QUESTION_OUTCOMES
    )]
    QuestionOutcomeCount {
        /// How many were supplied.
        found: usize,
    },

    /// Settlement needs exactly two sides.
    #[error("outcome {outcome} has {found} sides, settlement needs exactly two")]
    SideCount {
        /// The outcome index.
        outcome: u64,
        /// How many sides it actually has.
        found: usize,
    },

    /// A question settlement repeats an outcome.
    #[error("duplicate settlement for outcome {outcome}")]
    DuplicateSettlement {
        /// Repeated outcome ID.
        outcome: u64,
    },

    /// A question outcome must pay exactly zero or one.
    #[error("question outcome {outcome} requires a binary settlement fraction")]
    NonBinarySettlement {
        /// Outcome with the invalid fraction.
        outcome: u64,
    },

    /// Exactly one outcome in the settlement batch must win.
    #[error("expected one winning outcome, found {winners}")]
    SettlementWinnerCount {
        /// Number of winning outcomes supplied.
        winners: usize,
    },

    /// The nominated winner is not awaiting settlement.
    #[error("winner {winner} is not one of the unsettled named outcomes: {unsettled:?}")]
    WinnerNotUnsettled {
        /// The nominated winner.
        winner: u64,
        /// The outcomes still awaiting settlement.
        unsettled: Vec<u64>,
    },

    /// Live metadata was missing for an outcome that has to be settled.
    #[error("no live metadata for named outcomes: {outcomes:?}")]
    MissingOutcomeMetadata {
        /// The outcomes with no metadata supplied.
        outcomes: Vec<u64>,
    },

    /// A template instance's keyword pairs are not sorted.
    ///
    /// Only reachable on an action read back from storage: the builders sort on
    /// construction. Sorting it here would change the bytes that were reviewed, so it is
    /// reported instead.
    #[error("keyword pairs of template {id:?} are not sorted")]
    KeywordsUnsorted {
        /// The template instance at fault.
        id: String,
    },

    /// A sub-deployer action carried no entries.
    #[error("at least one sub-deployer entry is required")]
    NoSubDeployerEntries,
}
