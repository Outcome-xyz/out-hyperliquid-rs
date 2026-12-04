//! Public reads and signed deployer requests for Hyperliquid.
//! HTTP clients are synchronous; the `async` feature adds Tokio-compatible ones.
//! The optional WebSocket client runs on Tokio.
pub use outcome_hip4_core::{events, read};
mod exchange;
pub mod network;
#[cfg(feature = "async")]
mod nonblocking;
pub mod trading;
pub use exchange::{
    DeployAcceptance, ExchangeClient, ExchangeError, SignerError, deploy_acceptance, may_send,
};
#[cfg(feature = "async")]
pub use nonblocking::AsyncExchangeClient;
#[cfg(feature = "ws")]
pub mod chart;
#[cfg(feature = "ws")]
pub mod ws;
