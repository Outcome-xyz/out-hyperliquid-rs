//! The order action: asset ids, time in force, client order ids and the order wire.
//!
//! **Field declaration order is wire order.** `outcome_hyperliquid::signing::encode` writes struct
//! fields in declaration order and the signature covers those bytes.

use std::fmt;

use serde::{Serialize, Serializer};

use crate::actions::error::echoed;
use crate::actions::{Builder, Error, WirePrice, WireSize, format_outcome_price};

/// The first HIP-4 outcome asset id. Outcome `n`, side `k` trades as `100_000_000 + n * 10 + k`.
const OUTCOME_ASSET_BASE: u64 = 100_000_000;

/// The highest asset id [`asset_id`] can make: outcome `u32::MAX`, side 1.
const MAX_OUTCOME_ASSET: u64 = OUTCOME_ASSET_BASE + u32::MAX as u64 * 10 + 1;

/// The asset id of one side of a HIP-4 outcome, as orders and cancels carry it.
///
/// Always between `100_000_000` and the id of outcome `u32::MAX`, side 1, with a last digit
/// of 0 or 1 (the side index): exactly the ids [`asset_id`] can make.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AssetId(u64);

impl AssetId {
    /// The id as a number.
    #[must_use]
    pub fn get(self) -> u64 {
        self.0
    }
}

impl TryFrom<u64> for AssetId {
    type Error = Error;

    /// Accepts an id in the HIP-4 outcome range whose last digit is a side index.
    ///
    /// # Errors
    ///
    /// [`Error::AssetId`] below `100_000_000`, above the id of outcome `u32::MAX` side 1,
    /// or with a last digit other than 0 or 1.
    fn try_from(id: u64) -> Result<Self, Error> {
        if (OUTCOME_ASSET_BASE..=MAX_OUTCOME_ASSET).contains(&id) && id % 10 <= 1 {
            Ok(Self(id))
        } else {
            Err(Error::AssetId(id))
        }
    }
}

impl Serialize for AssetId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(self.0)
    }
}

/// The asset id of side `side_index` of outcome `outcome_id`: hip4 `1.4.0`'s `sideAssetId`,
/// `100_000_000 + outcome_id * 10 + side_index`.
///
/// # Errors
///
/// [`Error::SideIndex`] if `side_index` is not 0 or 1.
pub fn asset_id(outcome_id: u32, side_index: u8) -> Result<AssetId, Error> {
    if side_index > 1 {
        return Err(Error::SideIndex(side_index));
    }
    Ok(AssetId(
        OUTCOME_ASSET_BASE + u64::from(outcome_id) * 10 + u64::from(side_index),
    ))
}

/// Time in force of a limit order, as the exchange spells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Tif {
    /// Good till cancelled: rests on the book.
    Gtc,
    /// Add liquidity only: refused if it would cross.
    Alo,
    /// Immediate or cancel: fills what it can, cancels the rest.
    Ioc,
    /// Immediate or cancel, priced by the front end at the edge of the book. hip4 sends
    /// every market order this way, at `0.99999` to buy and `0.00001` to sell.
    FrontendMarket,
}

impl Tif {
    /// The wire text: `"Gtc"`, `"Alo"`, `"Ioc"` or `"FrontendMarket"`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gtc => "Gtc",
            Self::Alo => "Alo",
            Self::Ioc => "Ioc",
            Self::FrontendMarket => "FrontendMarket",
        }
    }
}

/// A plain string in both JSON and `MessagePack`, whatever the serializer does with enums.
impl Serialize for Tif {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// The order's `t` field. Only limit orders: trigger orders are not built here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum OrderType {
    /// `{"limit":{"tif":…}}`.
    Limit {
        /// Time in force.
        tif: Tif,
    },
}

/// Written as a one-entry map by hand, so the shape does not depend on how a serializer
/// lays out enum variants.
impl Serialize for OrderType {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Limit {
            tif: Tif,
        }
        #[derive(Serialize)]
        struct Wire {
            limit: Limit,
        }
        match *self {
            Self::Limit { tif } => Wire {
                limit: Limit { tif },
            }
            .serialize(serializer),
        }
    }
}

/// A client order id: `0x` and 32 lowercase hex digits.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Cloid(String);

