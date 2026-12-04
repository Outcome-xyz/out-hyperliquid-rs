//! What the signer's parity tests share: reading the fields of a vector.

use alloy_primitives::{Address, B256};
use outcome_hyperliquid::signing::{Chain, Signature};
use serde_json::Value;

/// Throwaway keys: `0x11…11` signs the approvals, `0x22…22` is the agent. Never fund these.
pub const USER_KEY: [u8; 32] = [0x11; 32];
pub const AGENT_KEY: [u8; 32] = [0x22; 32];

pub fn chain(vector: &Value) -> Chain {
    if vector["isMainnet"].as_bool().unwrap() {
        Chain::Mainnet
    } else {
        Chain::Testnet
    }
}

pub fn str_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} is a string"))
}

pub fn u64_of(value: &Value, key: &str) -> u64 {
    value[key]
        .as_u64()
        .unwrap_or_else(|| panic!("{key} is an integer"))
}

pub fn address(value: &Value, key: &str) -> Address {
    str_of(value, key).parse().unwrap()
}

pub fn b256(value: &Value, key: &str) -> B256 {
    str_of(value, key).parse().unwrap()
}

pub fn signature(value: &Value) -> Signature {
    let sig = &value["signature"];
    Signature {
        r: str_of(sig, "r").to_owned(),
        s: str_of(sig, "s").to_owned(),
        v: u8::try_from(u64_of(sig, "v")).unwrap(),
    }
}
