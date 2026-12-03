//! Approvals the account's own wallet signs: `approveAgent` and `approveBuilderFee`.
//!
//! These are user-signed actions, not agent actions. The wallet signs an EIP-712 digest
//! of a `HyperliquidTransaction:*` message under the `HyperliquidSignTransaction` domain,
//! and the request posts the action JSON with that signature. An agent key never signs
//! them, so [`crate::AgentAction::from_json`] does not read them and they have no
//! `Deserialize`: the app builds them here and posts what this crate writes.

use alloy_primitives::{Address, B256};
use outcome_hip4_signing::{Chain, LowerAddress, TypedField, TypedValue, user_signed_digest};
use serde::Serialize;

use crate::Error;
use crate::error::echoed;

wire_tag!(
    /// `"approveAgent"`.
    ApproveAgentTag,
    "approveAgent"
);
wire_tag!(
    /// `"approveBuilderFee"`.
    ApproveBuilderFeeTag,
    "approveBuilderFee"
);

/// The EIP-712 primary type of an agent approval.
const APPROVE_AGENT_TYPE: &str = "HyperliquidTransaction:ApproveAgent";
/// The EIP-712 primary type of a builder fee approval.
const APPROVE_BUILDER_FEE_TYPE: &str = "HyperliquidTransaction:ApproveBuilderFee";

/// The `approveAgent` action: `{type, signatureChainId, hyperliquidChain, agentAddress,
/// agentName, nonce}`.
///
/// Lets the agent address place and cancel orders for the account; it cannot withdraw.
/// The wallet signs [`ApproveAgent::digest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApproveAgent {
    #[serde(rename = "type")]
    kind: ApproveAgentTag,
    signature_chain_id: &'static str,
    hyperliquid_chain: &'static str,
    agent_address: LowerAddress,
    agent_name: String,
    nonce: u64,
    #[serde(skip)]
    chain: Chain,
}

impl ApproveAgent {
    /// Approves `agent` under `agent_name`, for `chain`, with the request nonce `nonce`
    /// (milliseconds; the caller makes it).
    ///
    /// The name is taken as given. An empty name approves the unnamed agent; re-approving
    /// a name replaces the agent that held it. A name ending in `valid_until <ms>` sets
    /// when the approval lapses; the exchange reads that suffix, this crate does not.
    #[must_use]
    pub fn new(chain: Chain, agent: Address, agent_name: &str, nonce: u64) -> Self {
        Self {
            kind: ApproveAgentTag,
            signature_chain_id: chain.signature_chain_id(),
            hyperliquid_chain: chain.name(),
            agent_address: LowerAddress(agent),
            agent_name: agent_name.to_owned(),
            nonce,
            chain,
        }
    }

    /// The network the approval is for.
    #[must_use]
    pub fn chain(&self) -> Chain {
        self.chain
    }

    /// The agent address being approved.
    #[must_use]
    pub fn agent_address(&self) -> Address {
        self.agent_address.0
    }

    /// The agent name, as given.
    #[must_use]
    pub fn agent_name(&self) -> &str {
        &self.agent_name
    }

    /// The request nonce.
    #[must_use]
    pub fn nonce(&self) -> u64 {
        self.nonce
    }

    /// The EIP-712 digest the wallet signs: `HyperliquidTransaction:ApproveAgent(string
    /// hyperliquidChain,address agentAddress,string agentName,uint64 nonce)` under the
    /// `HyperliquidSignTransaction` domain with this action's `signatureChainId`.
    ///
    /// # Errors
    ///
    /// [`Error::Signing`] if the signing layer refuses the chain id; it does not for the
    /// two ids [`Chain`] gives.
    pub fn digest(&self) -> Result<B256, Error> {
        Ok(user_signed_digest(
            self.signature_chain_id,
            APPROVE_AGENT_TYPE,
            &[
                TypedField {
                    name: "hyperliquidChain",
                    value: TypedValue::String(self.hyperliquid_chain),
                },
                TypedField {
                    name: "agentAddress",
                    value: TypedValue::Address(self.agent_address.0),
                },
                TypedField {
                    name: "agentName",
                    value: TypedValue::String(&self.agent_name),
                },
                TypedField {
                    name: "nonce",
                    value: TypedValue::Uint64(self.nonce),
                },
            ],
        )?)
    }
}

