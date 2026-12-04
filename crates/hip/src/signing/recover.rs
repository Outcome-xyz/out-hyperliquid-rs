//! Recovering the signer from a signature.
//!
//! This is the other half of a remote-signer flow. You hand a digest to a custodian, an HSM
//! or a hardware wallet; it hands back `r`, `s` and `v`. Recovery answers the only question
//! that matters before submitting: did this actually come from the key you expect?
//!
//! Checking matters more here than in a local-key setup. A remote signer can be
//! misconfigured to sign with a *different* key in the same vault, and the exchange's
//! rejection names the recovered address rather than the mistake, so the error points at the
//! wrong thing. [`Signature::verify`] catches it before a submission is spent.
//!
//! Requires the `verification` feature.

use alloy_primitives::{Address, B256, Signature as EcdsaSignature, U256};

use crate::signing::{Error, Result, Signature};

/// Half the secp256k1 group order, `n / 2`, rounded down.
///
/// A signature with `s` above this is the malleable twin of one below it: `(r, s)` and
/// `(r, n - s)` with the parity flipped recover the same key. Both are valid ECDSA, so the
/// exchange accepts either — but they are different *bytes*, and a multi-sig envelope hash
/// covers the signature bytes. Two signers producing the high and low form of the same
/// authorisation therefore yield two different envelopes.
const SECP256K1_HALF_N: U256 = U256::from_limbs([
    0xdfe9_2f46_681b_20a0,
    0x5d57_6e73_57a4_501d,
    0xffff_ffff_ffff_ffff,
    0x7fff_ffff_ffff_ffff,
]);

/// Left-pads a big-endian scalar to 32 bytes.
///
/// Remote signers are inconsistent about width: some return 32 bytes, some strip leading
/// zeros. Our own [`Signature::minimal`] strips them too, so a signature that has been
/// through it must still recover.
fn scalar(bytes: &[u8], what: &'static str) -> Result<U256> {
    if bytes.len() > 32 {
        return Err(Error::Signature {
            what,
            problem: "longer than 32 bytes",
        });
    }
    let mut padded = [0u8; 32];
    padded[32 - bytes.len()..].copy_from_slice(bytes);
    Ok(U256::from_be_bytes(padded))
}

/// Decodes a hex scalar that may be minimal, zero-padded, or missing its `0x`.
fn hex_scalar(hex: &str, what: &'static str) -> Result<U256> {
    let raw = hex.strip_prefix("0x").unwrap_or(hex);
    if raw.is_empty() || raw.len() > 64 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::Signature {
            what,
            problem: "not 1 to 64 hex digits",
        });
    }
    // An odd number of digits is normal after minimisation, so pad to a whole byte.
    let padded = format!("{raw:0>64}");
    let mut bytes = [0u8; 32];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte =
            u8::from_str_radix(&padded[i * 2..i * 2 + 2], 16).map_err(|_| Error::Signature {
                what,
                problem: "not valid hex",
            })?;
    }
    Ok(U256::from_be_bytes(bytes))
}

/// Normalises a recovery id. Signers return either `0`/`1` or `27`/`28`.
fn parity(v: u8) -> Result<bool> {
    match v {
        0 | 27 => Ok(false),
        1 | 28 => Ok(true),
        _ => Err(Error::Signature {
            what: "v",
            problem: "must be 0, 1, 27 or 28",
        }),
    }
}

/// What is wrong with a signature's scalars, or `None` when nothing is.
fn scalar_problem(r: U256, s: U256) -> Option<Error> {
    // Range is also enforced inside recovery, but a named error beats a generic
    // "could not recover" when a custodian returns something malformed.
    if r.is_zero() {
        return Some(Error::Signature {
            what: "r",
            problem: "is zero",
        });
    }
    if s.is_zero() {
        return Some(Error::Signature {
            what: "s",
            problem: "is zero",
        });
    }
    None
}

impl Signature {
    /// Builds a wire signature from the parts a remote signer returns.
    ///
    /// `r` and `s` are big-endian and may be shorter than 32 bytes; `v` may be `0`/`1` or
    /// `27`/`28` and is stored normalised to `27`/`28`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Signature`] if a scalar is over 32 bytes, either is zero, or `v` is
    /// not a recognised recovery id.
    pub fn from_parts(r: &[u8], s: &[u8], v: u8) -> Result<Self> {
        let r = scalar(r, "r")?;
        let s = scalar(s, "s")?;
        let odd = parity(v)?;
        if let Some(problem) = scalar_problem(r, s) {
            return Err(problem);
        }
        Ok(Self {
            r: format!("0x{:x}", B256::from(r)),
            s: format!("0x{:x}", B256::from(s)),
            v: if odd { 28 } else { 27 },
        })
    }

