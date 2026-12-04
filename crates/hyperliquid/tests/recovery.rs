//! Recovery, as a round trip against a real signing key.
//!
//! The unit tests in `recover.rs` cover parsing and the error paths. This covers the part
//! that actually matters: a signature produced over one of our digests recovers to the key
//! that made it, and does not recover to any other key.

use alloy_primitives::{Address, B256};
use k256::ecdsa::SigningKey;
use outcome_hyperliquid::signing::{
    Chain, Context, MultiSigAction, Signature, agent_digest, connection_id, l1_action_digest,
};
use serde_json::json;

/// A fixed, throwaway key. Any 32 bytes below the group order will do.
fn signing_key() -> SigningKey {
    SigningKey::from_slice(&const_hex_decode(
        "e908f86dbb4d55ac876378565aafeabc187f6690f046459397b17d9b9a19688e",
    ))
    .unwrap()
}

fn const_hex_decode(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}

fn address_of(key: &SigningKey) -> Address {
    Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..])
}

/// Signs a prehash the way a remote signer would, returning the wire form.
fn sign(key: &SigningKey, digest: B256) -> Signature {
    let (sig, recovery) = key.sign_prehash_recoverable(digest.as_slice());
    Signature::from_parts(
        &sig.r().to_bytes(),
        &sig.s().to_bytes(),
        recovery.to_byte() + 27,
    )
    .unwrap()
}

fn an_action() -> serde_json::Value {
    json!({
        "type": "outcomeDeploy",
        "venue": "zzz",
        "operation": { "settleOutcome": {
            "outcome": 13065,
            "settleFraction": "1",
            "details": "",
            "nameAndDescription": ["template:binaryPrice4", "perp:BTC"],
            "sideNames": ["template:Yes", "template:No"],
        }},
    })
}

#[test]
fn a_signature_over_our_digest_recovers_to_its_signer() {
    let key = signing_key();
    let expected = address_of(&key);

    for chain in [Chain::Mainnet, Chain::Testnet] {
        let digest =
            l1_action_digest(&an_action(), Context::new(1_755_530_000_000), chain).unwrap();
        let sig = sign(&key, digest);

        assert_eq!(sig.recover(digest).unwrap(), expected);
        assert!(sig.verify(digest, expected).is_ok());
        // k256 always produces low `s`, so the strict path accepts it too.
        assert!(sig.is_canonical().unwrap());
        assert_eq!(sig.recover_canonical(digest).unwrap(), expected);
    }
}

/// The case this exists to catch: a remote signer configured against the wrong key in the
/// same vault. The exchange would reject it naming the recovered address, which points at
/// the wrong thing.
#[test]
fn a_signature_from_the_wrong_key_is_caught() {
    let digest = l1_action_digest(&an_action(), Context::new(1), Chain::Testnet).unwrap();
    let wrong = SigningKey::from_slice(&[7u8; 32]).unwrap();
    let sig = sign(&wrong, digest);

    let expected = address_of(&signing_key());
    assert_eq!(sig.recover(digest).unwrap(), address_of(&wrong));
    match sig.verify(digest, expected) {
        Err(outcome_hyperliquid::signing::Error::UnexpectedSigner { recovered, .. }) => {
            assert_eq!(recovered, address_of(&wrong));
        }
        other => panic!("expected UnexpectedSigner, got {other:?}"),
    }
}

/// A signature is bound to the exact digest. Changing the action, the nonce, the chain, or
/// the vault must all break recovery against the original.
#[test]
fn a_signature_does_not_transfer_to_another_digest() {
    let key = signing_key();
    let expected = address_of(&key);
    let context = Context::new(1_755_530_000_000);
    let digest = l1_action_digest(&an_action(), context, Chain::Testnet).unwrap();
    let sig = sign(&key, digest);

    let elsewhere = [
        l1_action_digest(&an_action(), context, Chain::Mainnet).unwrap(),
        l1_action_digest(
            &an_action(),
            Context::new(1_755_530_000_001),
            Chain::Testnet,
        )
        .unwrap(),
        l1_action_digest(&json!({"type": "other"}), context, Chain::Testnet).unwrap(),
        l1_action_digest(
            &an_action(),
            context.vault(Address::repeat_byte(0xab)),
            Chain::Testnet,
        )
        .unwrap(),
    ];
    for other in elsewhere {
        assert_ne!(other, digest);
        assert_ne!(
            sig.recover(other).ok(),
            Some(expected),
            "a signature must not validate against a different digest"
        );
    }
}

/// An inner multi-sig signer commits to `[multiSigUser, outerSigner, action]`, and the
/// signature that comes back has to be checkable against that same commitment.
#[test]
fn an_inner_multisig_signature_recovers() {
    let key = signing_key();
    let multi_sig_user = Address::repeat_byte(0x11);
    let outer_signer = address_of(&key);
    let context = Context::new(1_755_530_000_000);

    let inner = outcome_hyperliquid::signing::multisig_inner_connection_id(
        multi_sig_user,
        outer_signer,
        &an_action(),
        context,
    )
    .unwrap();
    let digest = agent_digest(Chain::Testnet, inner);
    let sig = sign(&key, digest);
    assert!(sig.verify(digest, outer_signer).is_ok());

    // The leader signs the envelope carrying that signature, over a different digest.
    let envelope = MultiSigAction::new(
        Chain::Testnet,
        multi_sig_user,
        outer_signer,
        std::slice::from_ref(&sig),
        an_action(),
    );
    let leader_digest = agent_digest(Chain::Testnet, envelope.connection_id(context).unwrap());
    assert_ne!(leader_digest, digest);
    assert!(
        sign(&key, leader_digest)
            .verify(leader_digest, outer_signer)
            .is_ok()
    );
}