/// The `approveBuilderFee` action: `{type, signatureChainId, hyperliquidChain, maxFeeRate,
/// builder, nonce}`.
///
/// Caps the fee the builder may charge on the account's orders. The wallet signs
/// [`ApproveBuilderFee::digest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApproveBuilderFee {
    #[serde(rename = "type")]
    kind: ApproveBuilderFeeTag,
    signature_chain_id: &'static str,
    hyperliquid_chain: &'static str,
    max_fee_rate: String,
    builder: LowerAddress,
    nonce: u64,
    #[serde(skip)]
    chain: Chain,
}

impl ApproveBuilderFee {
    /// Approves `builder` to charge up to `max_fee_rate` (percent text such as `"1%"` or
    /// `"0.1%"`), for `chain`, with the request nonce `nonce`.
    ///
    /// # Errors
    ///
    /// [`Error::MaxFeeRate`] unless `max_fee_rate` is a canonical unsigned decimal followed
    /// by `%`: no leading zero before another digit, no trailing zero after the point, no
    /// bare point, no sign, no exponent, no whitespace. The text is signed as written, so
    /// `"1.0%"` would sign a different message than `"1%"`.
    pub fn new(
        chain: Chain,
        builder: Address,
        max_fee_rate: &str,
        nonce: u64,
    ) -> Result<Self, Error> {
        if !is_fee_rate(max_fee_rate) {
            return Err(Error::MaxFeeRate(echoed(max_fee_rate)));
        }
        Ok(Self {
            kind: ApproveBuilderFeeTag,
            signature_chain_id: chain.signature_chain_id(),
            hyperliquid_chain: chain.name(),
            max_fee_rate: max_fee_rate.to_owned(),
            builder: LowerAddress(builder),
            nonce,
            chain,
        })
    }

    /// The network the approval is for.
    #[must_use]
    pub fn chain(&self) -> Chain {
        self.chain
    }

    /// The builder address being approved.
    #[must_use]
    pub fn builder(&self) -> Address {
        self.builder.0
    }

    /// The fee cap, as given.
    #[must_use]
    pub fn max_fee_rate(&self) -> &str {
        &self.max_fee_rate
    }

    /// The request nonce.
    #[must_use]
    pub fn nonce(&self) -> u64 {
        self.nonce
    }

    /// The EIP-712 digest the wallet signs: `HyperliquidTransaction:ApproveBuilderFee(string
    /// hyperliquidChain,string maxFeeRate,address builder,uint64 nonce)` under the
    /// `HyperliquidSignTransaction` domain with this action's `signatureChainId`.
    ///
    /// # Errors
    ///
    /// [`Error::Signing`] if the signing layer refuses the chain id; it does not for the
    /// two ids [`Chain`] gives.
    pub fn digest(&self) -> Result<B256, Error> {
        Ok(user_signed_digest(
            self.signature_chain_id,
            APPROVE_BUILDER_FEE_TYPE,
            &[
                TypedField {
                    name: "hyperliquidChain",
                    value: TypedValue::String(self.hyperliquid_chain),
                },
                TypedField {
                    name: "maxFeeRate",
                    value: TypedValue::String(&self.max_fee_rate),
                },
                TypedField {
                    name: "builder",
                    value: TypedValue::Address(self.builder.0),
                },
                TypedField {
                    name: "nonce",
                    value: TypedValue::Uint64(self.nonce),
                },
            ],
        )?)
    }
}

/// `^(0|[1-9][0-9]*)(\.[0-9]*[1-9])?%$`, ASCII digits only.
fn is_fee_rate(text: &str) -> bool {
    let Some(number) = text.strip_suffix('%') else {
        return false;
    };
    let (whole, fraction) = match number.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (number, None),
    };
    let whole_ok = whole == "0"
        || (whole.bytes().all(|b| b.is_ascii_digit())
            && whole.bytes().next().is_some_and(|b| b != b'0'));
    let fraction_ok = fraction.is_none_or(|f| {
        f.bytes().all(|b| b.is_ascii_digit()) && f.bytes().last().is_some_and(|b| b != b'0')
    });
    whole_ok && fraction_ok
}
