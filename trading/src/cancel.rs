//! The `cancel` and `modify` actions.
//!
//! **Field declaration order is wire order**, as for every action in this crate.

use serde::{Deserialize, Serialize};

use crate::{AssetId, Error, Order};

/// One cancel by exchange order id. Wire form `{a, o}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "crate::parse::RawCancel")]
pub struct Cancel {
    /// Asset id of the outcome side the order is on.
    pub a: AssetId,
    /// Exchange order id. Real ids are above 2^32.
    pub o: u64,
}

wire_tag!(
    /// `"cancel"`.
    CancelTag,
    "cancel"
);
wire_tag!(
    /// `"modify"`.
    ModifyTag,
    "modify"
);

/// The `cancel` action: `{type, cancels}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "crate::parse::RawCancelAction")]
pub struct CancelAction {
    #[serde(rename = "type")]
    kind: CancelTag,
    cancels: Vec<Cancel>,
}

impl CancelAction {
    /// A cancel action.
    ///
    /// # Errors
    ///
    /// [`Error::EmptyList`] if `cancels` is empty.
    pub fn new(cancels: Vec<Cancel>) -> Result<Self, Error> {
        if cancels.is_empty() {
            return Err(Error::EmptyList("cancels"));
        }
        Ok(Self {
            kind: CancelTag,
            cancels,
        })
    }

    /// The cancels, in wire order.
    #[must_use]
    pub fn cancels(&self) -> &[Cancel] {
        &self.cancels
    }
}

/// The `modify` action: `{type, oid, order}`, replacing one resting order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "crate::parse::RawModifyAction")]
pub struct ModifyAction {
    #[serde(rename = "type")]
    kind: ModifyTag,
    oid: u64,
    order: Order,
}

impl ModifyAction {
    /// Replaces the order with exchange id `oid` by `order`.
    ///
    /// # Errors
    ///
    /// [`Error::Price`] if the order's price is not in outcome price form (see
    /// [`Order::limit`]).
    pub fn new(oid: u64, order: Order) -> Result<Self, Error> {
        order.check()?;
        Ok(Self {
            kind: ModifyTag,
            oid,
            order,
        })
    }

    /// The exchange id of the order being replaced.
    #[must_use]
    pub fn oid(&self) -> u64 {
        self.oid
    }

    /// The replacement order.
    #[must_use]
    pub fn order(&self) -> &Order {
        &self.order
    }
}
