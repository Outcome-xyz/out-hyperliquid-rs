//! Hyperliquid HIP-4 deployer actions.
//!
//! Pure wire types and builders: every constructor returns the exact value that gets
//! `MessagePack`-encoded and hashed, with its fields already in the order the exchange
//! expects. Nothing here touches the network, and nothing here holds a key — pass the
//! result to [`outcome_hyperliquid::signing`] to get a digest.
//!
//! # The envelope
//!
//! Deploy and settle actions are `{"type":"outcomeDeploy","venue":…,"operation":{…}}`, with
//! the venue at the top level and exactly one operation variant underneath.
//! [`DeployerActivation`] is the exception and carries neither wrapper. This is confirmed
//! against the published HIP-4 deployer actions reference; two other shapes are in
//! circulation and both are wrong:
//!
//! - `{"type":"spotDeploy","outcome":{…}}` — superseded, no longer parsed by the exchange.
//! - `{"type":"outcomeDeploy","<variant>":{…}}` — omits the venue and the wrapper.
//!
//! # Two rules, both learned expensively
//!
//! 1. **Addresses reach the wire lowercase.** An address field parsed as bytes is lowercased
//!    across the network, so a checksummed one recovers a different signer — and the error
//!    names the outer signer, which is not what is wrong. Every address here is a
//!    [`LowerAddress`](outcome_hyperliquid::signing::LowerAddress), which has no other rendering.
//! 2. **Decimals carry no sign, no exponent and no trailing zeros.** [`Decimal`] has a
//!    validating constructor and no other way in.
//!
//! # Field order is wire order
//!
//! Reordering a field of any serialised type in this crate is a breaking protocol change,
//! because the signature covers the `MessagePack` encoding and `rmp_serde` emits fields in
//! declaration order. `tests/parity.rs` pins every action against vectors from the
//! Hyperliquid Python SDK.
//!
//! # Example
//!
//! ```
//! use outcome_hip4::deployer::{Decimal, OutcomeDeploy, Venue, fee_scale};
//! use outcome_hyperliquid::signing::{Chain, Context, l1_action_digest};
//!
//! let action = OutcomeDeploy::register_standalone_outcome(
//!     Venue::new("zzz")?,
//!     "binaryPrice4",
//!     [
//!         ("perp".to_owned(), "BTC".to_owned()),
//!         ("threshold".to_owned(), "50000".to_owned()),
//!     ],
//!     fee_scale("0")?,
//! )?;
//!
//! // The digest an agent wallet signs.
//! let digest = l1_action_digest(
//!     &action,
//!     Context::new(1_755_530_000_000),
//!     Chain::Testnet,
//! )?;
//! # assert_eq!(Decimal::zero().as_str(), "0");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod action;
mod decimal;
mod error;
mod settlement;
mod venue;

pub use action::{
    ActivateDeployerTag, DeployerActivation, EmptyDetails, FEE_SCALE_MAX, FEE_SCALE_MIN,
    MAX_QUESTION_OUTCOMES, Operation, OutcomeDeploy, OutcomeDeployTag, OutcomeSettlement,
    OutcomeVenue, RegisterAndAssociateNamedOutcome, RegisterQuestion, SettleQuestion,
    SettleableOutcome, SubDeployerEntry, SubDeployerVariant, TemplateInstance, fee_scale,
    settle_fraction,
};
pub use decimal::Decimal;
pub use error::Error;
pub use settlement::{QuestionToSettle, settle_question};
pub use venue::{VENUE_NAME_MAX, VENUE_NAME_MIN, Venue};
