//! Swift and Kotlin bindings for the HIP-4 trading actions and the agent-key signer.
//!
//! This crate is glue: each exported function converts plain records into the types of
//! `outcome_hip4::actions` and `outcome_hip4::signer`, calls them, and converts back. It adds
//! three rules at the boundary and no other: a size cap on the text each call takes
//! ([`MAX_INPUT_BYTES`]); errors that carry codes and public values only, with echoed
//! input escaped and trimmed; and one way to sign, [`sign_agent_action`], which reads the action through
//! the strict reader and signs it under a nonce and nothing else (no vault, no expiry).
//! No function signs an arbitrary digest.
//!
//! The generated Swift module is `OutcomeHip4` (C module `OutcomeHip4FFI`) and the Kotlin
//! package is `xyz.outcome.hip4`; see `uniffi.toml`.
//!
//! # The key
//!
//! The agent key crosses the boundary as a borrowed byte slice: Swift passes `Data`, Kotlin
//! a **direct** `java.nio.ByteBuffer`, read from `position()` to `limit()` (a heap buffer is
//! refused with `IllegalArgumentException` before Rust is called). `UniFFI` 0.33.0 hands a
//! synchronous function a view of the caller's memory, so this crate makes no copy of the
//! key and has nothing of its own to wipe. The caller owns the buffer: keep it reachable
//! until the call returns, and wipe it afterwards. A slice that is not exactly 32 bytes
//! holding a value in `1..n` is [`CoreError::InvalidKey`], and no error carries key bytes.

use std::str::FromStr;

use alloy_primitives::{Address, hex};
use outcome_hip4::actions as trading;
use outcome_hip4::signing::Chain;
use trading::{
    Abstraction, AgentAction, AgentSetAbstraction, ApproveAgent, ApproveBuilderFee, AssetId,
    Builder, Cancel, CancelAction, Cloid, ModifyAction, Order, OrderAction, SetReferrer,
    SubBuilder, Tif, WirePrice, WireSize,
};

uniffi::setup_scaffolding!();

/// The most text one call takes, in bytes (256 KiB), counting every string argument and
/// every string inside its records together. A real action is a few hundred bytes; longer
/// text is refused before anything is read.
pub const MAX_INPUT_BYTES: usize = 256 * 1024;

/// The most characters an error reason carries. The core already cuts each echoed value to
/// [`trading::MAX_ECHO_CHARS`], so this only bounds the message around it.
const MAX_REASON_CHARS: usize = 400;

/// The Hyperliquid network an action is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Network {
    /// Hyperliquid mainnet.
    Mainnet,
    /// Hyperliquid testnet.
    Testnet,
}

impl From<Network> for Chain {
    fn from(network: Network) -> Self {
        match network {
            Network::Mainnet => Chain::Mainnet,
            Network::Testnet => Chain::Testnet,
        }
    }
}

/// How long a limit order stays on the book.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum TimeInForce {
    /// Good till cancelled.
    Gtc,
    /// Add liquidity only (post only).
    Alo,
    /// Immediate or cancel.
    Ioc,
    /// A market order as the Hyperliquid front end sends it: immediate or cancel at a limit
    /// price of 0.99999 for a buy or 0.00001 for a sell.
    FrontendMarket,
}

impl From<TimeInForce> for Tif {
    fn from(tif: TimeInForce) -> Self {
        match tif {
            TimeInForce::Gtc => Tif::Gtc,
            TimeInForce::Alo => Tif::Alo,
            TimeInForce::Ioc => Tif::Ioc,
            TimeInForce::FrontendMarket => Tif::FrontendMarket,
        }
    }
}

/// The account abstraction mode `agentSetAbstraction` sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AccountAbstraction {
    /// No abstraction (`"i"`).
    Disabled,
    /// One unified account (`"u"`).
    UnifiedAccount,
    /// Portfolio margin (`"p"`).
    PortfolioMargin,
}

