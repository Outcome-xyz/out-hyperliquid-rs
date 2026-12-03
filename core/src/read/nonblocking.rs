//! The async `/info` client, for Tokio applications.

use std::{
    collections::BTreeSet,
    sync::Arc,
    time::{Duration, Instant},
};

use reqwest::Client;
use serde_json::Value;

use super::{
    AllPerpMetasRequest, DEFAULT_RESPONSE_LIMIT, Endpoint, Error, Hook, Observer, PerpDexsRequest,
    Request, TIMEOUT, live_perps, observe::read_result, parse_limited,
};

/// Async read client with a finite timeout and no automatic retries.
/// Shares every request type and response contract with [`InfoClient`](super::InfoClient).
#[derive(Debug, Clone)]
pub struct AsyncInfoClient {
    client: Client,
    endpoint: String,
    max_response_bytes: u64,
    hook: Hook,
}

impl AsyncInfoClient {
    /// Create a client for an `/info` URL.
    /// # Errors
    /// Returns a transport error if TLS/client setup fails.
    pub fn new(endpoint: impl Into<String>) -> Result<Self, Error> {
        Ok(Self {
            client: client(TIMEOUT)?,
            endpoint: endpoint.into(),
            max_response_bytes: DEFAULT_RESPONSE_LIMIT,
            hook: Hook::default(),
        })
    }

    /// Set a hard response-body limit. Defaults to 8 MiB; oversized reads fail.
    #[must_use]
    pub fn with_response_limit(mut self, max_bytes: u64) -> Self {
        self.max_response_bytes = max_bytes;
        self
    }

    /// Replace the default 15-second timeout, which covers connecting through reading the
    /// whole response.
    /// # Errors
    /// Returns a transport error if the client cannot be rebuilt.
    pub fn with_timeout(mut self, timeout: Duration) -> Result<Self, Error> {
        self.client = client(timeout)?;
        Ok(self)
    }

    /// Report every call to `observer`, for metrics or tracing.
    #[must_use]
    pub fn with_observer(mut self, observer: Arc<dyn Observer>) -> Self {
        self.hook = Hook::new(observer);
        self
    }

    /// Send any typed request.
    /// # Errors
    /// Returns HTTP errors, or the request's own decoding errors.
    pub async fn request<R: Request>(&self, request: &R) -> Result<R::Output, Error> {
        let started = Instant::now();
        let result = match self.send(&request.payload()).await {
            Ok(body) => request.decode(body),
            Err(error) => Err(error),
        };
        self.hook.emit(
            Endpoint::Info,
            request.kind(),
            read_result(&result),
            started.elapsed(),
        );
        result
    }

    /// Listed perp names across every dex, from `perpDexs` and `allPerpMetas`.
    /// # Errors
    /// Returns HTTP/JSON errors, or a protocol error if the two reads disagree.
    pub async fn live_perps(&self) -> Result<BTreeSet<String>, Error> {
        let dexs = self.request(&PerpDexsRequest).await?;
        let metas = self.request(&AllPerpMetasRequest).await?;
        live_perps(&dexs, &metas)
    }

    async fn send(&self, payload: &Value) -> Result<Value, Error> {
        let mut response = self
            .client
            .post(&self.endpoint)
            .json(payload)
            .send()
            .await?
            .error_for_status()?;
        if response
            .content_length()
            .is_some_and(|n| n > self.max_response_bytes)
        {
            return Err(Error::Protocol("response exceeds byte limit".into()));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            bytes.extend_from_slice(&chunk);
            if bytes.len() as u64 > self.max_response_bytes {
                return Err(Error::Protocol("response exceeds byte limit".into()));
            }
        }
        parse_limited(&bytes, self.max_response_bytes)
    }
}

fn client(timeout: Duration) -> Result<Client, reqwest::Error> {
    Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .build()
}
