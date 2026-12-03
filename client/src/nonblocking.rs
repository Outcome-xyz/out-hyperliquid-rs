//! The async exchange client, for Tokio applications.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use alloy_primitives::{Address, B256};
use outcome_hip4_core::read::{Endpoint, Observer, internal::Hook};
use outcome_hip4_deployer::{DeployerActivation, OutcomeDeploy};
use outcome_hip4_signing::{Chain, Context, Signature, l1_action_digest};
use reqwest::Client;
use serde::Serialize;
use serde_json::Value;

use crate::{
    ExchangeError,
    exchange::{
        ACTIVATION_KIND, LIMIT, SignerError, TIMEOUT, call_result, classify, deploy_kind, finish,
        send_failure, unconfirmed,
    },
    network,
};

fn http(timeout: Duration) -> Result<Client, ExchangeError> {
    Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()
        .map_err(ExchangeError::Setup)
}

/// Async exchange client. Shares signing, signer verification and reply classification
/// with [`ExchangeClient`](crate::ExchangeClient). Signed requests are never retried.
///
/// # Cancellation
///
/// Dropping a submission future (for example under `tokio::time::timeout` or `select!`)
/// after the request has been written leaves its outcome unknown, and no
/// [`ExchangeError::Unconfirmed`] is returned. Treat a dropped submission exactly like an
/// unconfirmed one: reconcile read-only before signing anything new for the same intent.
///
/// Cloning is cheap and shares the connection pool.
#[derive(Debug, Clone)]
pub struct AsyncExchangeClient {
    http: Client,
    endpoint: String,
    chain: Chain,
    hook: Hook,
}

impl AsyncExchangeClient {
    /// Use the official exchange URL for this network.
    /// # Errors
    /// Returns an error if the HTTP transport cannot be initialized.
    pub fn new(chain: Chain) -> Result<Self, ExchangeError> {
        Self::with_endpoint(chain, network::exchange_url(chain))
    }

    /// Use an explicit trusted exchange URL and signing network.
    /// # Errors
    /// Returns an error if the HTTP transport cannot be initialized.
    pub fn with_endpoint(chain: Chain, endpoint: impl Into<String>) -> Result<Self, ExchangeError> {
        Ok(Self {
            http: http(TIMEOUT)?,
            chain,
            endpoint: endpoint.into(),
            hook: Hook::default(),
        })
    }

    /// Replace the default 15-second timeout, which covers connecting through reading the
    /// whole response.
    /// # Errors
    /// Returns an error if the HTTP transport cannot be rebuilt.
    pub fn with_timeout(mut self, timeout: Duration) -> Result<Self, ExchangeError> {
        self.http = http(timeout)?;
        Ok(self)
    }

    /// Report every submission to `observer`, for metrics or tracing.
    #[must_use]
    pub fn with_observer(mut self, observer: Arc<dyn Observer>) -> Self {
        self.hook = Hook::new(observer);
        self
    }

    /// Revalidate a deployer action, sign its digest, verify the expected signer and POST once.
    /// `sign` is async, so a remote or custody signer can be awaited directly.
    /// # Errors
    /// See [`ExchangeError`]. An unconfirmed write may already have taken effect.
    pub async fn submit(
        &self,
        action: &OutcomeDeploy,
        context: Context,
        signer: Address,
        sign: impl AsyncFnOnce(B256) -> Result<Signature, SignerError>,
    ) -> Result<Value, ExchangeError> {
        action.revalidate()?;
        self.send(deploy_kind(action), action, context, signer, sign)
            .await
    }

    /// Submit a deployer action whose signature was produced earlier. The signature must
    /// recover to `signer` over this action, nonce and network, or nothing is sent.
    /// # Errors
    /// See [`ExchangeError`]. An unconfirmed write may already have taken effect.
    pub async fn submit_signed(
        &self,
        action: &OutcomeDeploy,
        context: Context,
        signer: Address,
        signature: Signature,
    ) -> Result<Value, ExchangeError> {
        self.submit(action, context, signer, async move |_| Ok(signature))
            .await
    }

    /// Sign and submit a venue activation or deactivation.
    /// # Errors
    /// See [`ExchangeError`].
    pub async fn submit_activation(
        &self,
        action: &DeployerActivation,
        context: Context,
        signer: Address,
        sign: impl AsyncFnOnce(B256) -> Result<Signature, SignerError>,
    ) -> Result<Value, ExchangeError> {
        self.send(ACTIVATION_KIND, action, context, signer, sign)
            .await
    }

    async fn send<A: Serialize>(
        &self,
        kind: &str,
        action: &A,
        context: Context,
        signer: Address,
        sign: impl AsyncFnOnce(B256) -> Result<Signature, SignerError>,
    ) -> Result<Value, ExchangeError> {
        let digest = l1_action_digest(action, context, self.chain)?;
        let signature = sign(digest).await.map_err(ExchangeError::Signer)?;
        let request = finish(action, context, digest, signer, &signature)?;
        let started = Instant::now();
        let mut timed_out = false;
        let result = match self.http.post(&self.endpoint).json(&request).send().await {
            Err(error) => {
                timed_out = error.is_timeout();
                Err(send_failure(context.nonce, &error))
            }
            Ok(mut response) => {
                let status = response.status();
                let mut bytes = Vec::new();
                let mut failed = None;
                loop {
                    match response.chunk().await {
                        Ok(Some(chunk)) => {
                            bytes.extend_from_slice(&chunk);
                            if bytes.len() as u64 > LIMIT {
                                break;
                            }
                        }
                        Ok(None) => break,
                        Err(error) => {
                            timed_out = error.is_timeout();
                            failed = Some(error);
                            break;
                        }
                    }
                }
                match failed {
                    Some(error) => Err(unconfirmed(context.nonce, error.to_string())),
                    None => classify(status, &bytes, context.nonce),
                }
            }
        };
        self.hook.emit(
            Endpoint::Exchange,
            kind,
            call_result(&result, timed_out),
            started.elapsed(),
        );
        result
    }
}
