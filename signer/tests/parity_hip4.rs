//! Parity against **`@outcome.xyz/hip4` `1.4.0`**: the signatures hip4 posted.
//!
//! The vectors live with the trading crate (`trading/tests/parity/hip4/vectors/`, generated
//! offline from hip4's own adapter), whose parity test checks the action JSON, the action
//! hash and the digests. This test checks the half that needs a key: each agent action, read
//! through the strict reader and signed by this crate, gives hip4's hash and `r`, `s`, `v`;
//! each approval digest, signed with the user key, gives the signature hip4 posted.

use alloy_primitives::{Address, B256};
use outcome_hip4_signer::{address_of, sign_digest, sign_l1_action};
use outcome_hip4_signing::{Chain, Context, Signature, agent_digest};
use outcome_hip4_trading::AgentAction;
use serde_json::Value;

/// Throwaway keys: `0x11…11` signs the approvals, `0x22…22` is the agent. Never fund these.
const USER_KEY: [u8; 32] = [0x11; 32];
const AGENT_KEY: [u8; 32] = [0x22; 32];

fn l1_file() -> Value {
    serde_json::from_str(include_str!(
        "../../trading/tests/parity/hip4/vectors/l1-actions.json"
    ))
    .unwrap()
}

fn user_signed_file() -> Value {
    serde_json::from_str(include_str!(
        "../../trading/tests/parity/hip4/vectors/user-signed.json"
    ))
    .unwrap()
}

fn chain(vector: &Value) -> Chain {
    if vector["isMainnet"].as_bool().unwrap() {
        Chain::Mainnet
    } else {
        Chain::Testnet
    }
}

fn str_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} is a string"))
}

fn u64_of(value: &Value, key: &str) -> u64 {
    value[key]
        .as_u64()
        .unwrap_or_else(|| panic!("{key} is an integer"))
}

fn address(value: &Value, key: &str) -> Address {
    str_of(value, key).parse().unwrap()
}

fn b256(value: &Value, key: &str) -> B256 {
    str_of(value, key).parse().unwrap()
}

fn signature(value: &Value) -> Signature {
    let sig = &value["signature"];
    Signature {
        r: str_of(sig, "r").to_owned(),
        s: str_of(sig, "s").to_owned(),
        v: u8::try_from(u64_of(sig, "v")).unwrap(),
    }
}

#[test]
fn keys_match_the_files() {
    for file in [l1_file(), user_signed_file()] {
        let keys = &file["keys"];
        assert_eq!(b256(keys, "userPrivateKey").as_slice(), USER_KEY.as_slice());
        assert_eq!(
            b256(keys, "agentPrivateKey").as_slice(),
            AGENT_KEY.as_slice()
        );
        assert_eq!(address_of(&USER_KEY).unwrap(), address(keys, "userAddress"));
        assert_eq!(
            address_of(&AGENT_KEY).unwrap(),
            address(keys, "agentAddress")
        );
    }
}

#[test]
fn hip4_l1_signatures_match() {
    let file = l1_file();
    let vectors = file["vectors"].as_array().unwrap();
    assert!(!vectors.is_empty());
    let agent = address_of(&AGENT_KEY).unwrap();
    for vector in vectors {
        let name = str_of(vector, "name");
        let chain = chain(vector);
        let reference = serde_json::to_string(&vector["action"]).unwrap();
        let parsed =
            AgentAction::from_json(&reference).unwrap_or_else(|e| panic!("{name}: from_json: {e}"));

        let signed = sign_l1_action(
            &parsed,
            Context::new(u64_of(vector, "nonce")),
            chain,
            &AGENT_KEY,
        )
        .unwrap();
        assert_eq!(
            signed.action_hash,
            b256(vector, "actionHash"),
            "{name}: action hash"
        );
        assert_eq!(signed.signature, signature(vector), "{name}: signature");
        let digest = agent_digest(chain, signed.action_hash);
        assert_eq!(
            signed.signature.recover(digest).unwrap(),
            agent,
            "{name}: recovers"
        );
    }
}

#[test]
fn hip4_user_signed_signatures_match() {
    let file = user_signed_file();
    let vectors = file["vectors"].as_array().unwrap();
    assert!(!vectors.is_empty());
    let user = address_of(&USER_KEY).unwrap();
    for vector in vectors {
        let name = str_of(vector, "name");
        // The trading crate checks that this digest is what the approval hashes to.
        let digest = b256(vector, "digest");
        let sig = sign_digest(&USER_KEY, digest).unwrap();
        // `signature` is the `request.signature` hip4 posted.
        assert_eq!(sig, signature(vector), "{name}: signature");
        assert_eq!(sig.recover(digest).unwrap(), user, "{name}: recovers");
    }
}
