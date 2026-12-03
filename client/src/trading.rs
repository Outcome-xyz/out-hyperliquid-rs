//! Single outcome limit orders and cancellation by client ID.
use std::num::NonZeroU64;

use alloy_primitives::{Address, B128, B256};
use outcome_hip4_signing::{Context, Signature};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{ExchangeClient, ExchangeError, read::Side};

/// Side of the trade in the selected outcome token.
#[derive(Clone, Copy, Debug)]
pub enum Direction {
    /// Buy shares.
    Buy,
    /// Sell shares.
    Sell,
}

/// Identifies an order across submission, cancellation and status queries.
#[derive(Clone, Copy, Debug)]
pub struct OrderId {
    asset: u32,
    cloid: B128,
}

impl OrderId {
    /// Combine the outcome and its binary side with a unique, caller-persisted ID.
    /// # Errors
    /// Returns an error if the outcome exceeds the exchange asset index range.
    pub fn new(outcome: u64, side: Side, cloid: B128) -> Result<Self, ExchangeError> {
        let offset = 100_000_000 + u32::from(matches!(side, Side::Second));
        let asset = u32::try_from(outcome)
            .ok()
            .and_then(|n| n.checked_mul(10))
            .and_then(|n| n.checked_add(offset))
            .ok_or(ExchangeError::InvalidOrder("asset index overflow"))?;
        Ok(Self { asset, cloid })
    }
}

/// How the exchange handles the unexecuted quantity of a limit order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum TimeInForce {
    /// Execute at the limit or better and leave any remaining shares on the book.
    #[default]
    #[serde(rename = "Gtc")]
    GoodTilCanceled,
    /// Execute immediately at the limit or better and cancel any remainder.
    #[serde(rename = "Ioc")]
    ImmediateOrCancel,
    /// Rest on the book. Reject the order if it would immediately take liquidity.
    #[serde(rename = "Alo")]
    PostOnly,
}

/// A whole-share limit order with a fixed maximum buy or minimum sell price.
pub struct LimitOrder {
    id: OrderId,
    direction: Direction,
    price: String,
    shares: NonZeroU64,
    time_in_force: TimeInForce,
}

impl LimitOrder {
    /// Build a limit order from an exact decimal probability strictly between 0 and 1.
    /// # Errors
    /// Rejects prices that require rounding to fit five fractional places.
    pub fn new(
        id: OrderId,
        direction: Direction,
        price: &str,
        shares: NonZeroU64,
    ) -> Result<Self, ExchangeError> {
        let fraction = price.strip_prefix("0.").unwrap_or("").trim_end_matches('0');
        if fraction.is_empty()
            || fraction.len() > 5
            || !fraction.bytes().all(|c| c.is_ascii_digit())
        {
            return Err(ExchangeError::InvalidOrder(
                "expected a price between 0 and 1 with up to five decimal places",
            ));
        }
        Ok(Self {
            id,
            direction,
            price: format!("0.{fraction}"),
            shares,
            time_in_force: TimeInForce::default(),
        })
    }

    /// Set the time in force. New orders default to good-til-canceled.
    #[must_use]
    pub const fn with_time_in_force(mut self, time_in_force: TimeInForce) -> Self {
        self.time_in_force = time_in_force;
        self
    }

    fn wire(&self) -> Value {
        // Field order is part of the MessagePack signing preimage.
        json!({
            "a": self.id.asset, "b": matches!(self.direction, Direction::Buy),
            "p": self.price, "s": self.shares.to_string(), "r": false,
            "t": {"limit": {"tif": self.time_in_force}}, "c": format!("{:#x}", self.id.cloid)
        })
    }

    fn receipt(
        &self,
        reply: &Value,
        kind: &str,
        nonce: u64,
    ) -> Result<OrderReceipt, ExchangeError> {
        let unknown = |reason| ExchangeError::Unconfirmed { nonce, reason };
        let receipt = serde_json::from_value(status(reply, kind, nonce)?)
            .map_err(|e| unknown(e.to_string()))?;
        match receipt {
            WireReceipt::Resting { oid } => Ok(OrderReceipt::Resting { oid }),
            WireReceipt::Filled {
                oid,
                total_sz,
                avg_px,
            } => match fully_executed(&total_sz, self.shares) {
                Some(true) => Ok(OrderReceipt::Filled {
                    oid,
                    total_sz,
                    avg_px,
                }),
                Some(false) => Ok(OrderReceipt::PartiallyFilled {
                    oid,
                    total_sz,
                    avg_px,
                }),
                None => Err(unknown(format!(
                    "invalid executed size {total_sz:?} for {} requested shares",
                    self.shares
                ))),
            },
        }
    }
}

/// Placement acknowledgement. A partial execution needs a separate status lookup
/// to learn whether the unexecuted quantity is still open.
#[derive(Debug)]
pub enum OrderReceipt {
    /// The exchange acknowledged a resting order.
    Resting {
        /// Exchange order ID.
        oid: u64,
    },
    /// The entire requested size executed at placement.
    Filled {
        /// Exchange order ID.
        oid: u64,
        /// Executed size.
        total_sz: String,
        /// Average execution price.
        avg_px: String,
    },
    /// Some of the requested size executed at placement.
    PartiallyFilled {
        /// Exchange order ID.
        oid: u64,
        /// Executed size.
        total_sz: String,
        /// Average execution price.
        avg_px: String,
    },
}

