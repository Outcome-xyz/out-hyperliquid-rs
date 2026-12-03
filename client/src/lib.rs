//! Public reads and signed deployer requests for Hyperliquid.
//! HTTP clients are synchronous. The optional WebSocket client runs on Tokio.
pub use outcome_hip4_core::{events, read};
mod exchange;
pub mod trading;
pub use exchange::{ExchangeClient, ExchangeError};
#[cfg(feature = "ws")]
pub mod chart;
#[cfg(feature = "ws")]
pub mod ws;
