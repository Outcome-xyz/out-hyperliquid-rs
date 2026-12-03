//! The async exchange client, for Tokio applications.

use std::{sync::Arc, time::Instant};

use alloy_primitives::{Address, B256};
use outcome_hip4_core::read::Observer;
use outcome_hip4_deployer::{DeployerActivation, OutcomeDeploy};
use outcome_hip4_signing::{Chain, Context, Signature};
use reqwest::Client;
use serde::Serialize;
use serde_json::Value;

use crate::{
    ExchangeError,
    exchange::{Hook, LIMIT, SignerError, TIMEOUT, classify, prepare, unconfirmed},
    network,
};

/// Async exchange client. Shares signing, signer verification and reply classification
/// with [`ExchangeClient`](crate::ExchangeClient). Signed requests are never retried.
#[derive(Debug)]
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
        let http = Client::builder()
            .timeout(TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()
            .map_err(ExchangeError::Setup)?;
        Ok(Self {
            http,
            chain,
            endpoint: endpoint.into(),
            hook: Hook::default(),
        })
    }

    /// Report every submission to `observer`, for metrics or tracing.
    #[must_use]
    pub fn with_observer(mut self, observer: Arc<dyn Observer>) -> Self {
        self.hook = Hook::new(observer);
        self
    }

    /// Revalidate a deployer action, sign its digest, verify the expected signer and POST once.
    /// # Errors
    /// See [`ExchangeError`]. An unconfirmed write may already have taken effect.
    pub async fn submit(
        &self,
        action: &OutcomeDeploy,
        context: Context,
        signer: Address,
        sign: impl FnOnce(B256) -> Result<Signature, SignerError>,
    ) -> Result<Value, ExchangeError> {
        action.revalidate()?;
        self.send(action, context, signer, sign).await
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
        self.submit(action, context, signer, move |_| Ok(signature))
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
        sign: impl FnOnce(B256) -> Result<Signature, SignerError>,
    ) -> Result<Value, ExchangeError> {
        self.send(action, context, signer, sign).await
    }

    async fn send<A: Serialize>(
        &self,
        action: &A,
        context: Context,
        signer: Address,
        sign: impl FnOnce(B256) -> Result<Signature, SignerError>,
    ) -> Result<Value, ExchangeError> {
        let request = prepare(action, context, self.chain, signer, sign)?;
        let started = Instant::now();
        let mut timed_out = false;
        let result = match self.http.post(&self.endpoint).json(&request).send().await {
            Err(error) => {
                timed_out = error.is_timeout();
                Err(unconfirmed(context.nonce, error.to_string()))
            }
            Ok(mut response) => {
                let status = response.status();
                let mut bytes = Vec::new();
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
                            bytes.clear();
                            break;
                        }
                    }
                }
                classify(status, &bytes, context.nonce)
            }
        };
        self.hook.emit(action, &result, timed_out, started);
        result
    }
}