impl From<AccountAbstraction> for Abstraction {
    fn from(abstraction: AccountAbstraction) -> Self {
        match abstraction {
            AccountAbstraction::Disabled => Abstraction::Disabled,
            AccountAbstraction::UnifiedAccount => Abstraction::UnifiedAccount,
            AccountAbstraction::PortfolioMargin => Abstraction::PortfolioMargin,
        }
    }
}

/// One limit order, its price and size already in wire form.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OrderInput {
    /// Asset id of the outcome side: 100,000,000 + 10 × outcome id + side index.
    pub asset: u64,
    /// `true` to buy, `false` to sell.
    pub is_buy: bool,
    /// Limit price in outcome price form, as `format_outcome_price` returns it.
    pub price: String,
    /// Size in shares, a canonical decimal (no trailing zeros).
    pub size: String,
    /// Reduce only.
    pub reduce_only: bool,
    /// Time in force.
    pub tif: TimeInForce,
    /// Client order id, `0x` and 32 lowercase hex digits; none to leave it out.
    pub cloid: Option<String>,
}

/// One sub-builder and its share of the builder fee.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SubBuilderInput {
    /// The sub-builder's address, `0x` and 40 hex digits in any case.
    pub address: String,
    /// Its share of the builder fee in units of 0.001% (100,000 is all of it); not zero.
    pub share: u32,
}

/// The builder an order action pays, and the sub-builders it shares the fee with.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct BuilderInput {
    /// The builder's address, `0x` and 40 hex digits in any case.
    pub address: String,
    /// The builder fee in tenths of a basis point.
    pub fee: u32,
    /// Up to five sub-builders whose shares sum to at most 100,000; empty for none.
    pub sub_builders: Vec<SubBuilderInput>,
}

/// One cancel by exchange order id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct CancelInput {
    /// Asset id of the outcome side the order is on.
    pub asset: u64,
    /// Exchange order id.
    pub oid: u64,
}

/// A signature in the form the exchange is posted.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct WireSignature {
    /// `r`: `0x` and 64 lowercase hex digits.
    pub r: String,
    /// `s`: `0x` and 64 lowercase hex digits, in the lower half of the group order.
    pub s: String,
    /// `v`: 27 or 28.
    pub v: u8,
}

/// An agent action's hash and the agent's signature over it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SignedAgentAction {
    /// The action hash (connection id): `0x` and 64 lowercase hex digits.
    pub action_hash: String,
    /// The signature to post with the action.
    pub signature: WireSignature,
}

/// An approval the account's own wallet signs: the action to post and the digest to sign.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct UserSignedAction {
    /// The action JSON to post with the wallet's signature.
    pub action_json: String,
    /// The EIP-712 digest the wallet signs: `0x` and 64 lowercase hex digits.
    pub digest: String,
}

/// Everything the binding API can refuse. No variant carries key bytes, and caller input
/// echoed in a reason is cut to a few hundred characters.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
#[non_exhaustive]
pub enum CoreError {
    /// An input the core refuses: a price, size, address, client order id, fee rate, list,
    /// or action JSON that is not in wire form.
    #[error("invalid input: {reason}")]
    InvalidInput {
        /// What was refused, and why.
        reason: String,
    },
    /// The key is not 32 bytes holding a secp256k1 private key.
    #[error("the key is not a 32-byte secp256k1 private key")]
    InvalidKey,
    /// An action type the core does not sign.
    #[error("unsupported action: {kind}")]
    UnsupportedAction {
        /// The action's `type`.
        kind: String,
    },
    /// Text longer than `MAX_INPUT_BYTES` (256 KiB) in one call, all string arguments and
    /// record fields together.
    #[error("input is {len} bytes; the limit is {max}")]
    InputTooLarge {
        /// The text given, in bytes.
        len: u64,
        /// The limit, in bytes.
        max: u64,
    },
    /// A failure inside the core that valid input does not cause.
    #[error("internal error: {reason}")]
    Internal {
        /// What failed.
        reason: String,
    },
}

