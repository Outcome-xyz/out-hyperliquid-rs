use std::{
    io::Read,
    sync::Arc,
    time::{Duration, Instant},
};

use alloy_primitives::{Address, B256};
use outcome_hip4_core::read::{Call, CallResult, Endpoint, Observer};
use outcome_hip4_deployer::{DeployerActivation, OutcomeDeploy};
use outcome_hip4_signing::{Chain, Context, LowerAddress, Signature, l1_action_digest};
use reqwest::{StatusCode, blocking::Client};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::network;

pub(crate) const LIMIT: u64 = 1024 * 1024;
pub(crate) const TIMEOUT: Duration = Duration::from_secs(15);

/// A boxed signing callback error.
pub type SignerError = Box<dyn std::error::Error + Send + Sync>;

/// Errors before signing, explicit rejection, or an unconfirmed submission.
#[derive(Debug, thiserror::Error)]
pub enum ExchangeError {
    /// Retail order inputs failed local validation.
    #[error("invalid order: {0}")]
    InvalidOrder(&'static str),
    /// HTTP client setup failed before any submission.
    #[error("client setup: {0}")]
    Setup(reqwest::Error),
    /// Action validation failed before the signer was called.
    #[error(transparent)]
    InvalidAction(#[from] outcome_hip4_deployer::Error),
    /// Encoding or checking the signature failed before submission.
    #[error(transparent)]
    Signing(#[from] outcome_hip4_signing::Error),
    /// The caller's signer declined or failed.
    #[error("signer: {0}")]
    Signer(#[source] SignerError),
    /// Hyperliquid explicitly rejected the request.
    #[error("exchange rejected the action: {0}")]
    Rejected(String),
    /// Transmission or response failed; reconcile state before sending another action.
    #[error("submission with nonce {nonce} is unconfirmed: {reason}")]
    Unconfirmed {
        /// Submitted nonce.
        nonce: u64,
        /// Transport or protocol diagnostic.
        reason: String,
    },
}

/// How an accepted deploy names the new outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DeployAcceptance {
    /// The response carried the new outcome's index.
    Typed(u64),
    /// Accepted without an identity (`"type":"default"`). Find the outcome in `outcomeMeta`.
    Untyped,
}

/// Reads the identity an accepted deploy response carries, given the payload returned by
/// [`ExchangeClient::submit`]. Anything without a valid outcome index is
/// [`DeployAcceptance::Untyped`]: the action was accepted, so reconcile read-only.
#[must_use]
pub fn deploy_acceptance(response: &Value) -> DeployAcceptance {
    if response.get("type").and_then(Value::as_str) == Some("outcomeDeploy")
        && let Some(outcome) = response
            .pointer("/data/outcome")
            .and_then(Value::as_u64)
            .filter(|outcome| *outcome > 0)
    {
        return DeployAcceptance::Typed(outcome);
    }
    DeployAcceptance::Untyped
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Request<'a, A> {
    action: &'a A,
    nonce: u64,
    signature: Signature,
    vault_address: Option<LowerAddress>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expires_after: Option<u64>,
}

#[derive(Deserialize)]
#[serde(tag = "status", content = "response", rename_all = "lowercase")]
enum Reply {
    Ok(Value),
    Err(String),
}

/// Signs `action`, checks the signature recovers to `signer`, and builds the request body.
pub(crate) fn prepare<A: Serialize>(
    action: &A,
    context: Context,
    chain: Chain,
    signer: Address,
    sign: impl FnOnce(B256) -> Result<Signature, SignerError>,
) -> Result<Request<'_, A>, ExchangeError> {
    let digest = l1_action_digest(action, context, chain)?;
    let signature = sign(digest).map_err(ExchangeError::Signer)?;
    let (r, s, odd) = signature.scalars()?;
    let signature = Signature::from_parts(
        &r.to_be_bytes::<32>(),
        &s.to_be_bytes::<32>(),
        u8::from(odd),
    )?;
    signature.verify(digest, signer)?;
    Ok(Request {
        action,
        nonce: context.nonce,
        signature,
        vault_address: context.vault.map(LowerAddress),
        expires_after: context.expires_after,
    })
}

/// Interprets an exchange reply. Only an explicit `err` or a per-order error is a rejection;
/// anything unreadable is unconfirmed, because the action may already have applied.
pub(crate) fn classify(
    status: StatusCode,
    bytes: &[u8],
    nonce: u64,
) -> Result<Value, ExchangeError> {
    if bytes.len() as u64 > LIMIT {
        return Err(unconfirmed(nonce, "response exceeds 1 MiB".into()));
    }
    match serde_json::from_slice::<Reply>(bytes) {
        Ok(Reply::Ok(value))
            if status.is_success() && value.get("type").is_some_and(Value::is_string) =>
        {
            if let Some(message) = value
                .pointer("/data/statuses")
                .and_then(Value::as_array)
                .and_then(|entries| {
                    entries
                        .iter()
                        .find_map(|s| s.get("error").and_then(Value::as_str))
                })
            {
                return Err(ExchangeError::Rejected(message.to_owned()));
            }
            Ok(value)
        }
        Ok(Reply::Err(message)) => Err(ExchangeError::Rejected(message)),
        _ => Err(unconfirmed(
            nonce,
            format!("unexpected exchange response (HTTP {status})"),
        )),
    }
}

pub(crate) fn unconfirmed(nonce: u64, reason: String) -> ExchangeError {
    ExchangeError::Unconfirmed { nonce, reason }
}

/// Whether a body-read failure was the client timeout.
pub(crate) fn io_timed_out(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::TimedOut
        || error
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<reqwest::Error>())
            .is_some_and(reqwest::Error::is_timeout)
}

/// The metric label for a finished submission.
pub(crate) fn call_result<T>(result: &Result<T, ExchangeError>, timed_out: bool) -> CallResult {
    match result {
        Ok(_) => CallResult::Success,
        Err(ExchangeError::Rejected(_)) => CallResult::Rejected,
        Err(_) if timed_out => CallResult::Timeout,
        Err(_) => CallResult::Failed,
    }
}

/// The observer kind for a deployer action: its operation, so register and settle differ.
pub(crate) fn deploy_kind(action: &OutcomeDeploy) -> &'static str {
    action.operation.name()
}

