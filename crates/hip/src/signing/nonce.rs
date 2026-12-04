//! Nonces that satisfy the exchange's rules.
//!
//! Hyperliquid tracks nonces per signer: the account's address when it signs, or the API
//! wallet's address when an agent signs. A nonce must be within two days before and one day
//! after the block time in milliseconds, must be larger than the smallest of the signer's
//! 100 highest nonces, and can never be reused.

use core::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Issues strictly increasing millisecond nonces for one signer.
///
/// Each nonce is the current Unix time in milliseconds, or one more than the previous nonce
/// if the clock has not moved on. It is safe to share between threads, for example behind
/// an `Arc`. Use one counter per signer, and one signer per process: two processes signing
/// with the same key can still collide.
///
/// ```
/// use outcome_hip::signing::{Context, NonceCounter};
///
/// let nonces = NonceCounter::new();
/// let first = nonces.next();
/// assert!(nonces.next() > first);
/// let context = Context::new(nonces.next());
/// ```
#[derive(Debug, Default)]
pub struct NonceCounter {
    last: AtomicU64,
}

impl NonceCounter {
    /// A counter that starts at the current time.
    #[must_use]
    pub const fn new() -> Self {
        Self::after(0)
    }

    /// A counter whose next nonce is greater than `last`. Use it to resume after a
    /// restart, if this process may have issued nonces ahead of the clock (more than one
    /// per millisecond).
    #[must_use]
    pub const fn after(last: u64) -> Self {
        Self {
            last: AtomicU64::new(last),
        }
    }

    /// The next nonce.
    ///
    /// # Panics
    ///
    /// Panics if the last nonce was `u64::MAX`. Use [`Self::try_next`] when
    /// resuming from an untrusted persisted value.
    #[must_use]
    pub fn next(&self) -> u64 {
        self.try_next().expect("nonce counter exhausted")
    }

    /// Returns the next nonce, or `None` if every larger value is exhausted.
    #[must_use]
    pub fn try_next(&self) -> Option<u64> {
        self.next_at(now_ms())
    }

    /// The most recent nonce issued, or the starting value if none has been issued yet.
    /// Persist it to resume with [`NonceCounter::after`].
    #[must_use]
    pub fn last(&self) -> u64 {
        self.last.load(Ordering::Acquire)
    }

    fn next_at(&self, now: u64) -> Option<u64> {
        let mut previous = self.last.load(Ordering::Acquire);
        loop {
            let next = now.max(previous.checked_add(1)?);
            match self.last.compare_exchange_weak(
                previous,
                next,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Some(next),
                Err(current) => previous = current,
            }
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

#[cfg(test)]
mod tests {
    use super::NonceCounter;

    #[test]
    fn follows_the_clock_and_never_repeats() {
        let nonces = NonceCounter::new();
        assert_eq!(nonces.next_at(1_000), Some(1_000));
        assert_eq!(nonces.next_at(1_000), Some(1_001));
        assert_eq!(nonces.next_at(1_000), Some(1_002));
        assert_eq!(nonces.next_at(5_000), Some(5_000));
        // A clock that steps back does not take the nonce with it.
        assert_eq!(nonces.next_at(4_000), Some(5_001));
        assert_eq!(nonces.last(), 5_001);
    }

    #[test]
    fn resumes_after_a_persisted_nonce() {
        let nonces = NonceCounter::after(9_000);
        assert_eq!(nonces.next_at(1_000), Some(9_001));
        assert!(NonceCounter::new().next() > 1_700_000_000_000);
    }

    #[test]
    fn exhaustion_never_reissues_the_last_nonce() {
        let counter = NonceCounter::after(u64::MAX - 1);
        assert_eq!(counter.try_next(), Some(u64::MAX));
        assert_eq!(counter.try_next(), None);
        assert_eq!(counter.last(), u64::MAX);
    }

    #[test]
    fn unique_across_threads() {
        use std::{collections::HashSet, sync::Arc, thread};
        let nonces = Arc::new(NonceCounter::new());
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let nonces = Arc::clone(&nonces);
                thread::spawn(move || (0..1_000).map(|_| nonces.next()).collect::<Vec<_>>())
            })
            .collect();
        let all: Vec<u64> = handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect();
        assert_eq!(all.iter().collect::<HashSet<_>>().len(), all.len());
    }
}
