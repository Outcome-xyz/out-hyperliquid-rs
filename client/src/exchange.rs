use std::{io::Read, time::Duration};

use alloy_primitives::{Address, B256};
use outcome_hip4_deployer::{DeployerActivation, OutcomeDeploy};
use outcome_hip4_signing::{Chain, Context, LowerAddress, Signature, l1_action_digest};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const LIMIT: u64 = 1024 * 1024;

/// Errors before signing, explicit rejection, or an unconfirmed submission.
#[derive(Debug, thiserror::Error)]
pub enum ExchangeError {
    /// Retail order inputs failed local validation.
    #[error("invalid order: {0}")]
    InvalidOrder(&'static str),
    /// An invalid builder configuration aborts placement of the entire batch.
    #[error("invalid builder: {0}")]
    InvalidBuilder(&'static str),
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
    Signer(#[source] Box<dyn std::error::Error + Send + Sync>),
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Request<'a, A> {
    action: &'a A,
    nonce: u64,
    signature: Signature,
    vault_address: Option<LowerAddress>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expires_after: Option<u64>,
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
enum Reply {
    Ok { response: Option<Value> },
    Err { response: Rejection },
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Rejection {
    Message(String),
    Detail { error: String },
}

/// Synchronous exchange client. Signed requests are never automatically retried.
#[derive(Clone)]
pub struct ExchangeClient {
    pub(crate) builder: Option<crate::trading::BuilderFee>,
    http: Client,
    endpoint: String,
    chain: Chain,
}

impl ExchangeClient {
    /// Use the official exchange URL for this network.
    /// # Errors
    /// Returns an error if the HTTP transport cannot be initialized.
    pub fn new(chain: Chain) -> Result<Self, ExchangeError> {
        let endpoint = match chain {
            Chain::Mainnet => "https://api.hyperliquid.xyz/exchange",
            Chain::Testnet => "https://api.hyperliquid-testnet.xyz/exchange",
        };
        Self::with_endpoint(chain, endpoint)
    }

    /// Use an explicit trusted exchange URL and signing network.
    /// # Errors
    /// Returns an error if the HTTP transport cannot be initialized.
    pub fn with_endpoint(chain: Chain, endpoint: impl Into<String>) -> Result<Self, ExchangeError> {
        let http = Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()
            .map_err(ExchangeError::Setup)?;
        Ok(Self {
            builder: None,
            http,
            chain,
            endpoint: endpoint.into(),
        })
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
        sign: impl FnOnce(B256) -> Result<Signature, Box<dyn std::error::Error + Send + Sync>>,
    ) -> Result<Value, ExchangeError> {
        action.revalidate()?;
        self.send(action, context, signer, sign)
    }

    /// Sign and submit a venue activation or deactivation.
    /// # Errors
    /// See [`ExchangeError`].
    pub fn submit_activation(
        &self,
        action: &DeployerActivation,
        context: Context,
        signer: Address,
        sign: impl FnOnce(B256) -> Result<Signature, Box<dyn std::error::Error + Send + Sync>>,
    ) -> Result<Value, ExchangeError> {
        self.send(action, context, signer, sign)
    }

    pub(crate) fn send<A: Serialize>(
        &self,
        action: &A,
        context: Context,
        signer: Address,
        sign: impl FnOnce(B256) -> Result<Signature, Box<dyn std::error::Error + Send + Sync>>,
    ) -> Result<Value, ExchangeError> {
        let reply = self.send_reply(action, context, signer, sign)?;
        reply
            .filter(|v| v.get("type").is_some_and(Value::is_string))
            .ok_or_else(|| ExchangeError::Unconfirmed {
                nonce: context.nonce,
                reason: "missing exchange response type".into(),
            })
    }

    pub(crate) fn send_reply<A: Serialize>(
        &self,
        action: &A,
        context: Context,
        signer: Address,
        sign: impl FnOnce(B256) -> Result<Signature, Box<dyn std::error::Error + Send + Sync>>,
    ) -> Result<Option<Value>, ExchangeError> {
        let response = self.send_envelope(action, context, signer, sign)?;
        if let Some(message) = response
            .as_ref()
            .and_then(|value| value.pointer("/data/statuses"))
            .and_then(Value::as_array)
            .and_then(|entries| {
                entries
                    .iter()
                    .find_map(|s| s.get("error").and_then(Value::as_str))
            })
        {
            return Err(ExchangeError::Rejected(message.to_owned()));
        }
        Ok(response)
    }

    pub(crate) fn send_envelope<A: Serialize>(
        &self,
        action: &A,
        context: Context,
        signer: Address,
        sign: impl FnOnce(B256) -> Result<Signature, Box<dyn std::error::Error + Send + Sync>>,
    ) -> Result<Option<Value>, ExchangeError> {
        let digest = l1_action_digest(action, context, self.chain)?;
        let signature = verified_signature(digest, signer, sign)?;
        let request = Request {
            action,
            nonce: context.nonce,
            signature,
            vault_address: context.vault.map(LowerAddress),
            expires_after: context.expires_after,
        };
        self.post_envelope(&request, context.nonce)
    }

    /// Approve a builder fee ceiling in tenths of a basis point using the master wallet.
    /// Zero revokes approval. Reconcile uncertain submissions with `InfoClient::max_builder_fee`.
    /// # Errors
    /// Returns signer, exchange rejection or unconfirmed submission errors.
    pub fn approve_builder_fee(
        &self,
        builder: Address,
        max_fee: u32,
        nonce: u64,
        owner: Address,
        sign: impl FnOnce(B256) -> Result<Signature, Box<dyn std::error::Error + Send + Sync>>,
    ) -> Result<(), ExchangeError> {
        let rate = if max_fee.is_multiple_of(1000) {
            format!("{}%", max_fee / 1000)
        } else {
            let percent = format!("{}.{:03}", max_fee / 1000, max_fee % 1000);
            format!("{}%", percent.trim_end_matches('0'))
        };
        let digest = outcome_hip4_signing::builder_fee_digest(self.chain, builder, &rate, nonce);
        let signature = verified_signature(digest, owner, sign)?;
        let action = serde_json::json!({"type":"approveBuilderFee","signatureChainId":self.chain.signature_chain_id(),
            "hyperliquidChain":self.chain.name(),"maxFeeRate":rate,"builder":LowerAddress(builder),"nonce":nonce});
        let reply = self.post_envelope(
            &serde_json::json!({"action":action,"nonce":nonce,"signature":signature}),
            nonce,
        )?;
        if reply
            .as_ref()
            .is_none_or(|v| v["type"] == "default" && v.get("data").is_none())
        {
            Ok(())
        } else {
            Err(ExchangeError::Unconfirmed {
                nonce,
                reason: "unexpected builder approval acknowledgement".into(),
            })
        }
    }

    fn post_envelope(
        &self,
        request: &impl Serialize,
        nonce: u64,
    ) -> Result<Option<Value>, ExchangeError> {
        let unknown = |reason| ExchangeError::Unconfirmed { nonce, reason };
        let response = self
            .http
            .post(&self.endpoint)
            .json(request)
            .send()
            .map_err(|e| unknown(e.to_string()))?;
        let status = response.status();
        let mut bytes = Vec::new();
        response
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| unknown(e.to_string()))?;
        if bytes.len() as u64 > LIMIT {
            return Err(unknown("response exceeds 1 MiB".into()));
        }
        match serde_json::from_slice::<Reply>(&bytes) {
            Ok(Reply::Ok { response }) if status.is_success() => Ok(response),
            Ok(Reply::Err {
                response: Rejection::Message(message) | Rejection::Detail { error: message },
            }) => Err(ExchangeError::Rejected(message)),
            _ => Err(unknown(format!(
                "unexpected exchange response (HTTP {status})"
            ))),
        }
    }
}

fn verified_signature(
    digest: B256,
    signer: Address,
    sign: impl FnOnce(B256) -> Result<Signature, Box<dyn std::error::Error + Send + Sync>>,
) -> Result<Signature, ExchangeError> {
    let signature = sign(digest).map_err(ExchangeError::Signer)?;
    let (r, s, odd) = signature.scalars()?;
    let signature = Signature::from_parts(
        &r.to_be_bytes::<32>(),
        &s.to_be_bytes::<32>(),
        u8::from(odd),
    )?;
    signature.verify(digest, signer)?;
    Ok(signature)
}
