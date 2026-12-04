//! Resolve qualified coin names to stable positions in the exchange's DEX registries.
use serde::Deserialize;

use crate::signing::Chain;

/// Entry in the ordered `perpDexs` response. The default DEX occupies the null slot.
#[derive(Debug, Deserialize)]
pub struct Dex {
    /// Published builder DEX name.
    pub name: String,
}

/// One DEX's universe in its original exchange order.
#[derive(Debug, Deserialize)]
pub struct Metadata {
    universe: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Asset {
    name: String,
    sz_decimals: u8,
    #[serde(default)]
    is_delisted: bool,
}

/// Identity and precision of a live perpetual in a particular network snapshot.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Instrument {
    /// Network that supplied the snapshot.
    pub chain: Chain,
    /// DEX name (empty for the default perp DEX).
    pub dex: String,
    /// Position in the perp DEX registry.
    pub dex_index: u32,
    /// Original position in the DEX universe, counting delisted entries.
    pub index: u32,
    /// Exchange asset ID for orders and cancellations.
    pub asset_id: u32,
    /// Exact coin identifier for info and WebSocket requests.
    pub coin: String,
    /// Exchange-published size precision.
    pub sz_decimals: u8,
}

/// Resolve a DEX without losing registry positions when filtering delisted assets.
///
/// # Examples
///
/// Resolve a saved `perpDexs` response and the corresponding DEX metadata.
/// A delisted market still occupies its original asset index.
///
/// ```
/// use outcome_hip3::{registry::{Dex, Metadata, instruments}, signing::Chain};
///
/// let dexs: Vec<Option<Dex>> = serde_json::from_str(r#"[null, {"name":"xyz"}]"#)?;
/// let meta: Metadata = serde_json::from_str(r#"{"universe":[
///     {"name":"xyz:OLD","szDecimals":2,"isDelisted":true},
///     {"name":"xyz:ABC","szDecimals":3}
/// ]}"#)?;
/// let markets = instruments(Chain::Testnet, "xyz", &dexs, &meta)?;
/// assert_eq!(markets.len(), 1);
/// assert_eq!(markets[0].coin, "xyz:ABC");
/// assert_eq!(markets[0].asset_id, 110_001);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// # Errors
/// Returns an error for an unknown DEX, inconsistent registry, or unrepresentable asset ID.
pub fn instruments(
    chain: Chain,
    dex: &str,
    dexs: &[Option<Dex>],
    meta: &Metadata,
) -> Result<Vec<Instrument>, RegistryError> {
    if !matches!(dexs.first(), Some(None)) {
        return Err(RegistryError::InvalidRegistry);
    }
    let mut matches = dexs.iter().enumerate().filter(|(_, entry)| match entry {
        Some(entry) => !dex.is_empty() && entry.name == dex,
        None => dex.is_empty(),
    });
    let (slot, _) = matches.next().ok_or(RegistryError::UnknownDex)?;
    if matches.next().is_some() {
        return Err(RegistryError::InvalidRegistry);
    }
    let dex_index = u32::try_from(slot).map_err(|_| RegistryError::InvalidRegistry)?;
    let base = if dex_index == 0 {
        0
    } else {
        dex_index
            .checked_mul(10_000)
            .and_then(|i| i.checked_add(100_000))
            .ok_or(RegistryError::InvalidRegistry)?
    };
    let mut instruments = Vec::new();
    for (index, asset) in meta.universe.iter().enumerate() {
        let index = u32::try_from(index).map_err(|_| RegistryError::InvalidRegistry)?;
        let name_matches = match asset.name.split_once(':') {
            Some((prefix, coin)) => !dex.is_empty() && prefix == dex && !coin.is_empty(),
            None => dex.is_empty() && !asset.name.is_empty(),
        };
        if !name_matches || index >= 10_000 {
            return Err(RegistryError::InvalidRegistry);
        }
        if asset.is_delisted {
            continue;
        }
        instruments.push(Instrument {
            chain,
            dex: dex.to_owned(),
            dex_index,
            index,
            asset_id: base
                .checked_add(index)
                .ok_or(RegistryError::InvalidRegistry)?,
            coin: asset.name.clone(),
            sz_decimals: asset.sz_decimals,
        });
    }
    Ok(instruments)
}

/// Failure to identify an instrument from exchange metadata.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RegistryError {
    /// No registry entry for the requested DEX.
    #[error("unknown perp DEX")]
    UnknownDex,
    /// The DEX list and its market metadata disagree.
    #[error("inconsistent perp DEX registry or asset identity")]
    InvalidRegistry,
}
