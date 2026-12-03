//! Signs Hyperliquid HIP-4 digests and L1 actions with a secp256k1 key lent for one call.
//!
//! This is the only crate in the workspace that touches a private key. The others build
//! actions and compute digests; this one turns a digest into the signature the exchange
//! takes, in its wire form: `r` and `s` as `0x` and 64 hex digits, `v` 27 or 28, `s` in
//! the lower half of the group order.
//!
//! # The key
//!
//! Every function borrows the key for the call and keeps nothing: no copy is stored,
//! logged, or put in an error or `Debug` output. The bytes go by reference straight into
//! `k256`, whose signing key wipes its scalar when it is dropped at the end of the call.
//! Wiping is best effort: `k256`'s arithmetic leaves stack temporaries that are not all
//! cleared.
//!
//! A key is exactly 32 big-endian bytes holding a value in `1..n`. Any other length, zero,
//! or a value at or above the group order is [`Error::InvalidKey`]. The length is checked
//! here rather than left to `k256`'s slice reader, which zero-pads 24 to 31 bytes into a
//! valid key.
//!
//! # Signatures
//!
//! RFC 6979, so signing the same digest with the same key gives the same signature.
//!
//! ```
//! use alloy_primitives::keccak256;
//! use outcome_hip4_signer::{address_of, sign_digest};
//!
//! let key = [0x22; 32]; // a throwaway key; never fund it
//! let digest = keccak256(b"example");
//! let signature = sign_digest(&key, digest)?;
//! assert_eq!(signature.recover(digest)?, address_of(&key)?);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use alloy_primitives::{Address, B256};
use k256::NonZeroScalar;
use k256::ecdsa::{RecoveryId, SigningKey};
use k256::elliptic_curve::zeroize::Zeroize;
use outcome_hip4_signing::{Chain, Context, Signature, agent_digest, connection_id};
use serde::Serialize;

/// Failures signing. No variant holds key bytes.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The key is not 32 bytes, or not a value in `1..n`.
    #[error("the key is not a 32-byte secp256k1 private key")]
    InvalidKey,

    /// The curve library could not produce a signature the wire form can carry. Not
    /// expected in practice.
    #[error("could not produce a signature")]
    Signing,

    /// The action could not be encoded for hashing.
    #[error(transparent)]
    Encode(#[from] outcome_hip4_signing::Error),
}

/// An L1 action's hash and the agent signature over it.
///
/// Only this crate builds one, so a field can be added without a breaking release:
///
/// ```compile_fail
/// use outcome_hip4_signer::L1Signature;
/// fn rebuild(s: L1Signature) -> L1Signature {
///     L1Signature { action_hash: s.action_hash, signature: s.signature }
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct L1Signature {
    /// The action's connection id, the value signed inside the phantom `Agent` struct.
    pub action_hash: B256,
    /// The signature in wire form.
    pub signature: Signature,
}

/// Reads the borrowed key into `k256` by reference: no copy of ours.
fn signing_key(key: &[u8]) -> Result<SigningKey, Error> {
    let bytes: &[u8; 32] = key.try_into().map_err(|_| Error::InvalidKey)?;
    SigningKey::from_bytes(bytes.into()).map_err(|_| Error::InvalidKey)
}

/// Signs `digest`, low `s`, `v` from the `y` parity only.
fn sign_with(signing_key: &SigningKey, digest: B256) -> Result<Signature, Error> {
    let (mut signature, mut recovery) = signing_key.sign_prehash_recoverable(digest.as_slice());
    // k256 already returns low `s` for secp256k1 and flips the parity with it. Kept so the
    // wire form never depends on that.
    let low = signature.normalize_s();
    if low != signature {
        signature = low;
        recovery = RecoveryId::new(!recovery.is_y_odd(), recovery.is_x_reduced());
    }
    // A reduced `x` (probability about 2^-127) needs a `v` of 29 or 30, which the exchange
    // does not take. Refused rather than sent as a signature that recovers to someone else.
    if recovery.is_x_reduced() {
        return Err(Error::Signing);
    }
    let v = if recovery.is_y_odd() { 28 } else { 27 };
    Signature::from_parts(&signature.r().to_bytes(), &signature.s().to_bytes(), v)
        .map_err(|_| Error::Signing)
}

/// Checks that `key` is a private key, without deriving its public key: 32 bytes holding a
/// value in `1..n`. A range check only, so it is cheap to call before other work.
///
/// # Errors
///
/// [`Error::InvalidKey`] if `key` is not 32 bytes or not a value in `1..n`.
pub fn check_key(key: &[u8]) -> Result<(), Error> {
    if key.len() != 32 {
        return Err(Error::InvalidKey);
    }
    let mut scalar = NonZeroScalar::try_from(key).map_err(|_| Error::InvalidKey)?;
    // Best effort, as for the signing key: `NonZeroScalar` does not wipe itself on drop.
    scalar.zeroize();
    Ok(())
}

/// The address of the key, as the exchange derives it.
///
/// # Errors
///
/// [`Error::InvalidKey`] if `key` is not 32 bytes or not a value in `1..n`.
pub fn address_of(key: &[u8]) -> Result<Address, Error> {
    let signing_key = signing_key(key)?;
    // The uncompressed point without its 0x04 tag: the 64 bytes an address is hashed from.
    let point = signing_key.verifying_key().to_sec1_point(false);
    Ok(Address::from_raw_public_key(&point.as_bytes()[1..]))
}

/// Signs a 32-byte digest, returning the wire form.
///
/// `r` and `s` are `0x` and 64 hex digits, `s` is in the lower half of the group order,
/// and `v` is 27 or 28.
///
/// # Errors
///
/// [`Error::InvalidKey`] if `key` is not 32 bytes or not a value in `1..n`;
/// [`Error::Signing`] if the curve library fails, or returns a recovery id with a reduced
/// `x`, which a `v` of 27 or 28 cannot express.
pub fn sign_digest(key: &[u8], digest: B256) -> Result<Signature, Error> {
    sign_with(&signing_key(key)?, digest)
}

/// Hashes an L1 action and signs it as an agent, under `nonce` alone.
///
/// The hash is the action's connection id under `nonce` with no vault and no expiry; the
/// signed digest is the phantom `Agent` struct for `chain`. A vault or an expiry cannot be
/// passed: no action in this workspace is signed with either, and the exchange checks the
/// hash against the fields it is posted.
///
/// # Errors
///
/// [`Error::InvalidKey`] if `key` is not 32 bytes or not a value in `1..n`, checked before
/// the action is encoded; [`Error::Encode`] if the action cannot be encoded;
/// [`Error::Signing`] as for [`sign_digest`].
pub fn sign_l1_action<T: Serialize>(
    action: &T,
    nonce: u64,
    chain: Chain,
    key: &[u8],
) -> Result<L1Signature, Error> {
    let signing_key = signing_key(key)?;
    let action_hash = connection_id(action, Context::new(nonce))?;
    let signature = sign_with(&signing_key, agent_digest(chain, action_hash))?;
    Ok(L1Signature {
        action_hash,
        signature,
    })
}