/// Every reason goes through here: control characters escaped (so a newline or NUL in
/// caller input cannot reach a log line), then cut to [`MAX_REASON_CHARS`] characters.
fn trim(text: &str) -> String {
    trading::echo(text, MAX_REASON_CHARS)
}

/// Refuses a call whose text is longer than [`MAX_INPUT_BYTES`] in all.
fn cap<'a>(texts: impl IntoIterator<Item = &'a str>) -> Result<(), CoreError> {
    let len = texts
        .into_iter()
        .map(str::len)
        .fold(0usize, usize::saturating_add);
    if len > MAX_INPUT_BYTES {
        return Err(CoreError::InputTooLarge {
            len: len as u64,
            max: MAX_INPUT_BYTES as u64,
        });
    }
    Ok(())
}

fn order_texts(input: &OrderInput) -> impl Iterator<Item = &str> {
    [input.price.as_str(), input.size.as_str()]
        .into_iter()
        .chain(input.cloid.as_deref())
}

fn builder_texts(input: &BuilderInput) -> impl Iterator<Item = &str> {
    std::iter::once(input.address.as_str())
        .chain(input.sub_builders.iter().map(|sub| sub.address.as_str()))
}

impl From<trading::Error> for CoreError {
    fn from(error: trading::Error) -> Self {
        match error {
            // `trim` escapes control characters, so a newline or NUL in the `type` cannot
            // reach a log line.
            trading::Error::UnsupportedAction(kind) => {
                Self::UnsupportedAction { kind: trim(&kind) }
            }
            trading::Error::Signing(e) => Self::Internal {
                reason: trim(&e.to_string()),
            },
            other => Self::InvalidInput {
                reason: trim(&other.to_string()),
            },
        }
    }
}

impl From<outcome_hip4::signer::Error> for CoreError {
    fn from(error: outcome_hip4::signer::Error) -> Self {
        match error {
            outcome_hip4::signer::Error::InvalidKey => Self::InvalidKey,
            // The other variants hold no key bytes; their text names the failure only.
            other => Self::Internal {
                reason: trim(&other.to_string()),
            },
        }
    }
}

fn invalid(reason: String) -> CoreError {
    CoreError::InvalidInput { reason }
}

/// Reads `0x` and 40 hex digits, in any case (a checksum is not checked; the wire is
/// lowercase).
fn address(text: &str, what: &str) -> Result<Address, CoreError> {
    let well_formed = text.len() == 42
        && text.starts_with("0x")
        && text.bytes().skip(2).all(|b| b.is_ascii_hexdigit());
    if !well_formed {
        return Err(invalid(format!(
            "{what} is not 0x and 40 hex digits: \"{}\"",
            trading::echo(text, trading::MAX_ECHO_CHARS)
        )));
    }
    Address::from_str(text).map_err(|_| invalid(format!("{what} is not an address")))
}

fn order(input: &OrderInput) -> Result<Order, CoreError> {
    let cloid = input.cloid.as_deref().map(Cloid::parse).transpose()?;
    Ok(Order::limit(
        AssetId::try_from(input.asset)?,
        input.is_buy,
        WirePrice::parse(&input.price)?,
        WireSize::parse(&input.size)?,
        input.reduce_only,
        input.tif.into(),
        cloid,
    )?)
}

fn builder(input: &BuilderInput) -> Result<Builder, CoreError> {
    let subs = input
        .sub_builders
        .iter()
        .map(|sub| {
            Ok(SubBuilder::new(
                address(&sub.address, "sub-builder address")?,
                sub.share,
            )?)
        })
        .collect::<Result<Vec<_>, CoreError>>()?;
    Ok(Builder::new(
        address(&input.address, "builder address")?,
        input.fee,
        subs,
    )?)
}

fn to_json<T: serde::Serialize>(action: &T) -> Result<String, CoreError> {
    serde_json::to_string(action).map_err(|e| CoreError::Internal {
        reason: trim(&e.to_string()),
    })
}