/// Minimisation strips leading zero nibbles for the envelope hash. A minimised signature
/// still has to recover, or the envelope could not be checked after being built.
#[test]
fn a_minimised_signature_still_recovers() {
    let key = signing_key();
    let expected = address_of(&key);

    // Walk nonces until a signature has a leading zero nibble to strip, so this exercises
    // minimisation rather than trivially passing.
    let action = an_action();
    for nonce in 0..400u64 {
        let digest = l1_action_digest(&action, Context::new(nonce), Chain::Testnet).unwrap();
        let sig = sign(&key, digest);
        let minimal = sig.minimal();
        if minimal.r == sig.r && minimal.s == sig.s {
            continue;
        }
        assert_eq!(
            minimal.recover(digest).unwrap(),
            expected,
            "a minimised signature must still recover"
        );
        assert_eq!(sig.scalars().unwrap(), minimal.scalars().unwrap());
        return;
    }
    panic!("no signature in 400 nonces had a leading zero nibble; minimisation untested");
}

/// Recovery is wired to the digest the Python reference pins, not merely to one this crate
/// computed for itself. Without this, every test here could pass against a digest that is
/// internally consistent and wrong.
#[test]
fn recovery_runs_against_the_reference_digest() {
    let vectors: serde_json::Value =
        serde_json::from_str(include_str!("parity/deployer-vectors.json")).unwrap();
    let action = json!({ "type": "activateOutcomeDeployer", "deactivate": null });
    let key = signing_key();

    for (chain_name, chain) in [("mainnet", Chain::Mainnet), ("testnet", Chain::Testnet)] {
        let digest = agent_digest(
            chain,
            connection_id(&action, Context::new(1_755_530_000_000)).unwrap(),
        );
        assert_eq!(
            format!("0x{digest:x}"),
            vectors["agentDigest"][chain_name]["deactivate"]
                .as_str()
                .unwrap(),
            "the digest being signed must be the one the reference pins"
        );
        assert!(sign(&key, digest).verify(digest, address_of(&key)).is_ok());
    }
}

#[test]
fn recovers_known_ethereum_address() {
    // Scalar one has the secp256k1 generator as its public key.
    let mut scalar = [0; 32];
    scalar[31] = 1;
    let key = SigningKey::from_slice(&scalar).unwrap();
    let digest = B256::repeat_byte(0x42);
    let expected: Address = "0x7e5f4552091a69125d5dfcb7b8c2659029395bdf"
        .parse()
        .unwrap();
    assert_eq!(sign(&key, digest).recover(digest).unwrap(), expected);
}

mod local_signer {
    use alloy_primitives::{Address, B256};
    use outcome_hyperliquid::signing::{Error, LocalSigner, Signature};

    const KEY: &str = "0x0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn derives_the_standard_address() {
        let one = format!("{:064x}", 1);
        let expected: Address = "0x7e5f4552091a69125d5dfcb7b8c2659029395bdf"
            .parse()
            .unwrap();
        assert_eq!(LocalSigner::from_hex(&one).unwrap().address(), expected);
    }

    /// Reference values from Python `eth-account` (`Account.unsafe_sign_hash`), the library
    /// the Hyperliquid Python SDK signs with. `s` has a leading zero nibble, which pins the
    /// zero-padded rendering shared with `Signature::from_parts`.
    #[test]
    fn matches_eth_account() {
        let signer = LocalSigner::from_hex(KEY).unwrap();
        let digest: B256 = "0x8f1e0c3b7b5f2e9a4d6c1b0a9f8e7d6c5b4a39281706f5e4d3c2b1a098f7e6d5"
            .parse()
            .unwrap();
        let expected_address: Address = "0xFCAd0B19bB29D4674531d6f115237E16AfCE377c"
            .parse()
            .unwrap();
        assert_eq!(signer.address(), expected_address);
        assert_eq!(
            signer.sign(digest),
            Signature {
                r: "0x54e02b4c9fa75629c47856438d2438d107e5536a93fa87dd40146f8f756195c8".into(),
                s: "0x0821f030daead00e35c899aae1665bd041e384cc17a901bae30382f73ca917c9".into(),
                v: 28,
            }
        );
        let signature = signer.sign(digest);
        assert_eq!(
            signature.recover_canonical(digest).unwrap(),
            expected_address
        );
        signature.verify(digest, signer.address()).unwrap();
        let callback = signer.callback();
        assert_eq!(callback(digest).unwrap(), signature);
    }

    #[test]
    fn reads_key_files_and_rejects_bad_keys() {
        let plain = LocalSigner::from_hex(KEY.trim_start_matches("0x")).unwrap();
        let file = LocalSigner::from_hex(&format!("  {KEY}\n")).unwrap();
        assert_eq!(plain.address(), file.address());
        for bad in [
            "",
            "0x",
            "0x1234",
            &format!("{KEY}00"),
            &format!("0x{}", "00".repeat(32)),
        ] {
            assert!(
                matches!(LocalSigner::from_hex(bad), Err(Error::PrivateKey)),
                "{bad}"
            );
        }
        assert!(matches!(
            LocalSigner::from_slice(&[1; 31]),
            Err(Error::PrivateKey)
        ));
    }

    #[test]
    fn debug_shows_the_address_not_the_key() {
        let signer = LocalSigner::from_hex(KEY).unwrap();
        let shown = format!("{signer:?}");
        assert!(shown.contains("address"));
        assert!(!shown.to_lowercase().contains("0123456789abcdef"));
    }
}
