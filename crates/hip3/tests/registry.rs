//! Registry identity across DEXes, delistings and networks.
use outcome_hip3::{
    registry::{Metadata, RegistryError, instruments},
    signing::Chain,
};
use serde_json::{from_value, json};

#[test]
fn original_indices_and_network_survive_filtering() {
    let dexs = from_value::<Vec<_>>(json!([null,{"name":"xyz"}])).unwrap();
    let meta: Metadata = from_value(json!({"universe": [
        {"name": "xyz:OLD", "szDecimals": 2, "isDelisted": true},
        {"name": "xyz:ONE", "szDecimals": 3}
    ]}))
    .unwrap();
    let live = instruments(Chain::Testnet, "xyz", &dexs, &meta).unwrap();
    assert_eq!(live.len(), 1);
    let market = &live[0];
    assert_eq!(
        (
            market.dex_index,
            market.index,
            market.asset_id,
            market.sz_decimals
        ),
        (1, 1, 110_001, 3)
    );
    assert_eq!(market.chain, Chain::Testnet);
    assert_eq!(market.coin, "xyz:ONE");
    assert_eq!(
        instruments(Chain::Mainnet, "", &dexs, &meta),
        Err(RegistryError::InvalidRegistry)
    );
    assert_eq!(
        instruments(Chain::Mainnet, "other", &dexs, &meta),
        Err(RegistryError::UnknownDex)
    );
    let empty = from_value(json!({"universe": []})).unwrap();
    assert!(
        instruments(Chain::Testnet, "xyz", &dexs, &empty)
            .unwrap()
            .is_empty()
    );
    let duplicate = from_value::<Vec<_>>(json!([null, {"name":"xyz"}, {"name":"xyz"}])).unwrap();
    assert_eq!(
        instruments(Chain::Testnet, "xyz", &duplicate, &empty),
        Err(RegistryError::InvalidRegistry)
    );
    let native = from_value(json!({"universe":[{"name":"BTC","szDecimals":5}]})).unwrap();
    assert_eq!(
        instruments(Chain::Mainnet, "", &dexs, &native).unwrap()[0].asset_id,
        0
    );
}