// Hyperliquid uses the same "filled" tag for partial and complete executions.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum WireReceipt {
    Resting {
        oid: u64,
    },
    #[serde(rename_all = "camelCase")]
    Filled {
        oid: u64,
        total_sz: String,
        avg_px: String,
    },
}

fn fully_executed(size: &str, requested: NonZeroU64) -> Option<bool> {
    let (whole, fraction) = match size.split_once('.') {
        Some((_, "")) => return None,
        Some(parts) => parts,
        None => (size, ""),
    };
    if !whole
        .bytes()
        .chain(fraction.bytes())
        .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let whole = whole.parse::<u64>().ok()?;
    let fractional = fraction.bytes().any(|b| b != b'0');
    match whole.cmp(&requested.get()) {
        std::cmp::Ordering::Less if whole > 0 || fractional => Some(false),
        std::cmp::Ordering::Equal if !fractional => Some(true),
        _ => None,
    }
}

fn status(reply: &Value, kind: &str, nonce: u64) -> Result<Value, ExchangeError> {
    if reply["type"] == kind
        && let Some([one]) = reply
            .pointer("/data/statuses")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
    {
        return Ok(one.clone());
    }
    Err(ExchangeError::Unconfirmed {
        nonce,
        reason: format!("unexpected {kind} acknowledgement"),
    })
}

impl ExchangeClient {
    /// Sign and place one limit order. Reconcile unconfirmed writes using the original ID.
    /// # Errors
    /// Returns signature, rejection and unconfirmed submission errors.
    pub fn place_limit(
        &self,
        order: &LimitOrder,
        context: Context,
        signer: Address,
        sign: impl FnOnce(B256) -> Result<Signature, Box<dyn std::error::Error + Send + Sync>>,
    ) -> Result<OrderReceipt, ExchangeError> {
        let action = json!({"type":"order","orders":[order.wire()],"grouping":"na"});
        let reply = self.send(&action, context, signer, sign)?;
        order.receipt(&reply, "order", context.nonce)
    }

    /// Amend an existing exchange order ID in one signed request. Supply the complete
    /// replacement terms and persist the replacement client ID before submitting.
    /// A receipt contains the exchange-reported ID, which can differ from the original.
    /// An acknowledgement without a receipt returns `Ok(None)`; query the replacement
    /// client ID and check the original order before deciding on any further action.
    /// # Errors
    /// Returns signer, rejection and unconfirmed submission errors. Never retries.
    pub fn modify_order(
        &self,
        oid: u64,
        replacement: &LimitOrder,
        context: Context,
        signer: Address,
        sign: impl FnOnce(B256) -> Result<Signature, Box<dyn std::error::Error + Send + Sync>>,
    ) -> Result<Option<OrderReceipt>, ExchangeError> {
        let action = json!({"type":"modify","oid":oid,"order":replacement.wire()});
        let Some(reply) = self.send_reply(&action, context, signer, sign)? else {
            return Ok(None);
        };
        match reply["type"].as_str() {
            Some("default") if reply.get("data").is_none() => Ok(None),
            Some(kind @ ("order" | "modify")) => {
                replacement.receipt(&reply, kind, context.nonce).map(Some)
            }
            _ => Err(ExchangeError::Unconfirmed {
                nonce: context.nonce,
                reason: "unexpected modify acknowledgement".into(),
            }),
        }
    }

    /// Cancel one outcome order by its original client ID.
    /// # Errors
    /// Returns signature, rejection and unconfirmed submission errors.
    pub fn cancel_order(
        &self,
        id: OrderId,
        context: Context,
        signer: Address,
        sign: impl FnOnce(B256) -> Result<Signature, Box<dyn std::error::Error + Send + Sync>>,
    ) -> Result<(), ExchangeError> {
        let action = json!({"type":"cancelByCloid","cancels":[{"asset":id.asset,"cloid":format!("{:#x}",id.cloid)}]});
        let reply = self.send(&action, context, signer, sign)?;
        if status(&reply, "cancel", context.nonce)? == "success" {
            return Ok(());
        }
        Err(ExchangeError::Unconfirmed {
            nonce: context.nonce,
            reason: "unexpected cancel status".into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compares_executed_size_without_rounding() {
        let requested = NonZeroU64::MAX;
        assert_eq!(
            fully_executed("18446744073709551615.000", requested),
            Some(true)
        );
        assert_eq!(
            fully_executed("18446744073709551614.999", requested),
            Some(false)
        );
        assert_eq!(fully_executed("0.001", requested), Some(false));
        for size in [
            "0.0",
            "-1",
            "1e1",
            "1.",
            "1..0",
            "18446744073709551615.001",
            "18446744073709551616",
        ] {
            assert_eq!(fully_executed(size, requested), None);
        }
    }
}
