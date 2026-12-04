//! A hook for metrics and tracing around every HTTP call the clients make.

use std::{fmt, sync::Arc, time::Duration};

/// Which Hyperliquid endpoint a call went to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Endpoint {
    /// Read-only `/info`.
    Info,
    /// Signed `/exchange`.
    Exchange,
}

/// How a call ended, coarse enough for a metric label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CallResult {
    /// The response matched the contract.
    Success,
    /// The exchange explicitly refused the request.
    Rejected,
    /// The request timed out.
    Timeout,
    /// Transport, HTTP status or decoding failed.
    Failed,
}

impl CallResult {
    /// A stable lowercase label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Rejected => "rejected",
            Self::Timeout => "timeout",
            Self::Failed => "failed",
        }
    }
}

/// One completed call.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct Call<'a> {
    /// The endpoint.
    pub endpoint: Endpoint,
    /// What was called: the `/info` request type (`outcomeMeta`), the deployer operation
    /// (`settleOutcome`, `registerQuestionFromTemplate`), or the exchange action type
    /// (`order`, `cancelByCloid`, `activateOutcomeDeployer`).
    pub kind: &'a str,
    /// How it ended.
    pub result: CallResult,
    /// Wall time from send to decoded response.
    pub elapsed: Duration,
}

impl<'a> Call<'a> {
    /// Describes one completed call. Public so other transports can report the same shape.
    #[must_use]
    pub const fn new(
        endpoint: Endpoint,
        kind: &'a str,
        result: CallResult,
        elapsed: Duration,
    ) -> Self {
        Self {
            endpoint,
            kind,
            result,
            elapsed,
        }
    }
}

/// Receives every completed call. Implementations must be cheap. A panic inside
/// `on_call` is caught and discarded so it cannot lose the call's result, unless the
/// application is built with `panic = "abort"`.
///
/// An async call whose future is dropped mid-flight reports nothing, even if its request
/// was already sent.
pub trait Observer: Send + Sync {
    /// Called once per HTTP call, after the response is decoded or the call fails.
    fn on_call(&self, call: &Call<'_>);
}

/// A shared, optional observer that clients can clone and print.
#[doc(hidden)]
#[derive(Clone, Default)]
pub struct Hook(Option<Arc<dyn Observer>>);

impl Hook {
    /// Wraps an observer.
    #[must_use]
    pub fn new(observer: Arc<dyn Observer>) -> Self {
        Self(Some(observer))
    }

    /// Reports one call, if an observer is set.
    pub fn emit(&self, endpoint: Endpoint, kind: &str, result: CallResult, elapsed: Duration) {
        if let Some(observer) = &self.0 {
            let call = Call {
                endpoint,
                kind,
                result,
                elapsed,
            };
            // A metrics bug must never cost the caller the result of a signed write.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                observer.on_call(&call);
            }));
        }
    }
}

impl fmt::Debug for Hook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0.is_some() {
            "Hook(set)"
        } else {
            "Hook(none)"
        })
    }
}

pub(crate) fn read_result<T>(result: &Result<T, super::Error>) -> CallResult {
    match result {
        Ok(_) => CallResult::Success,
        Err(super::Error::Timeout) => CallResult::Timeout,
        Err(_) => CallResult::Failed,
    }
}
