//! The one error type of this crate.

/// Everything that can go wrong while building or reading a trading action.
///
/// Values the caller passed in are carried back as text so the app can show what was
/// refused. No variant ever carries key material: this crate never sees a key.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A decimal string is not in the form required where it was given: a plain unsigned
    /// decimal for price text, the canonical wire form for wire prices and sizes.
    #[error("{what} is not a valid decimal: {value:?}")]
    Decimal {
        /// What the decimal was meant to be (`"price"`, `"size"`, `"outcome price"`).
        what: &'static str,
        /// The text as given.
        value: String,
    },
    /// A canonical decimal that cannot be an order price.
    #[error("price {value:?} refused: {reason}")]
    Price {
        /// The price as given.
        value: String,
        /// Why it was refused.
        reason: &'static str,
    },
    /// An asset id outside the HIP-4 outcome range.
    #[error("asset id {0} is not a HIP-4 outcome asset")]
    AssetId(u64),
    /// An outcome side index other than 0 or 1.
    #[error("outcome side index {0} is not 0 or 1")]
    SideIndex(u8),
    /// A sub-builder list the exchange would refuse.
    #[error("invalid sub-builders: {0}")]
    SubBuilders(String),
    /// An address that is not `0x` followed by 40 hex digits, or not in the required case.
    #[error("invalid address: {0:?}")]
    Address(String),
    /// A client order id that is not `0x` followed by 32 lowercase hex digits.
    #[error("invalid client order id: {0:?}")]
    Cloid(String),
    /// A builder fee rate the exchange would refuse.
    #[error("invalid max fee rate: {0:?}")]
    MaxFeeRate(String),
    /// A list that must hold at least one entry was empty.
    #[error("{0} must not be empty")]
    EmptyList(&'static str),
    /// An empty referral code for `setReferrer`.
    #[error("referrer code must not be empty")]
    EmptyReferrerCode,
    /// JSON that does not read as the wire form of a supported action.
    #[error("invalid action JSON: {0}")]
    Json(String),
    /// An action type this crate does not build or read.
    #[error("unsupported action: {0:?}")]
    UnsupportedAction(String),
    /// Encoding or hashing failed in the signing layer.
    #[error(transparent)]
    Signing(#[from] outcome_hip4_signing::Error),
}
