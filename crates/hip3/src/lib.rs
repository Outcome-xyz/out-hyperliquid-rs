//! Read-only discovery and market data for builder-deployed perpetuals.
//!
//! With default features, call `market_data::instruments` with a network and DEX
//! name, then use the returned qualified coin with `info::InfoClient` for its book
//! or recent trades. Enable `async` for async reads or `ws` for market streams.
//! [`registry::instruments`] resolves saved metadata offline.
pub use outcome_hip::{network, signing};
#[cfg(feature = "http")]
pub mod market_data;
pub mod registry;
#[cfg(feature = "http")]
pub use outcome_hip::info;
#[cfg(feature = "ws")]
pub mod ws;
#[cfg(feature = "local-signer")]
pub use outcome_hip::signer;