/// The observer kind for a venue activation.
pub(crate) const ACTIVATION_KIND: &str = "activateOutcomeDeployer";

/// A shared optional observer for submissions, printable for `Debug`.
#[derive(Clone, Default)]
pub(crate) struct Hook(Option<Arc<dyn Observer>>);

impl Hook {
    pub(crate) fn new(observer: Arc<dyn Observer>) -> Self {
        Self(Some(observer))
    }

    pub(crate) fn emit(&self, kind: &str, result: CallResult, started: Instant) {
        if let Some(observer) = &self.0 {
            observer.on_call(&Call::new(
                Endpoint::Exchange,
                kind,
                result,
                started.elapsed(),
            ));
        }
    }
}

impl std::fmt::Debug for Hook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() {
            "Hook(set)"
        } else {
            "Hook(none)"
        })
    }
}

fn http(timeout: Duration) -> Result<Client, ExchangeError> {
    Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()
        .map_err(ExchangeError::Setup)
}

/// Synchronous exchange client. Signed requests are never automatically retried.
#[derive(Debug)]
pub struct ExchangeClient {
    http: Client,
    endpoint: String,
    chain: Chain,
    hook: Hook,
}

impl ExchangeClient {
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
    /// The caller allocates the nonce and can supply a hardware or remote signer.
    /// Returns the exchange's response payload.
    /// # Errors
    /// See [`ExchangeError`]. An unconfirmed write may already have taken effect.
    pub fn submit(
        &self,
        action: &OutcomeDeploy,
        context: Context,
        signer: Address,
        sign: impl FnOnce(B256) -> Result<Signature, SignerError>,
    ) -> Result<Value, ExchangeError> {
        action.revalidate()?;
        self.send_then(deploy_kind(action), action, context, signer, sign, Ok)
    }

