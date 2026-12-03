//! Hyperliquid HIP-4 trading actions, ready for a signer.
//!
//! This crate builds and checks the actions an agent key signs for a trader: the wire
//! decimals they carry and the price text that goes into them. It holds no key, opens no
//! socket and makes no nonce; the hashes it hands on are computed by
//! `outcome-hip4-signing`.
//!
//! # Wire form
//!
//! Field declaration order is wire order: the `MessagePack` the exchange hashes follows the
//! order fields are written in, so reordering a field is a breaking wire change. Prices
//! and sizes are decimal strings in canonical form ([`WirePrice`], [`WireSize`]), never
//! floats: the exchange strips trailing zeros before hashing, so `"0.50"` would sign a
//! different action than the one the exchange checks.
//!
//! # Price text
//!
//! [`format_outcome_price`] turns price text into wire form by the rule of hip4 `1.4.0`'s
//! `formatOutcomePrice`: five decimals below 1, five significant digits at 1 or above,
//! rounded half-up, trailing zeros dropped by [`strip_zeros`].

mod decimal;
mod error;
mod price;

pub use decimal::{WirePrice, WireSize};
pub use error::Error;
pub use price::{format_outcome_price, strip_zeros};
