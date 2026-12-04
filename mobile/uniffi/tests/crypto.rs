//! The `WalletConnect` `CryptoProvider` primitives: Keccak-256 and public key recovery,
//! against published hashes and a signature made in-test from a fixed throwaway key.

use k256::ecdsa::SigningKey;
use outcome_hip4_uniffi::{
    CoreError, agent_address, keccak256, recover_address, recover_public_key,
};

/// The throwaway agent key of the vector sets (`0x22…22`). Never fund it.
const KEY: [u8; 32] = [0x22; 32];

/// secp256k1's group order `n`, big-endian.
const N: [u8; 32] = [
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xfe,
    0xba, 0xae, 0xdc, 0xe6, 0xaf, 0x48, 0xa0, 0x3b, 0xbf, 0xd2, 0x5e, 0x8c, 0xd0, 0x36, 0x41, 0x41,
];

fn hex32(text: &str) -> Vec<u8> {
    alloy_primitives::hex::decode(text).unwrap()
}

/// `n - s`, big-endian.
fn negate(s: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; 32];
    let mut borrow = 0i16;
    for i in (0..32).rev() {
        let mut d = i16::from(N[i]) - i16::from(s[i]) - borrow;
        borrow = i16::from(d < 0);
        if d < 0 {
            d += 256;
        }
        out[i] = u8::try_from(d).unwrap();
    }
    out
}

/// A `personal_sign` digest, low-`s` signature with `v` 27/28, and the key's 64-byte public key.
fn signed() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let message = b"\x19Ethereum Signed Message:\n5hello";
    let digest = keccak256(message.to_vec());
    let key = SigningKey::from_bytes((&KEY).into()).unwrap();
    let (signature, recovery) = key.sign_prehash_recoverable(&digest);
    assert!(signature.normalize_s() == signature, "k256 signs low s");
    let mut bytes = signature.to_bytes().to_vec();
    bytes.push(27 + u8::from(recovery.is_y_odd()));
    let public = key.verifying_key().to_sec1_point(false).as_bytes()[1..].to_vec();
    (digest, bytes, public)
}

fn refused(result: Result<Vec<u8>, CoreError>) -> String {
    match result {
        Err(CoreError::InvalidInput { reason }) => reason,
        other => panic!("expected InvalidInput, got {other:?}"),
    }
}

#[test]
fn keccak256_known_vectors() {
    assert_eq!(
        keccak256(Vec::new()),
        hex32("c5d2460186f7233c927e7db2dcc703c0e500b653ca82273b7bfad8045d85a470")
    );
    assert_eq!(
        keccak256(b"abc".to_vec()),
        hex32("4e03657aea45a94fc7d47ba826c8d667c0d1e6e33a64a036ec44f58fa12d6c45")
    );
}

#[test]
fn recovers_the_signing_key_and_address() {
    let (digest, signature, public) = signed();
    assert_eq!(public.len(), 64);
    assert_eq!(
        recover_public_key(signature.clone(), digest.clone()).unwrap(),
        public
    );
    // The address is the last 20 bytes of the key's hash, as WalletConnect's verifier takes it.
    let address = recover_address(signature, digest).unwrap();
    assert_eq!(address, agent_address(&KEY).unwrap());
    let hash = keccak256(public);
    assert_eq!(
        address,
        format!("0x{}", alloy_primitives::hex::encode(&hash[12..]))
    );
}

#[test]
fn v_zero_one_and_27_28_are_the_same() {
    let (digest, signature, public) = signed();
    let mut zero_based = signature.clone();
    zero_based[64] -= 27;
    assert_eq!(
        recover_public_key(zero_based, digest.clone()).unwrap(),
        public
    );
    // The other parity recovers a different key, so v is really read.
    let mut flipped = signature;
    flipped[64] = 55 - flipped[64];
    assert_ne!(recover_public_key(flipped, digest).unwrap(), public);
}

#[test]
fn a_high_s_twin_recovers_the_same_key() {
    let (digest, signature, public) = signed();
    let mut high = signature[..32].to_vec();
    high.extend(negate(&signature[32..64]));
    high.push(if signature[64] == 27 { 28 } else { 27 });
    assert_eq!(recover_public_key(high, digest).unwrap(), public);
}

const LENGTH: &str = "the signature is not 65 bytes (r, s, v)";
const HASH: &str = "the message hash is not 32 bytes";
const V: &str = "the signature's v is not 0, 1, 27 or 28";
const RANGE: &str = "the signature's r or s is zero or out of range";
const NO_KEY: &str = "no public key recovers from the signature";

/// 5 is below the group order but is not the x of a curve point (5³ + 7 is not a square
/// mod p), so no `R`, and no key, recovers from an `r` of 5.
fn r_off_the_curve() -> [u8; 32] {
    let mut r = [0u8; 32];
    r[31] = 5;
    r
}

#[test]
fn malformed_input_is_refused_without_echoing_bytes() {
    let (digest, signature, _) = signed();
    let with = |at: usize, bytes: &[u8]| {
        let mut out = signature.clone();
        out[at..at + bytes.len()].copy_from_slice(bytes);
        out
    };
    let cases = [
        (signature[..64].to_vec(), digest.clone(), LENGTH),
        (
            [signature.as_slice(), &[0]].concat(),
            digest.clone(),
            LENGTH,
        ),
        (Vec::new(), digest.clone(), LENGTH),
        (signature.clone(), digest[..31].to_vec(), HASH),
        (signature.clone(), [digest.as_slice(), &[0]].concat(), HASH),
        (with(64, &[2]), digest.clone(), V),
        (with(64, &[29]), digest.clone(), V),
        (with(64, &[37]), digest.clone(), V),
        (with(0, &[0; 32]), digest.clone(), RANGE),
        (with(32, &[0; 32]), digest.clone(), RANGE),
        (with(0, &N), digest.clone(), RANGE),
        (with(32, &N), digest.clone(), RANGE),
        (with(0, &[0xff; 32]), digest.clone(), RANGE),
        (with(0, &r_off_the_curve()), digest.clone(), NO_KEY),
    ];
    for (signature, digest, expected) in cases {
        // Fixed text only: nothing from the input is echoed.
        assert_eq!(
            refused(recover_public_key(signature.clone(), digest.clone())),
            expected
        );
        assert!(
            matches!(
                recover_address(signature, digest),
                Err(CoreError::InvalidInput { .. })
            ),
            "recover_address refuses it too"
        );
    }
}

/// The vector of `WalletConnect`'s own Swift `EIP191VerifierTests` (reown-swift): a
/// `personal_sign` of "Message" by `0x15bc…6688`, `v` 27. Its verifier hashes the prefixed
/// message, recovers the 64-byte key and takes the last 20 bytes of the key's hash.
#[test]
fn walletconnect_eip191_vector() {
    let message = b"\x19Ethereum Signed Message:\n7Message".to_vec();
    let signature = alloy_primitives::hex::decode(
        "66121e60cccc01fbf7fcba694a1e08ac5db35fb4ec6c045bedba7860445b95c0\
         21cad2c595f0bf68ff896964c7c02bb2f3a3e9540e8e4595c98b737ce264cc541b",
    )
    .unwrap();
    let digest = keccak256(message);
    let public = recover_public_key(signature.clone(), digest.clone()).unwrap();
    assert_eq!(
        &keccak256(public)[12..],
        hex32("15bca56b6e2728aec2532df9d436bd1600e86688").as_slice()
    );
    assert_eq!(
        recover_address(signature, digest).unwrap(),
        "0x15bca56b6e2728aec2532df9d436bd1600e86688"
    );
}
