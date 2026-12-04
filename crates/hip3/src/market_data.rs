//! Read a single DEX through the shared info transport.
use crate::{
    registry::{self, Dex, Instrument, Metadata},
    signing::Chain,
};
use outcome_hyperliquid::info::{Error, InfoClient};
use serde_json::json;

fn dex_list(value: serde_json::Value) -> Result<Vec<Option<Dex>>, Error> {
    Ok(serde_json::from_value(value)?)
}

fn resolve(
    chain: Chain,
    dex: &str,
    dexs: &[Option<Dex>],
    value: serde_json::Value,
) -> Result<Vec<Instrument>, Error> {
    let metadata: Metadata = serde_json::from_value(value)?;
    registry::instruments(chain, dex, dexs, &metadata).map_err(|e| Error::Protocol(e.to_string()))
}

/// Read live instruments on one DEX using the official endpoint of the selected network.
/// Pass an empty name for the default perp DEX.
/// # Errors
/// Returns transport, decoding or registry errors.
pub fn instruments(chain: Chain, dex: &str) -> Result<Vec<Instrument>, Error> {
    let info = InfoClient::new(crate::network::info_url(chain))?;
    let dexs = info.read(&json!({"type":"perpDexs"}), dex_list)?;
    info.read(&json!({"type":"meta","dex":dex}), |v| {
        resolve(chain, dex, &dexs, v)
    })
}

/// Async version of [`instruments`] for Tokio applications.
/// # Errors
/// Returns transport, decoding or registry errors.
#[cfg(feature = "async")]
pub async fn instruments_async(chain: Chain, dex: &str) -> Result<Vec<Instrument>, Error> {
    let info = outcome_hyperliquid::info::AsyncInfoClient::new(crate::network::info_url(chain))?;
    let dexs = info.read(&json!({"type":"perpDexs"}), dex_list).await?;
    info.read(&json!({"type":"meta","dex":dex}), |v| {
        resolve(chain, dex, &dexs, v)
    })
    .await
}
