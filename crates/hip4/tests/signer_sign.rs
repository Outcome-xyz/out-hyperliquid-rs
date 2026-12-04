//! The signer against known keys, its own recovery, and hip4's agent signatures.

use alloy_primitives::{Address, B256, address, b256, keccak256};
use outcome_hip4::actions::AgentAction;
use outcome_hyperliquid::signer::{Error, address_of, check_key, sign_digest, sign_l1_action};
use outcome_hyperliquid::signing::{Chain, Context, Signature, agent_digest, connection_id};

/// Throwaway keys: `0x11…11` and `0x22…22`. Never fund these.
const USER_KEY: [u8; 32] = [0x11; 32];
const AGENT_KEY: [u8; 32] = [0x22; 32];

/// The secp256k1 group order `n`, big-endian.
const ORDER: [u8; 32] = [
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xfe,
    0xba, 0xae, 0xdc, 0xe6, 0xaf, 0x48, 0xa0, 0x3b, 0xbf, 0xd2, 0x5e, 0x8c, 0xd0, 0x36, 0x41, 0x41,
];

fn order_plus(delta: i8) -> [u8; 32] {
    let mut key = ORDER;
    // The low byte is 0x41, so a small delta never carries.
    key[31] = key[31].wrapping_add_signed(delta);
    key
}