/// Builds an `order` action (grouping `"na"`) and returns its wire JSON.
///
/// Prices and sizes must already be in wire form: format price text with
/// `format_outcome_price` first.
///
/// # Errors
///
/// [`CoreError::InputTooLarge`] if the text is longer than 256 KiB in all; [`CoreError::InvalidInput`]
/// if the list is empty, or a price, size, asset id, client order id, builder address or
/// sub-builder list is refused.
#[uniffi::export]
pub fn build_order_action(
    orders: &[OrderInput],
    builder: Option<BuilderInput>,
) -> Result<String, CoreError> {
    cap(orders
        .iter()
        .flat_map(order_texts)
        .chain(builder.iter().flat_map(builder_texts)))?;
    let orders = orders.iter().map(order).collect::<Result<_, _>>()?;
    let builder = builder.map(|b| self::builder(&b)).transpose()?;
    to_json(&OrderAction::new(orders, builder)?)
}

/// Builds a `cancel` action and returns its wire JSON.
///
/// # Errors
///
/// [`CoreError::InvalidInput`] if the list is empty or an asset id is refused.
#[uniffi::export]
pub fn build_cancel_action(cancels: &[CancelInput]) -> Result<String, CoreError> {
    let cancels = cancels
        .iter()
        .map(|c| {
            Ok(Cancel {
                a: AssetId::try_from(c.asset)?,
                o: c.oid,
            })
        })
        .collect::<Result<Vec<_>, CoreError>>()?;
    to_json(&CancelAction::new(cancels)?)
}

/// Builds a `modify` action that replaces order `oid`, and returns its wire JSON.
///
/// # Errors
///
/// [`CoreError::InputTooLarge`] if the text is longer than 256 KiB in all; [`CoreError::InvalidInput`]
/// if the order is refused, as for `build_order_action`.
#[uniffi::export]
pub fn build_modify_action(oid: u64, order: &OrderInput) -> Result<String, CoreError> {
    cap(order_texts(order))?;
    to_json(&ModifyAction::new(oid, self::order(order)?)?)
}

/// Builds a `setReferrer` action and returns its wire JSON.
///
/// # Errors
///
/// [`CoreError::InputTooLarge`] if the text is longer than 256 KiB in all; [`CoreError::InvalidInput`]
/// if `code` is empty.
#[uniffi::export]
pub fn build_set_referrer(code: &str) -> Result<String, CoreError> {
    cap([code])?;
    to_json(&SetReferrer::new(code)?)
}

/// Builds an `agentSetAbstraction` action and returns its wire JSON.
///
/// # Errors
///
/// [`CoreError::Internal`] only if writing the JSON fails, which it does not.
#[uniffi::export]
pub fn build_agent_set_abstraction(abstraction: AccountAbstraction) -> Result<String, CoreError> {
    to_json(&AgentSetAbstraction::new(abstraction.into()))
}

/// Signs an agent action with the agent key, for `network`, under `nonce`.
///
/// `action_json` is read by the strict reader: it must be the wire form of an `order`,
/// `cancel`, `modify`, `setReferrer` or `agentSetAbstraction` action, as the build functions
/// return it. Key order and whitespace between tokens are accepted, since they do not change
/// what is signed; any other departure from the wire form (an escaped string, a number
/// written differently, an unknown or `null` field) is refused, never normalised. The
/// action is signed under the nonce only: no vault and no expiry. The key is borrowed for
/// the call and nothing keeps it.
///
/// # Errors
///
/// [`CoreError::InputTooLarge`] if `action_json` is longer than 256 KiB;
/// [`CoreError::InvalidKey`] if `key` is not a 32-byte private key, checked before the JSON
/// is read; [`CoreError::UnsupportedAction`] for another action type;
/// [`CoreError::InvalidInput`] for JSON that is not the wire form.
#[uniffi::export]
pub fn sign_agent_action(
    action_json: &str,
    nonce: u64,
    network: Network,
    key: &[u8],
) -> Result<SignedAgentAction, CoreError> {
    cap([action_json])?;
    // A bad key is reported as such, whatever the JSON holds. A range check only: the
    // public key is derived once, by the signature.
    outcome_hip4::signer::check_key(key)?;
    let action = AgentAction::from_json(action_json)?;
    let signed = outcome_hip4::signer::sign_l1_action(&action, nonce, network.into(), key)?;
    Ok(SignedAgentAction {
        action_hash: hex::encode_prefixed(signed.action_hash),
        signature: WireSignature {
            r: signed.signature.r,
            s: signed.signature.s,
            v: signed.signature.v,
        },
    })
}