    /// The scalars and parity, decoded from the wire form.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Signature`] if `r`, `s` or `v` is malformed.
    pub fn scalars(&self) -> Result<(U256, U256, bool)> {
        let r = hex_scalar(&self.r, "r")?;
        let s = hex_scalar(&self.s, "s")?;
        let odd = parity(self.v)?;
        if let Some(problem) = scalar_problem(r, s) {
            return Err(problem);
        }
        Ok((r, s, odd))
    }

    /// Whether `s` is in the lower half of the group order.
    ///
    /// A high-`s` signature is still valid ECDSA and the exchange will accept it. It matters
    /// because it is the malleable twin of a low-`s` one, and the two are different bytes:
    /// a multi-sig envelope hash covers them.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Signature`] if the signature is malformed.
    pub fn is_canonical(&self) -> Result<bool> {
        let (_, s, _) = self.scalars()?;
        Ok(s <= SECP256K1_HALF_N)
    }

    /// Rewrites a high-`s` signature as its low-`s` twin, flipping the parity.
    ///
    /// The result authorises exactly the same thing and recovers to the same address. Prefer
    /// this over refusing a signature when a signer you do not control returns high `s`, and
    /// apply it before building a multi-sig envelope so every signer's bytes are comparable.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Signature`] if the signature is malformed.
    pub fn normalized(&self) -> Result<Self> {
        let (r, s, odd) = self.scalars()?;
        if s <= SECP256K1_HALF_N {
            return Ok(self.clone());
        }
        let flipped = EcdsaSignature::new(r, s, odd).normalized_s();
        Ok(Self {
            r: format!("0x{:x}", B256::from(flipped.r())),
            s: format!("0x{:x}", B256::from(flipped.s())),
            v: if flipped.v() { 28 } else { 27 },
        })
    }

    /// Recovers the address that signed `digest`.
    ///
    /// Accepts high `s`, since it is valid ECDSA and recovers the same key. Use
    /// [`Signature::recover_canonical`] where a non-canonical signature should be refused
    /// rather than accepted.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Signature`] if the signature is malformed, or [`Error::Recovery`] if
    /// no key can be recovered from it.
    pub fn recover(&self, digest: B256) -> Result<Address> {
        let (r, s, odd) = self.scalars()?;
        let signature =
            k256::ecdsa::Signature::from_scalars(r.to_be_bytes::<32>(), s.to_be_bytes::<32>())
                .map_err(|_| Error::Recovery)?;
        // Negating s to obtain the canonical signature also negates the recovery point.
        let parity = odd ^ (s > SECP256K1_HALF_N);
        let key = k256::ecdsa::VerifyingKey::recover_from_prehash(
            digest.as_slice(),
            &signature.normalize_s(),
            k256::ecdsa::RecoveryId::new(parity, false),
        )
        .map_err(|_| Error::Recovery)?;
        Ok(Address::from_raw_public_key(
            &key.to_sec1_point(false).as_bytes()[1..],
        ))
    }

    /// Recovers the address that signed `digest`, refusing a non-canonical signature.
    ///
    /// This is the stricter policy, appropriate when the signer is one you control and a
    /// high-`s` result means something is wrong with it rather than merely unusual.
    ///
    /// # Errors
    ///
    /// As [`Signature::recover`], plus [`Error::Signature`] when `s` is in the upper half of
    /// the group order.
    pub fn recover_canonical(&self, digest: B256) -> Result<Address> {
        if !self.is_canonical()? {
            return Err(Error::Signature {
                what: "s",
                problem: "is in the upper half of the group order",
            });
        }
        self.recover(digest)
    }

