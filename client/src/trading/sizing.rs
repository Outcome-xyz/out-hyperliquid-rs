//! Decimal sizing and preflight checks for retail outcome limit orders.
use bigdecimal::{BigDecimal, RoundingMode};

use super::{Direction, ExchangeError, LimitOrder, OrderId, TimeInForce};

pub(super) fn decimal(text: &str) -> Result<BigDecimal, ExchangeError> {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let valid = match text.split_once('.') {
        Some((whole, fraction)) => digits(whole) && digits(fraction),
        None => digits(text),
    };
    if !valid {
        return Err(ExchangeError::InvalidOrder(
            "expected an unsigned plain decimal",
        ));
    }
    text.parse()
        .map_err(|_| ExchangeError::InvalidOrder("invalid decimal"))
}

/// Select how to check the minimum notional for one limit order.
#[derive(Clone, Copy, Debug, Default)]
pub enum NotionalCheck<'a> {
    /// Use the rounded limit price times the share amount.
    #[default]
    LimitPrice,
    /// Use the cheaper of the two outcome marks, floored at 0.01.
    /// The required share count rounds up to a whole share.
    MarkPrice(&'a str),
    /// Skip only the client-side minimum-notional check.
    Skip,
}

/// Retail sizing rules. The default minimum notional is one dollar.
#[derive(Clone, Debug)]
pub struct OrderSizing {
    minimum: BigDecimal,
}

impl Default for OrderSizing {
    fn default() -> Self {
        Self { minimum: 1.into() }
    }
}

impl OrderSizing {
    /// Minimum limit-order notional in dollars, as a canonical decimal string.
    #[must_use]
    pub fn min_order_notional(&self) -> String {
        self.minimum.normalized().to_plain_string()
    }

    /// Set a minimum notional in dollars for limit orders.
    /// # Errors
    /// Requires a plain decimal of at least one dollar.
    pub fn new(minimum: &str) -> Result<Self, ExchangeError> {
        let minimum = decimal(minimum)?;
        if minimum < 1 {
            return Err(ExchangeError::InvalidOrder(
                "minimum notional must be at least one dollar",
            ));
        }
        Ok(Self { minimum })
    }

    /// Build a decimal-size limit order, rounding the price half-up to five places.
    /// An input below one can round to a wire price of one. Use [`LimitOrder::price`]
    /// to display the signed price before submitting.
    /// The exchange enforces asset-specific size precision. For a strict price
    /// cap or floor use the exact-price constructors on [`LimitOrder`].
    /// # Errors
    /// Rejects invalid decimals, zero size, input prices at or above one, prices that round to zero,
    /// invalid mark prices, and orders below the selected minimum.
    pub fn limit(
        &self,
        id: OrderId,
        direction: Direction,
        price: &str,
        shares: &str,
        check: NotionalCheck<'_>,
    ) -> Result<LimitOrder, ExchangeError> {
        let input_price = decimal(price)?;
        if input_price >= 1 {
            return Err(ExchangeError::InvalidOrder("input price must be below one"));
        }
        let price = input_price
            .with_scale_round(5, RoundingMode::HalfUp)
            .normalized();
        let shares = decimal(shares)?.normalized();
        let one = BigDecimal::from(1);
        let zero = BigDecimal::from(0);
        if shares == zero || price <= zero {
            return Err(ExchangeError::InvalidOrder(
                "expected positive shares and a positive rounded price",
            ));
        }
        let notional = match check {
            NotionalCheck::Skip => None,
            NotionalCheck::LimitPrice => Some(&price * &shares),
            NotionalCheck::MarkPrice(text) => {
                let mark = decimal(text)?;
                if mark > one {
                    return Err(ExchangeError::InvalidOrder(
                        "mark price must be between zero and one",
                    ));
                }
                let complement = &one - &mark;
                let effective = mark.min(complement).max(BigDecimal::new(1.into(), 2));
                Some(shares.with_scale(0) * effective)
            }
        };
        if notional.is_some_and(|value| value < self.minimum) {
            return Err(ExchangeError::InvalidOrder("order below minimum notional"));
        }
        Ok(LimitOrder {
            id,
            direction,
            price: price.to_plain_string(),
            shares,
            time_in_force: TimeInForce::default(),
            builder: None,
        })
    }
}
