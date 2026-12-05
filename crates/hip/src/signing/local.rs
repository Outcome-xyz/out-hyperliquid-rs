//! A signer for a private key held in this process.
//!
//! Use it for an API (agent) wallet in a bot or a script. Keep master-wallet keys in a
//! hardware wallet or a remote signer where you can, and pass those through the client's
//! signing callback instead.

use core::fmt;

use alloy_primitives::{Address, B256};
use k256::ecdsa::SigningKey;

use crate::signing::{Error, Result, Signature};

/// A secp256k1 private key that signs digests in process.
///
/// Signatures are deterministic (RFC 6979) and canonical (low `s`). The key is wiped from
/// memory on drop and never appears in `Debug` output or errors.
///
/// ```
/// use outcome_hip::signing::{Chain, Context, LocalSigner, l1_action_digest};
///
/// let signer = LocalSigner::from_hex(
///     "0x0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
/// )?;
/// # let action = serde_json::json!({"type": "noop"});
/// let digest = l1_action_digest(&action, Context::new(1), Chain::Testnet)?;
/// let signature = signer.sign(digest);
/// signature.verify(digest, signer.address())?;
/// # Ok::<(), outcome_hip::signing::Error>(())
/// ```
pub struct LocalSigner {
    key: SigningKey,
    address: Address,
}

impl LocalSigner {
    /// Reads a 32-byte private key.
    ///
    /// # Errors
    ///
    /// Returns [`Error::PrivateKey`] unless the input is exactly 32 bytes holding a valid
    /// secp256k1 scalar.
    pub fn from_slice(bytes: &[u8]) -> Result<Self> {
        // k256 left-pads short slices; a truncated key must not be silently accepted.
        if bytes.len() != 32 {
            return Err(Error::PrivateKey);
        }
        let key = SigningKey::from_slice(bytes).map_err(|_| Error::PrivateKey)?;
        let address =
            Address::from_raw_public_key(&key.verifying_key().to_sec1_point(false).as_bytes()[1..]);
        Ok(Self { key, address })
    }

    /// Reads a hex private key: 64 digits, with or without `0x`. Surrounding whitespace,
    /// such as the newline at the end of a key file, is ignored.
    ///
    /// # Errors
    ///
    /// Returns [`Error::PrivateKey`] for anything else.
    pub fn from_hex(hex: &str) -> Result<Self> {
        let mut bytes = zeroize::Zeroizing::new([0u8; 32]);
        alloy_primitives::hex::decode_to_slice(hex.trim(), bytes.as_mut_slice())
            .map_err(|_| Error::PrivateKey)?;
        Self::from_slice(bytes.as_slice())
    }

    /// The address this key signs as. Pass it as the expected signer.
    #[must_use]
    pub const fn address(&self) -> Address {
        self.address
    }

    /// Signs a digest.
    #[must_use]
    pub fn sign(&self, digest: B256) -> Signature {
        let (signature, recovery) = self.key.sign_prehash_recoverable(digest.as_slice());
        // Same rendering as `Signature::from_parts`: zero-padded, 27 or 28.
        Signature {
            r: format!("0x{:x}", B256::from_slice(&signature.r().to_bytes())),
            s: format!("0x{:x}", B256::from_slice(&signature.s().to_bytes())),
            v: 27 + u8::from(recovery.is_y_odd()),
        }
    }

    /// The signing callback the client's write methods take.
    /// Pass this callback together with [`Self::address`] as the expected signer.
    /// See `outcome_hip4::ExchangeClient::place_limit` for a testnet submission example.
    pub fn callback(
        &self,
    ) -> impl Fn(B256) -> core::result::Result<Signature, Box<dyn std::error::Error + Send + Sync>> + '_
    {
        |digest| Ok(self.sign(digest))
    }
}

impl fmt::Debug for LocalSigner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LocalSigner")
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}