    /// Submit a deployer action whose signature was produced earlier, for example by a
    /// custody signer in a separate approval step. The signature must recover to `signer`
    /// over this action, nonce and network, or nothing is sent.
    /// # Errors
    /// See [`ExchangeError`]. An unconfirmed write may already have taken effect.
    pub fn submit_signed(
        &self,
        action: &OutcomeDeploy,
        context: Context,
        signer: Address,
        signature: Signature,
    ) -> Result<Value, ExchangeError> {
        self.submit(action, context, signer, move |_| Ok(signature))
    }

    /// Sign and submit a venue activation or deactivation.
    /// # Errors
    /// See [`ExchangeError`].
    pub fn submit_activation(
        &self,
        action: &DeployerActivation,
        context: Context,
        signer: Address,
        sign: impl FnOnce(B256) -> Result<Signature, SignerError>,
    ) -> Result<Value, ExchangeError> {
        self.send_then(ACTIVATION_KIND, action, context, signer, sign, Ok)
    }

    /// Signs, POSTs once, then lets `interpret` check the accepted reply. The observer sees
    /// the final result, so a reply that fails interpretation is not counted as a success.
    pub(crate) fn send_then<A: Serialize, T>(
        &self,
        kind: &str,
        action: &A,
        context: Context,
        signer: Address,
        sign: impl FnOnce(B256) -> Result<Signature, SignerError>,
        interpret: impl FnOnce(Value) -> Result<T, ExchangeError>,
    ) -> Result<T, ExchangeError> {
        let request = prepare(action, context, self.chain, signer, sign)?;
        let started = Instant::now();
        let mut timed_out = false;
        let result = match self.http.post(&self.endpoint).json(&request).send() {
            Err(error) => {
                timed_out = error.is_timeout();
                Err(unconfirmed(context.nonce, error.to_string()))
            }
            Ok(response) => {
                let status = response.status();
                let mut bytes = Vec::new();
                match response.take(LIMIT + 1).read_to_end(&mut bytes) {
                    Ok(_) => classify(status, &bytes, context.nonce),
                    Err(error) => {
                        timed_out = io_timed_out(&error);
                        Err(unconfirmed(context.nonce, error.to_string()))
                    }
                }
            }
        }
        .and_then(interpret);
        self.hook
            .emit(kind, call_result(&result, timed_out), started);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn deploy_acceptance_reads_typed_identity_only_when_valid() {
        assert_eq!(
            deploy_acceptance(&json!({"type":"outcomeDeploy","data":{"outcome":16638}})),
            DeployAcceptance::Typed(16638)
        );
        assert_eq!(
            deploy_acceptance(&json!({"type":"default"})),
            DeployAcceptance::Untyped
        );
        assert_eq!(
            deploy_acceptance(&json!({"type":"outcomeDeploy","data":{"outcome":"1"}})),
            DeployAcceptance::Untyped
        );
        assert_eq!(
            deploy_acceptance(&json!({"type":"outcomeDeploy","data":{"outcome":0}})),
            DeployAcceptance::Untyped
        );
        assert_eq!(
            deploy_acceptance(&json!({"type":"outcomeDeploy"})),
            DeployAcceptance::Untyped
        );
        assert_eq!(
            deploy_acceptance(&json!({"type":"outcomeDeploy","data":{"outcome":16638.0}})),
            DeployAcceptance::Untyped
        );
    }

    #[test]
    fn classify_separates_rejection_from_unconfirmed() {
        assert!(
            classify(
                StatusCode::OK,
                br#"{"status":"ok","response":{"type":"default"}}"#,
                1
            )
            .is_ok()
        );
        assert!(matches!(
            classify(StatusCode::OK, br#"{"status":"err","response":"bad"}"#, 1),
            Err(ExchangeError::Rejected(m)) if m == "bad"
        ));
        assert!(matches!(
            classify(StatusCode::BAD_REQUEST, b"not json", 1),
            Err(ExchangeError::Unconfirmed { nonce: 1, .. })
        ));
        assert!(matches!(
            classify(StatusCode::INTERNAL_SERVER_ERROR, b"", 2),
            Err(ExchangeError::Unconfirmed { nonce: 2, .. })
        ));
    }
}
