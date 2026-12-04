//! Venue names.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::deployer::Error;

/// Shortest permitted venue name.
pub const VENUE_NAME_MIN: usize = 2;
/// Longest permitted venue name.
pub const VENUE_NAME_MAX: usize = 4;

/// A deployer's venue: two to four lowercase letters.
///
/// Globally unique across every deployer including deactivated ones, never released once
/// claimed, and sharing a namespace with perp DEXes — so `spot` and any live HIP-3 DEX name
/// are taken. Only `spot` can be refused locally; a DEX collision needs a `perpDexs` lookup.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Venue(String);

impl Venue {
    /// Normalises (trim, lowercase) and validates a venue name.
    ///
    /// # Errors
    ///
    /// Returns [`Error::VenueName`] when the name is empty, is not 2–4 ASCII letters, or is
    /// the reserved name `spot`.
    pub fn new(raw: &str) -> Result<Self, Error> {
        let name = raw.trim().to_lowercase();
        let problem = if name.is_empty() {
            Some("a venue name is required")
        } else if name.len() < VENUE_NAME_MIN
            || name.len() > VENUE_NAME_MAX
            || !name.bytes().all(|b| b.is_ascii_lowercase())
        {
            Some("2 to 4 lowercase letters (a to z)")
        } else if name == "spot" {
            Some("`spot` is reserved")
        } else {
            None
        };
        match problem {
            Some(problem) => Err(Error::VenueName {
                value: raw.to_owned(),
                problem,
            }),
            None => Ok(Self(name)),
        }
    }

    /// The normalised name as it reaches the wire.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl core::fmt::Display for Venue {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for Venue {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Venue {
    /// Validates in full. A venue's rules depend on nothing outside the string, so there is
    /// no reason to admit an invalid one and re-check it later.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::new(&raw).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_normalised() {
        assert_eq!(Venue::new("ZZZ").unwrap().as_str(), "zzz");
        assert_eq!(Venue::new("  ab  ").unwrap().as_str(), "ab");
    }

    #[test]
    fn bad_names_are_refused() {
        for bad in [
            "", "a", "abcde", "ab1", "a-b", "spot", "SPOT", "ab cd", "åb",
        ] {
            assert!(Venue::new(bad).is_err(), "{bad:?} should be refused");
        }
    }
}
