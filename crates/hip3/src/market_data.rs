//! Read a single DEX through the shared info transport.
use crate::{
    registry::{self, Dex, Instrument, Metadata},
    signing::Chain,
};
use outcome_hip::info::{Error, InfoClient};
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
    let dexs = perp_dexs(&info)?;
    instruments_with_registry(&info, chain, dex, &dexs)
}

/// Fetch one DEX registry snapshot for reuse across metadata reads.
/// # Errors
/// Returns transport or decode errors.
pub fn perp_dexs(info: &InfoClient) -> Result<Vec<Option<Dex>>, Error> {
    info.read(&json!({"type":"perpDexs"}), dex_list)
}

/// Fetch metadata using an existing client and a registry from the same network.
/// # Errors
/// Returns transport, decode or registry errors.
pub fn instruments_with_registry(
    info: &InfoClient,
    chain: Chain,
    dex: &str,
    dexs: &[Option<Dex>],
) -> Result<Vec<Instrument>, Error> {
    info.read(&json!({"type":"meta","dex":dex}), |v| {
        resolve(chain, dex, dexs, v)
    })
}

/// Async version of [`instruments`] for Tokio applications.
/// # Errors
/// Returns transport, decoding or registry errors.
#[cfg(feature = "async")]
pub async fn instruments_async(chain: Chain, dex: &str) -> Result<Vec<Instrument>, Error> {
    let info = outcome_hip::info::AsyncInfoClient::new(crate::network::info_url(chain))?;
    let dexs = perp_dexs_async(&info).await?;
    instruments_with_registry_async(&info, chain, dex, &dexs).await
}

/// Fetch one DEX registry snapshot for reuse across metadata reads.
/// # Errors
/// Returns transport or decode errors.
#[cfg(feature = "async")]
pub async fn perp_dexs_async(
    info: &outcome_hip::info::AsyncInfoClient,
) -> Result<Vec<Option<Dex>>, Error> {
    info.read(&json!({"type":"perpDexs"}), dex_list).await
}

/// Fetch metadata using an existing client and a registry from the same network.
/// # Errors
/// Returns transport, decode or registry errors.
#[cfg(feature = "async")]
pub async fn instruments_with_registry_async(
    info: &outcome_hip::info::AsyncInfoClient,
    chain: Chain,
    dex: &str,
    dexs: &[Option<Dex>],
) -> Result<Vec<Instrument>, Error> {
    info.read(&json!({"type":"meta","dex":dex}), |v| {
        resolve(chain, dex, dexs, v)
    })
    .await
}
