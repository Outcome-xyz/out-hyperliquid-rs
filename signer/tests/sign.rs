//! The signer against known keys, its own recovery, and hip4's agent signatures.

use alloy_primitives::{Address, B256, address, b256, keccak256};
use outcome_hip4_signer::{Error, address_of, sign_digest, sign_l1_action};
use outcome_hip4_signing::{Chain, Context, Signature, agent_digest, connection_id};
use outcome_hip4_trading::AgentAction;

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
                sign_l1_action(&action, Context::new(1), Chain::Mainnet, key),
                Err(Error::InvalidKey)
            ),
            "sign_l1_action, {len} bytes"
        );
    }

    // n - 1 is the largest key there is, and 1 the smallest.
    assert!(address_of(&order_plus(-1)).is_ok());
    let mut one = [0u8; 32];
    one[31] = 1;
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
            let context = Context::new(nonce);
            let signed = sign_l1_action(&action, context, chain, &AGENT_KEY).unwrap();
            let hash = connection_id(&action, context).unwrap();
            assert_eq!(signed.action_hash, hash);
            let digest = agent_digest(chain, hash);
            assert_eq!(signed.signature, sign_digest(&AGENT_KEY, digest).unwrap());
            assert_eq!(signed.signature.recover(digest).unwrap(), agent);
        }
    }
}

/// Agent-signed actions as `@outcome.xyz/hip4` `1.2.0-beta.2` produced them with the agent
/// key `0x22…22` (viem `privateKeyToAccount`), read here through the strict reader and signed by this
/// crate: same action hash, same `r`, `s` and `v`.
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
            nonce: 1_794_400_000_002,
            hash: b256!("db3ced1febdcd2a76cf01da8969ffe87fc7d73f9495b0576e78757a4d762154b"),
            r: "0xdfafc88224d39f257b0c3e8bfa68743116fff5b5c7ca1f5352c96a9e1fa9a80e",
            s: "0x71c995128aec5c8092572659706eff49bd30b51a8f6715f0c74393d3f111251b",
            v: 27,
        },
        Vector {
            action: r#"{"type":"order","orders":[{"a":100014800,"b":true,"p":"0.2484","s":"25","r":false,"t":{"limit":{"tif":"Ioc"}}}],"grouping":"na","builder":{"b":"0xab5dbc057628bc18523c4cdfc0e1e2ebdbecb704","f":1000}}"#,
            chain: Chain::Mainnet,
            nonce: 1_794_400_000_003,
            hash: b256!("4807d8633ad125e38d49b9ec7874ee2814451fafd09a83f77a7306debe1dc125"),
            r: "0xf515780266d969010a1720c212cf54b85e8fcdb1bd6d1a76ec38f0e88b1793a8",
            s: "0x74d830a61f019dd46a050d05aaa903382ec4dff4ff169ec3e00a521ab78e2dc1",
            v: 28,
        },
        Vector {
            action: r#"{"type":"cancel","cancels":[{"a":100014800,"o":123456789}]}"#,
            chain: Chain::Mainnet,
            nonce: 1_794_400_000_010,
            hash: b256!("933ca65bd91725527f003f8eaa47d0e0e33b0e4ee52a4fb3d6d313af6bd1e8f0"),
            r: "0x4c27eb7491ad15a6f3c95dbccb7c4597ec4268db9a1ec190eafafd90fe5ed92b",
            s: "0x362f7f08ab8c00dd04c6e1e703805198bf96f05773ef0199c5be5b28e1ceb34b",
            v: 28,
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
            nonce: 1_794_400_000_015,
            hash: b256!("ec2191ab6cbda050da140dc66ccb0710b51943421c129ce9f4a9f81adcf1d639"),
            r: "0x359048d419641efe2b4042ad6f0a15a8b16a51d71bfe060263af2578ee78131b",
            s: "0x421d493df0c67b515ea70deeafb0fb8078d226b13f21ba290b16d7b2ea9406db",
            v: 27,
        },
        Vector {
            action: r#"{"type":"agentSetAbstraction","abstraction":"u"}"#,
            chain: Chain::Testnet,
            nonce: 1_794_400_000_016,
            hash: b256!("40a35185f9cb3a471f9ba1650f89800808c00cbeefe6a8afb96740fb88304726"),
            r: "0xb5ed04a23360a19160f2cf61aac33fc97d5a6e1de6331fff4069c93b1162209e",
            s: "0x24c35dd96543d13bc2df6ac85be3c1d06792adce1abfb585567af5091b2b9008",
            v: 27,
        },
    ];

    let agent: Address = address_of(&AGENT_KEY).unwrap();
    for vector in vectors {
        let action = AgentAction::from_json(vector.action).unwrap();
        let signed = sign_l1_action(
            &action,
            Context::new(vector.nonce),
            vector.chain,
            &AGENT_KEY,
        )
        .unwrap();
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