    /// Checks that `digest` was signed by `expected`.
    ///
    /// # Errors
    ///
    /// As [`Signature::recover`], plus [`Error::UnexpectedSigner`] when the recovered
    /// address is not `expected` — which is the case worth catching, since the exchange's
    /// own rejection names the recovered address and not the misconfiguration behind it.
    pub fn verify(&self, digest: B256, expected: Address) -> Result<()> {
        let recovered = self.recover(digest)?;
        if recovered == expected {
            Ok(())
        } else {
            Err(Error::UnexpectedSigner {
                expected,
                recovered,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use alloy_primitives::b256;

    use super::*;
    use crate::signing::{Chain, Context, agent_digest, connection_id};

    /// `r = 1, s = 1, v = 27` is well-formed but recovers to nothing useful; good enough to
    /// exercise the parsing paths without a private key.
    fn trivial() -> Signature {
        Signature {
            r: format!("0x{:064x}", 1),
            s: format!("0x{:064x}", 1),
            v: 27,
        }
    }

    const DIGEST: B256 = b256!("0000000000000000000000000000000000000000000000000000000000000001");

    #[test]
    fn minimal_hex_still_recovers() {
        // `minimal` strips leading zero nibbles for the envelope hash. Parsing has to accept
        // what minimisation produces, including an odd digit count.
        let sig = Signature {
            r: format!("0x{:064x}", 0x0f),
            s: format!("0x{:064x}", 0xff00),
            v: 28,
        };
        let minimal = sig.minimal();
        assert_eq!(minimal.r, "0xf");
        assert_eq!(minimal.s, "0xff00");
        assert_eq!(sig.scalars().unwrap(), minimal.scalars().unwrap());
    }

    #[test]
    fn short_scalars_from_a_signer_are_left_padded() {
        let from_bytes = Signature::from_parts(&[0x0f], &[0xff, 0x00], 1).unwrap();
        assert_eq!(from_bytes.v, 28);
        assert_eq!(from_bytes.scalars().unwrap(), trivial_scalars(0x0f, 0xff00));
    }

    fn trivial_scalars(r: u64, s: u64) -> (U256, U256, bool) {
        (U256::from(r), U256::from(s), true)
    }

    #[test]
    fn both_recovery_id_conventions_are_accepted() {
        for (v, odd) in [(0u8, false), (1, true), (27, false), (28, true)] {
            let sig = Signature { v, ..trivial() };
            assert_eq!(sig.scalars().unwrap().2, odd, "v = {v}");
        }
    }

    #[test]
    fn malformed_signatures_are_named_not_merely_refused() {
        let zero = format!("0x{:064x}", 0);
        for (sig, what) in [
            (
                Signature {
                    r: zero.clone(),
                    ..trivial()
                },
                "r",
            ),
            (
                Signature {
                    s: zero,
                    ..trivial()
                },
                "s",
            ),
            (Signature { v: 2, ..trivial() }, "v"),
            (
                Signature {
                    r: "0xzz".to_owned(),
                    ..trivial()
                },
                "r",
            ),
            (
                Signature {
                    r: String::new(),
                    ..trivial()
                },
                "r",
            ),
            (
                Signature {
                    r: "0x".to_owned() + &"f".repeat(65),
                    ..trivial()
                },
                "r",
            ),
        ] {
            match sig.scalars() {
                Err(Error::Signature { what: got, .. }) => assert_eq!(got, what),
                other => panic!("expected a named {what} problem, got {other:?}"),
            }
        }
    }

    #[test]
    fn a_scalar_over_32_bytes_is_refused() {
        assert!(Signature::from_parts(&[1u8; 33], &[1], 27).is_err());
    }

    #[test]
    fn high_s_is_detected_and_normalises_to_the_same_address() {
        // s = n - 1 is the maximum, and unambiguously in the upper half.
        let high_s = "0xfffffffffffffffffffffffffffffffebaaedce6af48a03bbfd25e8cd0364140";
        let sig = Signature {
            r: format!("0x{:064x}", 1),
            s: high_s.to_owned(),
            v: 27,
        };
        assert!(!sig.is_canonical().unwrap());
        assert!(
            sig.recover_canonical(DIGEST).is_err(),
            "strict policy refuses it"
        );

        let low = sig.normalized().unwrap();
        assert!(low.is_canonical().unwrap());
        assert_eq!(low.v, 28, "parity flips with s");
        // The twin authorises the same thing: both recover to the same key, or neither does.
        assert_eq!(
            sig.recover(DIGEST).ok(),
            low.recover(DIGEST).ok(),
            "a malleable twin recovers identically"
        );
    }

    /// The half-order constant above is written out by hand, so pin it to `alloy`'s own
    /// notion of the boundary rather than trusting the digits: `normalize_s` returns `None`
    /// exactly when `s` is already low.
    #[test]
    fn the_half_order_constant_is_the_real_boundary() {
        let at = EcdsaSignature::new(U256::from(1), SECP256K1_HALF_N, false);
        assert!(at.normalize_s().is_none(), "n/2 itself must count as low");

        let just_above =
            EcdsaSignature::new(U256::from(1), SECP256K1_HALF_N + U256::from(1), false);
        assert!(
            just_above.normalize_s().is_some(),
            "one above n/2 must count as high"
        );
    }

    #[test]
    fn normalising_a_canonical_signature_changes_nothing() {
        let sig = trivial();
        let same = sig.normalized().unwrap();
        assert_eq!((same.r, same.s, same.v), (sig.r, sig.s, sig.v));
    }

    /// The end-to-end shape: an action becomes a digest, and a signature over that digest
    /// identifies its signer. Uses a signature that cannot recover, so it asserts the wiring
    /// and the error rather than an address.
    #[test]
    fn a_digest_from_an_action_feeds_recovery() {
        let action = serde_json::json!({ "type": "activateOutcomeDeployer", "deactivate": null });
        let digest = agent_digest(
            Chain::Testnet,
            connection_id(&action, Context::new(1_755_530_000_000)).unwrap(),
        );
        // Whatever this resolves to, it must not be a panic or a malformed-input error.
        match trivial().verify(digest, Address::ZERO) {
            Err(Error::UnexpectedSigner { .. } | Error::Recovery) => {}
            other => panic!("expected recovery to resolve, got {other:?}"),
        }
    }
}
