//! The order action's `builder`: `{b, f, s?}`, with up to five sub-builders `{b, s}`.
//!
//! The rules are hip4 `1.4.0`'s `toWireSubBuilders`: at most five sub-builders, each share
//! above zero, shares in units of 0.001% of the builder fee summing to at most 100%. The
//! top builder keeps the remainder. An empty list means no `s` key at all.

use alloy_primitives::{Address, address};
use outcome_hip::signing::{Chain, LowerAddress};
use serde::Serialize;

use crate::actions::Error;

/// Outcome's mainnet builder address for HIP-4 orders.
pub const MAINNET_OUTCOME_BUILDER: Address = address!("ab5dbc057628bc18523c4cdfc0e1e2ebdbecb704");
/// Outcome's testnet builder address for HIP-4 orders.
pub const TESTNET_OUTCOME_BUILDER: Address = address!("6967d7acd1ec5f210e9590666498e0cc5d13a843");
/// SDK attribution address on mainnet and testnet.
pub const OUTCOME_SUB_BUILDER: Address = address!("51feebc79641338fd7250eb1c7dec610c99a46df");
/// SDK share in thousandths of one percent of the builder fee.
pub const OUTCOME_SUB_BUILDER_SHARE: u32 = 1;
/// Default builder fee in tenths of a basis point.
pub const DEFAULT_BUILDER_FEE: u32 = 0;

/// Outcome's primary builder for the selected network.
#[must_use]
pub const fn outcome_builder_address(chain: Chain) -> Address {
    match chain {
        Chain::Mainnet => MAINNET_OUTCOME_BUILDER,
        Chain::Testnet => TESTNET_OUTCOME_BUILDER,
    }
}

/// The most sub-builders one builder may carry.
pub const MAX_SUB_BUILDERS: usize = 5;

/// Sub-builder share units equal to 100% of the builder fee (one unit is 0.001%).
pub const SUB_BUILDER_SHARE_TOTAL: u32 = 100_000;

/// One sub-builder: an address and its share of the builder fee. Wire form `{b, s}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SubBuilder {
    b: LowerAddress,
    s: u32,
}

impl SubBuilder {
    /// A sub-builder taking `share` units (0.001% each) of the builder fee.
    ///
    /// # Errors
    ///
    /// [`Error::SubBuilders`] if `share` is zero.
    pub fn new(address: Address, share: u32) -> Result<Self, Error> {
        if share == 0 {
            return Err(zero_share());
        }
        Ok(Self {
            b: LowerAddress(address),
            s: share,
        })
    }

    /// The sub-builder's address.
    #[must_use]
    pub fn address(&self) -> Address {
        self.b.0
    }

    /// The share, in units of 0.001% of the builder fee.
    #[must_use]
    pub fn share(&self) -> u32 {
        self.s
    }
}

/// The builder that takes a fee on an order action. Wire form `{b, f, s?}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Builder {
    b: LowerAddress,
    f: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    s: Option<Vec<SubBuilder>>,
}

impl Builder {
    /// A builder taking `fee` (tenths of a basis point) with the given sub-builders.
    ///
    /// An empty `sub_builders` leaves `s` out of the wire, as hip4 does.
    ///
    /// # Errors
    ///
    /// [`Error::SubBuilders`] for more than [`MAX_SUB_BUILDERS`] sub-builders, or shares
    /// sharing an address with another entry or the primary builder, or summing to more than [`SUB_BUILDER_SHARE_TOTAL`].
    pub fn new(address: Address, fee: u32, sub_builders: Vec<SubBuilder>) -> Result<Self, Error> {
        check_sub_builders(address, &sub_builders)?;
        Ok(Self {
            b: LowerAddress(address),
            f: fee,
            s: (!sub_builders.is_empty()).then_some(sub_builders),
        })
    }

    /// The builder's address.
    #[must_use]
    pub fn address(&self) -> Address {
        self.b.0
    }

    /// The fee, in tenths of a basis point.
    #[must_use]
    pub fn fee(&self) -> u32 {
        self.f
    }

    /// The sub-builders; empty when the wire carries no `s`.
    #[must_use]
    pub fn sub_builders(&self) -> &[SubBuilder] {
        self.s.as_deref().unwrap_or_default()
    }
}

/// The list rules. Each share is already above zero (checked by [`SubBuilder::new`]).
fn check_sub_builders(builder: Address, subs: &[SubBuilder]) -> Result<(), Error> {
    if subs.len() > MAX_SUB_BUILDERS {
        return Err(Error::SubBuilders(format!(
            "at most {MAX_SUB_BUILDERS} sub-builders, got {}",
            subs.len()
        )));
    }
    if subs.iter().any(|sub| sub.s == 0) {
        return Err(zero_share());
    }
    // Summed in u64: five u32 shares can overflow u32, and overflow checks would panic.
    let total: u64 = subs.iter().map(|sub| u64::from(sub.s)).sum();
    if total > u64::from(SUB_BUILDER_SHARE_TOTAL) {
        return Err(Error::SubBuilders(format!(
            "sub-builder shares must not exceed {SUB_BUILDER_SHARE_TOTAL} (100%) in total, got {total}"
        )));
    }
    for (i, sub) in subs.iter().enumerate() {
        if sub.address() == builder || subs[..i].iter().any(|prior| prior.b == sub.b) {
            return Err(Error::SubBuilders(
                "builder addresses must be distinct".into(),
            ));
        }
    }
    Ok(())
}

fn zero_share() -> Error {
    Error::SubBuilders("a sub-builder share must be above zero".to_owned())
}