/// The `approveAgent` action, and the digest the account's wallet signs, approving
/// `agent_address` under `agent_name`.
///
/// # Errors
///
/// [`CoreError::InputTooLarge`] if the text is longer than 256 KiB in all; [`CoreError::InvalidInput`]
/// if `agent_address` is not `0x` and 40 hex digits.
#[uniffi::export]
pub fn approve_agent_typed_data(
    agent_address: &str,
    agent_name: &str,
    nonce: u64,
    network: Network,
) -> Result<UserSignedAction, CoreError> {
    cap([agent_address, agent_name])?;
    let approval = ApproveAgent::new(
        network.into(),
        address(agent_address, "agent address")?,
        agent_name,
        nonce,
    );
    Ok(UserSignedAction {
        action_json: to_json(&approval)?,
        digest: hex::encode_prefixed(approval.digest()?),
    })
}

/// The `approveBuilderFee` action, and the digest the account's wallet signs, letting
/// `builder_address` charge up to `max_fee_rate` (percent text such as `"0.1%"`).
///
/// # Errors
///
/// [`CoreError::InputTooLarge`] if the text is longer than 256 KiB in all; [`CoreError::InvalidInput`]
/// if the address is not `0x` and 40 hex digits, or the rate is not a canonical decimal
/// followed by `%`.
#[uniffi::export]
pub fn approve_builder_fee_typed_data(
    builder_address: &str,
    max_fee_rate: &str,
    nonce: u64,
    network: Network,
) -> Result<UserSignedAction, CoreError> {
    cap([builder_address, max_fee_rate])?;
    let approval = ApproveBuilderFee::new(
        network.into(),
        address(builder_address, "builder address")?,
        max_fee_rate,
        nonce,
    )?;
    Ok(UserSignedAction {
        action_json: to_json(&approval)?,
        digest: hex::encode_prefixed(approval.digest()?),
    })
}

/// Turns price text into outcome wire form, as hip4 `1.4.0`'s `formatOutcomePrice` does:
/// five decimals below 1, five significant digits at 1 or above, rounded half-up, trailing
/// zeros dropped. A price that rounds to `"0"` is returned as `"0"`, and refused when an
/// order is built. A price that rounds to `"1"` is returned as `"1"`, and an order at that
/// price is built and signed exactly as hip4 `1.4.0` does.
///
/// # Errors
///
/// [`CoreError::InputTooLarge`] if `price` is longer than 256 KiB;
/// [`CoreError::InvalidInput`] unless it is a plain unsigned decimal.
#[uniffi::export]
pub fn format_outcome_price(price: &str) -> Result<String, CoreError> {
    cap([price])?;
    Ok(trading::format_outcome_price(price)?)
}

/// The agent key's address: `0x` and 40 lowercase hex digits.
///
/// # Errors
///
/// [`CoreError::InvalidKey`] if `key` is not a 32-byte private key.
#[uniffi::export]
pub fn agent_address(key: &[u8]) -> Result<String, CoreError> {
    Ok(hex::encode_prefixed(outcome_hip4::signer::address_of(key)?))
}

/// This library's version, the same as its release tag without the `v`.
#[must_use]
#[uniffi::export]
pub fn core_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}