fn is_padded_hex(s: &str) -> bool {
    s.len() == 66
        && s.starts_with("0x")
        && s[2..]
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[test]
fn address_of_known_keys() {
    assert_eq!(
        address_of(&USER_KEY).unwrap(),
        address!("19E7E376E7C213B7E7e7e46cc70A5dD086DAff2A")
    );
    assert_eq!(
        address_of(&AGENT_KEY).unwrap(),
        address!("1563915e194D8CfBA1943570603F7606A3115508")
    );
    // Hardhat account #0, the key hip4's own tests use.
    let hardhat = b256!("ac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80");
    assert_eq!(
        address_of(hardhat.as_slice()).unwrap(),
        address!("f39Fd6e51aad88F6F4ce6aB8827279cffFb92266")
    );
}

#[test]
fn signatures_are_deterministic_low_s_and_recover() {
    for key in [USER_KEY, AGENT_KEY, order_plus(-1)] {
        let signer = address_of(&key).unwrap();
        for i in 0u64..50 {
            let digest = keccak256(i.to_be_bytes());
            let sig = sign_digest(&key, digest).unwrap();
            assert_eq!(
                sig,
                sign_digest(&key, digest).unwrap(),
                "RFC 6979 is deterministic"
            );
            assert!(sig.is_canonical().unwrap(), "low s");
            assert!(sig.v == 27 || sig.v == 28, "v is 27 or 28, got {}", sig.v);
            assert!(is_padded_hex(&sig.r), "r is 0x + 64 hex: {}", sig.r);
            assert!(is_padded_hex(&sig.s), "s is 0x + 64 hex: {}", sig.s);
            assert_eq!(sig.recover(digest).unwrap(), signer);
            assert_eq!(sig.recover_canonical(digest).unwrap(), signer);
        }
    }
}

#[test]
fn both_parities_occur() {
    // `v` comes from the y parity alone; over 50 digests both values must show up, or the
    // parity is being dropped somewhere.
    let vs: Vec<u8> = (0u64..50)
        .map(|i| {
            sign_digest(&AGENT_KEY, keccak256(i.to_be_bytes()))
                .unwrap()
                .v
        })
        .collect();
    assert!(vs.contains(&27) && vs.contains(&28), "{vs:?}");
}

#[test]
fn invalid_keys_are_refused() {
    // Wrong lengths. 24 to 31 bytes matter most: k256's `from_slice` would zero-pad them
    // into a valid key, and sign with a key the caller never had.
    let lengths: Vec<Vec<u8>> = [0usize, 1, 24, 31, 33, 64]
        .iter()
        .map(|&n| vec![0xab; n])
        .collect();
    // Out of range: zero, n, n + 1 and the all-ones value are not keys.
    let values = [[0u8; 32], ORDER, order_plus(1), [0xff; 32]];
    let bad: Vec<&[u8]> = lengths
        .iter()
        .map(Vec::as_slice)
        .chain(values.iter().map(<[u8; 32]>::as_slice))
        .collect();

    for key in bad {
        let len = key.len();
        assert!(
            matches!(check_key(key), Err(Error::InvalidKey)),
            "check_key, {len} bytes"
        );
        assert!(
            matches!(address_of(key), Err(Error::InvalidKey)),
            "address_of, {len} bytes"
        );
        assert!(
            matches!(sign_digest(key, B256::ZERO), Err(Error::InvalidKey)),
            "sign_digest, {len} bytes"
        );
        let action = AgentAction::from_json(r#"{"type":"setReferrer","code":"OUTCOME"}"#).unwrap();
        assert!(
            matches!(
                sign_l1_action(&action, 1, Chain::Mainnet, key),
                Err(Error::InvalidKey)
            ),
            "sign_l1_action, {len} bytes"
        );
    }

    // n - 1 is the largest key there is, and 1 the smallest.
    assert!(address_of(&order_plus(-1)).is_ok());
    let mut one = [0u8; 32];
    one[31] = 1;
    for key in [order_plus(-1), one, USER_KEY, AGENT_KEY] {
        assert!(check_key(&key).is_ok());
    }
    // The key 1 signs as the generator point G.
    assert_eq!(
        address_of(&one).unwrap(),
        address!("7E5F4552091A69125d5DfCb7b8C2659029395Bdf")
    );
    let digest = keccak256(b"smallest key");
    let sig = sign_digest(&one, digest).unwrap();
    assert_eq!(sig.recover(digest).unwrap(), address_of(&one).unwrap());
}

#[test]
fn errors_hold_no_key_bytes() {
    let key = [0xab_u8; 31];
    let err = address_of(&key).unwrap_err();
    for text in [format!("{err:?}"), format!("{err}")] {
        assert!(!text.to_ascii_lowercase().contains("abab"), "{text}");
        assert!(!text.contains("171"), "{text}");
    }
    let err = sign_digest(&[0xff; 32], B256::ZERO).unwrap_err();
    for text in [format!("{err:?}"), format!("{err}")] {
        assert!(!text.to_ascii_lowercase().contains("ffff"), "{text}");
        assert!(!text.contains("255"), "{text}");
    }
}

#[test]
fn sign_l1_action_hash_matches_connection_id() {
    let action =
        AgentAction::from_json(r#"{"type":"cancel","cancels":[{"a":100014800,"o":123456789}]}"#)
            .unwrap();
    let agent = address_of(&AGENT_KEY).unwrap();
    for chain in [Chain::Mainnet, Chain::Testnet] {
        for nonce in [0, 1_794_400_000_010, u64::MAX] {
            let signed = sign_l1_action(&action, nonce, chain, &AGENT_KEY).unwrap();
            let hash = connection_id(&action, Context::new(nonce)).unwrap();
            assert_eq!(signed.action_hash, hash);
            let digest = agent_digest(chain, hash);
            assert_eq!(signed.signature, sign_digest(&AGENT_KEY, digest).unwrap());
            assert_eq!(signed.signature.recover(digest).unwrap(), agent);
        }
    }
}

/// Agent-signed actions as `@outcome.xyz/hip4` `1.4.0` posted them with the agent key
/// `0x22…22` (viem `2.48.1` `privateKeyToAccount`), read here through the strict reader and
/// signed by this crate: same action hash, same `r`, `s` and `v`. Six cases copied from
/// `tests/parity/hip4/vectors/l1-actions.json` (by nonce), kept here so the signer
/// has a self-contained check; `tests/parity_hip4.rs` runs the whole file.
#[test]
fn hip4_agent_signatures_are_reproduced() {
    struct Vector {
        action: &'static str,
        chain: Chain,
        nonce: u64,
        hash: B256,
        r: &'static str,
        s: &'static str,
        v: u8,
    }
    let vectors = [
        Vector {
            action: r#"{"type":"order","orders":[{"a":100014800,"b":true,"p":"0.2484","s":"25","r":false,"t":{"limit":{"tif":"Ioc"}}}],"grouping":"na","builder":{"b":"0xab5dbc057628bc18523c4cdfc0e1e2ebdbecb704","f":0}}"#,
            chain: Chain::Mainnet,
            nonce: 1_794_400_000_000,
            hash: b256!("e4d4963d793417d27fe8c313c4abfc1d64ec43bd0e87fe47fa4c1c524c36ff78"),
            r: "0xf35b947a99fc5c8e11f5fc6f2c13359ea2715e427ed37cfe9b246c86e3dc34a6",
            s: "0x1de8fe199996b4be7f882004f4009739ae48e5ec7398b58ca33d9716fc0f651f",
            v: 27,
        },
        Vector {
            action: r#"{"type":"order","orders":[{"a":100014800,"b":true,"p":"0.2484","s":"25","r":false,"t":{"limit":{"tif":"Ioc"}}}],"grouping":"na","builder":{"b":"0xab5dbc057628bc18523c4cdfc0e1e2ebdbecb704","f":1000}}"#,
            chain: Chain::Mainnet,
            nonce: 1_794_400_000_016,
            hash: b256!("bbb1933f3ac48d66b04bdcda21e39444256cca79c64f4314f90659b7536252c8"),
            r: "0x970d77acb0b39a68bb480c9f5f7864767ea0193f4e5bc9d921265f4134a9d984",
            s: "0x05bf0653d043a4a8554a8cda7339bac0696fbd55f56a4473cb1dc4a7853b998d",
            v: 27,
        },
        Vector {
            action: r#"{"type":"cancel","cancels":[{"a":100014800,"o":123456789}]}"#,
            chain: Chain::Mainnet,
            nonce: 1_794_400_000_009,
            hash: b256!("7bedae1dee5d529b0ef3a26fc6f9dec30b269ba870e4a8f619e013db36556d29"),
            r: "0x47b4722509e7c9442b32a64dffa703d32390f07bba9224b236ede9a44eb6e467",
            s: "0x06dcf71e519b5e78c3b5569319a01ac51abf1cd50d5eaaf3dc28a1b41b77d6f7",
            v: 27,
        },
        Vector {
            action: r#"{"type":"modify","oid":123456789,"order":{"a":100014800,"b":true,"p":"0.21","s":"150","r":false,"t":{"limit":{"tif":"Gtc"}}}}"#,
            chain: Chain::Mainnet,
            nonce: 1_794_400_000_012,
            hash: b256!("be6199f8a7be4652753cd5522da99632f33632bcff9efc97cfc181ef520ac288"),
            r: "0xbbb046c156011a3cbfa2ca01c8a7327c89e5156cd5d4808d093adf35e02d7a6e",
            s: "0x79fc04c3d23305235dc7c0754b8b421eb0a729b37455d063cd2e45bcba7eb21a",
            v: 28,
        },
        Vector {
            action: r#"{"type":"setReferrer","code":"OUTCOME"}"#,
            chain: Chain::Testnet,
            nonce: 1_794_400_000_035,
            hash: b256!("6836c4f0ac3b7cdf2d18ddaf143437fb4afd406fa3232c0eb6d4dcc4d292c591"),
            r: "0x55d81efd933dffe6828dfc4e8aeac26b68c09c6b65317267fcdc8a3f705b36d6",
            s: "0x53186a8a2c1748f6b9c1c39175fbe45dc0b25af09ac3f0fdf638550a149001c1",
            v: 28,
        },
        Vector {
            action: r#"{"type":"agentSetAbstraction","abstraction":"u"}"#,
            chain: Chain::Testnet,
            nonce: 1_794_400_000_036,
            hash: b256!("12648e1cb6bb224361effb3763d4f5b897126183d678abf49cea38e52be3870e"),
            r: "0xd0a89d77c9a22e4d28a4509ffe1d7803fd026097963fbc755a78ea657f26ce10",
            s: "0x7e98fc316706c3007fe6b279acafc6c55ee19a302033b3097d41b13fd096a224",
            v: 27,
        },
    ];

    let agent: Address = address_of(&AGENT_KEY).unwrap();
    for vector in vectors {
        let action = AgentAction::from_json(vector.action).unwrap();
        let signed = sign_l1_action(&action, vector.nonce, vector.chain, &AGENT_KEY).unwrap();
        assert_eq!(signed.action_hash, vector.hash, "{}", vector.action);
        assert_eq!(
            signed.signature,
            Signature {
                r: vector.r.to_owned(),
                s: vector.s.to_owned(),
                v: vector.v,
            },
            "{}",
            vector.action
        );
        let digest = agent_digest(vector.chain, signed.action_hash);
        assert_eq!(signed.signature.recover(digest).unwrap(), agent);
    }
}
