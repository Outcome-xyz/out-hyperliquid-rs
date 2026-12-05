//! Bounded blocking body reads, shared by every blocking client.
//!
//! reqwest's blocking timeout restarts for the headers and for every `read`, so a server
//! that trickles bytes could hold a call open far past it. Reading here stops once the
//! caller's deadline passes, which bounds a call to at most twice its timeout.

use std::{
    io::{self, Read},
    time::Instant,
};

/// Why a bounded body read stopped early.
#[derive(Debug)]
pub enum BodyFailure {
    /// The body exceeded the byte limit.
    TooLarge,
    /// The deadline passed, or the transport timed out.
    Timeout,
    /// The transport failed.
    Transport(io::Error),
}

/// Whether an I/O error is a transport timeout.
#[must_use]
pub fn io_timed_out(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::TimedOut
        || error
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<reqwest::Error>())
            .is_some_and(reqwest::Error::is_timeout)
}

/// Reads `body` to the end, failing past `max` bytes or after `deadline`. When `expected`
/// (the Content-Length) is known, a body that has fully arrived is returned even if the
/// deadline passed while its last bytes were in flight.
/// # Errors
/// Returns the [`BodyFailure`] that stopped the read.
pub fn read_capped(
    mut body: impl Read,
    max: u64,
    deadline: Instant,
    expected: Option<u64>,
) -> Result<Vec<u8>, BodyFailure> {
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        match body.read(&mut chunk) {
            Ok(0) => return Ok(bytes),
            Ok(n) => {
                if n as u64 > max.saturating_sub(bytes.len() as u64) {
                    return Err(BodyFailure::TooLarge);
                }
                bytes.extend_from_slice(&chunk[..n]);
                if expected == Some(bytes.len() as u64) {
                    return Ok(bytes);
                }
                // Checked after data rather than before each read, so an empty or already
                // complete body is never reported as a timeout. A body still arriving at the
                // deadline is, which fails safe as unconfirmed.
                if Instant::now() >= deadline {
                    return Err(BodyFailure::Timeout);
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) if io_timed_out(&error) => return Err(BodyFailure::Timeout),
            Err(error) => return Err(BodyFailure::Transport(error)),
        }
    }
}

/// Reads an async body to the end. `Ok(None)` when it exceeds `max` bytes; the client's
/// own timeout bounds the whole read.
/// # Errors
/// Returns the transport error that stopped the read.
#[cfg(feature = "async")]
pub async fn read_capped_async(
    response: &mut reqwest::Response,
    max: u64,
) -> Result<Option<Vec<u8>>, reqwest::Error> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if chunk.len() as u64 > max.saturating_sub(bytes.len() as u64) {
            return Ok(None);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn stops_at_the_limit_and_the_deadline() {
        let later = Instant::now() + Duration::from_secs(5);
        assert_eq!(read_capped(&b"abc"[..], 3, later, None).unwrap(), b"abc");
        assert!(matches!(
            read_capped(&b"abcd"[..], 3, later, None),
            Err(BodyFailure::TooLarge)
        ));
        assert_eq!(read_capped(&b""[..], 3, Instant::now(), None).unwrap(), b"");
        assert!(matches!(
            read_capped(&b"abc"[..], 3, Instant::now(), None),
            Err(BodyFailure::Timeout)
        ));
        assert_eq!(
            read_capped(&b"abc"[..], 3, Instant::now(), Some(3)).unwrap(),
            b"abc",
            "a complete body is never a timeout"
        );
    }
}