impl Cloid {
    /// Accepts `s` if it is `0x` followed by exactly 32 lowercase hex digits.
    ///
    /// # Errors
    ///
    /// [`Error::Cloid`] for any other text, uppercase hex included: the id is hashed as
    /// given, so it is never re-cased here.
    pub fn parse(s: &str) -> Result<Self, Error> {
        let ok = s.strip_prefix("0x").is_some_and(|hex| {
            hex.len() == 32 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        });
        if ok {
            Ok(Self(s.to_owned()))
        } else {
            Err(Error::Cloid(echoed(s)))
        }
    }

    /// The id, exactly as it goes on the wire.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Cloid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for Cloid {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

/// One order on the wire: `{a, b, p, s, r, t, c?}`.
///
/// The fields are public for field access: a caller can read an order's values directly.
/// That is not deserialisation; JSON is read only through
/// [`crate::actions::AgentAction::from_json`]. [`OrderAction::new`] and [`crate::actions::ModifyAction::new`]
/// check the price again, so an order put together field by field obeys the same rule as
/// one from [`Order::limit`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Order {
    /// Asset id of the outcome side.
    pub a: AssetId,
    /// `true` to buy, `false` to sell.
    pub b: bool,
    /// Limit price, in outcome price form.
    pub p: WirePrice,
    /// Size in shares.
    pub s: WireSize,
    /// Reduce only.
    pub r: bool,
    /// Order type.
    pub t: OrderType,
    /// Client order id; left out of the wire when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub c: Option<Cloid>,
}

impl Order {
    /// A limit order.
    ///
    /// # Errors
    ///
    /// [`Error::Price`] if `price` is not in outcome price form, that is if
    /// [`format_outcome_price`] would print it differently (more than five significant
    /// digits at 1 or above, such as `"1.23456"`). hip4 would round such a price before
    /// signing; here the caller rounds, so what is signed is what was asked for.
    pub fn limit(
        asset: AssetId,
        is_buy: bool,
        price: WirePrice,
        size: WireSize,
        reduce_only: bool,
        tif: Tif,
        cloid: Option<Cloid>,
    ) -> Result<Self, Error> {
        let order = Self {
            a: asset,
            b: is_buy,
            p: price,
            s: size,
            r: reduce_only,
            t: OrderType::Limit { tif },
            c: cloid,
        };
        order.check()?;
        Ok(order)
    }

    /// Checks the rules a field-by-field order could break: the price form.
    pub(crate) fn check(&self) -> Result<(), Error> {
        let price = self.p.as_str();
        if format_outcome_price(price)? == price {
            Ok(())
        } else {
            Err(Error::Price {
                value: echoed(price),
                reason: "not in outcome price form (five decimals below 1, five significant digits at 1 or above)",
            })
        }
    }
}

wire_tag!(
    /// `"order"`.
    OrderTag,
    "order"
);
wire_tag!(
    /// `"na"`: the only grouping built here (no take-profit or stop-loss groups).
    GroupingNa,
    "na"
);

/// The `order` action: `{type, orders, grouping: "na", builder?}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OrderAction {
    #[serde(rename = "type")]
    kind: OrderTag,
    orders: Vec<Order>,
    grouping: GroupingNa,
    #[serde(skip_serializing_if = "Option::is_none")]
    builder: Option<Builder>,
}

impl OrderAction {
    /// An order action with grouping `"na"`.
    ///
    /// # Errors
    ///
    /// [`Error::EmptyList`] if `orders` is empty; [`Error::Price`] if an order's price is
    /// not in outcome price form (see [`Order::limit`]).
    pub fn new(orders: Vec<Order>, builder: Option<Builder>) -> Result<Self, Error> {
        if orders.is_empty() {
            return Err(Error::EmptyList("orders"));
        }
        for order in &orders {
            order.check()?;
        }
        Ok(Self {
            kind: OrderTag,
            orders,
            grouping: GroupingNa,
            builder,
        })
    }

    /// The orders, in wire order.
    #[must_use]
    pub fn orders(&self) -> &[Order] {
        &self.orders
    }

    /// The builder, if the action carries one.
    #[must_use]
    pub fn builder(&self) -> Option<&Builder> {
        self.builder.as_ref()
    }
}
