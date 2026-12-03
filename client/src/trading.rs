//! Single good-until-canceled outcome limit orders and cancellation by client ID.
use std::num::NonZeroU64;

use alloy_primitives::{Address, B128, B256};
use outcome_hip4_signing::{Context, Signature};
use serde::Deserialize;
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

/// A whole-share limit order with a fixed maximum buy or minimum sell price.
pub struct LimitOrder {
    id: OrderId,
    direction: Direction,
    price: String,
    shares: NonZeroU64,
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
        })
    }
}

/// Result of a single accepted order.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OrderReceipt {
    /// Order has a resting remainder.
    Resting {
        /// Exchange order ID.
        oid: u64,
    },
    /// Order executed immediately.
    Filled {
        /// Exchange order ID.
        oid: u64,
        /// Executed size.
        #[serde(rename = "totalSz")]
        total_sz: String,
        /// Average execution price.
        #[serde(rename = "avgPx")]
        avg_px: String,
    },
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
    /// Sign and place one GTC order. Reconcile unconfirmed writes using the original ID.
    /// # Errors
    /// Returns signature, rejection and unconfirmed submission errors.
    pub fn place_limit(
        &self,
        order: &LimitOrder,
        context: Context,
        signer: Address,
        sign: impl FnOnce(B256) -> Result<Signature, Box<dyn std::error::Error + Send + Sync>>,
    ) -> Result<OrderReceipt, ExchangeError> {
        // Field order is part of the MessagePack signing preimage.
        let action = json!({"type":"order","orders":[{"a":order.id.asset,"b":matches!(order.direction, Direction::Buy),"p":order.price,"s":order.shares.to_string(),"r":false,"t":{"limit":{"tif":"Gtc"}},"c":format!("{:#x}",order.id.cloid)}],"grouping":"na"});
        self.send_then("order", &action, context, signer, sign, |reply| {
            serde_json::from_value(status(&reply, "order", context.nonce)?).map_err(|e| {
                ExchangeError::Unconfirmed {
                    nonce: context.nonce,
                    reason: e.to_string(),
                }
            })
        })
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
        self.send_then("cancelByCloid", &action, context, signer, sign, |reply| {
            if status(&reply, "cancel", context.nonce)? == "success" {
                return Ok(());
            }
            Err(ExchangeError::Unconfirmed {
                nonce: context.nonce,
                reason: "unexpected cancel status".into(),
            })
        })
    }
}
