//! Async outcome reads.
use super::{
    AllPerpMetasRequest, Arc, BTreeSet, Duration, Error, Observer, PerpDexsRequest, Request,
    live_perps,
};
/// HIP-4 market and account info client.
#[derive(Debug, Clone)]
pub struct AsyncInfoClient(outcome_hyperliquid::info::AsyncInfoClient);

impl std::ops::Deref for AsyncInfoClient {
    type Target = outcome_hyperliquid::info::AsyncInfoClient;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl AsyncInfoClient {
    /// Create a client for an `/info` URL.
    /// # Errors
    /// Returns a transport error if TLS/client setup fails.
    pub fn new(endpoint: impl Into<String>) -> Result<Self, Error> {
        Ok(Self(outcome_hyperliquid::info::AsyncInfoClient::new(
            endpoint,
        )?))
    }

    /// Set a hard response-body limit. Defaults to 8 MiB; oversized reads fail.
    #[must_use]
    pub fn with_response_limit(self, max_bytes: u64) -> Self {
        Self(self.0.with_response_limit(max_bytes))
    }

    /// Replace the default 15-second timeout, which covers connecting through reading the
    /// whole response.
    /// # Errors
    /// Returns a transport error if the client cannot be rebuilt.
    pub fn with_timeout(self, timeout: Duration) -> Result<Self, Error> {
        Ok(Self(self.0.with_timeout(timeout)?))
    }

    /// Report every call to `observer`, for metrics or tracing.
    #[must_use]
    pub fn with_observer(self, observer: Arc<dyn Observer>) -> Self {
        Self(self.0.with_observer(observer))
    }

    /// Execute a typed info read.
    /// # Errors
    /// Returns transport and request decoding errors.
    pub async fn request<R: Request>(&self, request: &R) -> Result<R::Output, Error> {
        self.0.read(&request.payload(), |v| request.decode(v)).await
    }
    /// Listed perp names across every dex, from `perpDexs` and `allPerpMetas`.
    /// # Errors
    /// Returns HTTP/JSON errors, or a protocol error if the two reads disagree.
    pub async fn live_perps(&self) -> Result<BTreeSet<String>, Error> {
        let dexs = self.request(&PerpDexsRequest).await?;
        let metas = self.request(&AllPerpMetasRequest).await?;
        live_perps(&dexs, &metas)
    }
}
