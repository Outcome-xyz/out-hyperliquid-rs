use alloy_primitives::Address;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{Error, InfoClient};

/// Token balance for one outcome side. Amounts are exact decimal strings.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Balance {
    /// Outcome token name, such as `+70`.
    pub coin: String,
    /// Total shares, including held shares.
    pub total: String,
    /// Shares held by open orders.
    pub hold: String,
    /// Entry notional as reported by the exchange.
    pub entry_ntl: String,
}

/// Open order on one outcome side.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenOrder {
    /// Outcome side coin.
    pub coin: String,
    /// Exchange side (B for buy, A for sell).
    pub side: String,
    /// Exact limit price.
    pub limit_px: String,
    /// Remaining shares.
    pub sz: String,
    /// Originally submitted shares.
    pub orig_sz: String,
    /// Exchange order ID.
    pub oid: u64,
    /// Creation time in milliseconds.
    pub timestamp: u64,
    /// Caller-supplied ID when present.
    pub cloid: Option<String>,
}

/// Executed fill on an outcome order.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fill {
    /// Outcome side coin.
    pub coin: String,
    /// Exchange order ID.
    pub oid: u64,
    /// Exchange trade ID.
    pub tid: u64,
    /// Exchange side (B for buy, A for sell).
    pub side: String,
    /// Execution price.
    pub px: String,
    /// Executed shares.
    pub sz: String,
    /// Execution time in milliseconds.
    pub time: u64,
    /// Fee amount, potentially negative for a rebate.
    pub fee: String,
    /// Fee currency.
    pub fee_token: String,
}

fn outcome_coin(coin: &str) -> bool {
    coin.strip_prefix(['#', '+'])
        .is_some_and(|id| id.ends_with(['0', '1']) && id.bytes().all(|b| b.is_ascii_digit()))
}

impl InfoClient {
    /// Read the approved fee ceiling in tenths of a basis point (zero means no approval).
    /// # Errors
    /// Returns transport and response decoding errors.
    pub fn max_builder_fee(&self, user: Address, builder: Address) -> Result<u32, Error> {
        let value: serde_json::Value = self.post(&json!({"type":"maxBuilderFee","user":format!("{user:#x}"),"builder":format!("{builder:#x}")}))?;
        value
            .as_u64()
            .and_then(|n| n.try_into().ok())
            .or_else(|| value.as_str()?.parse().ok())
            .ok_or_else(|| Error::Protocol("invalid maxBuilderFee response".into()))
    }

    /// List builder addresses approved by the account.
    /// # Errors
    /// Returns transport and response decoding errors.
    pub fn approved_builders(&self, user: Address) -> Result<Vec<Address>, Error> {
        let addresses: Vec<String> =
            self.post(&json!({"type":"approvedBuilders","user":format!("{user:#x}")}))?;
        addresses
            .iter()
            .map(|s| {
                s.parse()
                    .map_err(|_| Error::Protocol("invalid approved builder address".into()))
            })
            .collect()
    }

    /// Fetch an account's outcome-side balances, excluding spot assets and quote tokens.
    /// Use the master, subaccount or vault address that holds the position.
    /// # Errors
    /// Returns HTTP and response decoding errors.
    pub fn outcome_balances(&self, user: Address) -> Result<Vec<Balance>, Error> {
        let mut balances = self.spot_balances(user)?;
        balances.retain(|b| outcome_coin(&b.coin));
        Ok(balances)
    }

    /// All spot balances, including collateral and outcome shares.
    /// # Errors
    /// Returns HTTP and response decoding errors.
    pub fn spot_balances(&self, user: Address) -> Result<Vec<Balance>, Error> {
        #[derive(Deserialize)]
        struct Account {
            balances: Vec<Balance>,
        }
        let state: Account =
            self.post(&json!({"type":"spotClearinghouseState","user":format!("{user:#x}")}))?;
        Ok(state.balances)
    }

    /// Fetch outstanding outcome orders for the trading account across venues.
    /// # Errors
    /// Returns HTTP and response decoding errors.
    pub fn outcome_open_orders(&self, user: Address) -> Result<Vec<OpenOrder>, Error> {
        let mut orders = self.open_orders(user)?;
        orders.retain(|o| outcome_coin(&o.coin));
        Ok(orders)
    }

    /// Outstanding orders on all venues and assets.
    /// # Errors
    /// Returns HTTP and response decoding errors.
    pub fn open_orders(&self, user: Address) -> Result<Vec<OpenOrder>, Error> {
        self.post(
            &json!({"type":"frontendOpenOrders","user":format!("{user:#x}"),"dex":"ALL_DEXS"}),
        )
    }

    /// Filter the account's latest exchange fill window to outcomes. Earlier outcome fills
    /// can fall outside this window when the user trades other assets.
    /// # Errors
    /// Returns HTTP and response decoding errors.
    pub fn recent_outcome_fills(&self, user: Address) -> Result<Vec<Fill>, Error> {
        let mut fills: Vec<Fill> = self.post(
            &json!({"type":"userFills","user":format!("{user:#x}"),"aggregateByTime":false}),
        )?;
        fills.retain(|f| outcome_coin(&f.coin));
        Ok(fills)
    }
}

/// Exchange status for an order, including its remaining size and exchange ID.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderStatus {
    /// Order details at the last update.
    pub order: OpenOrder,
    /// Exchange status, e.g. open, filled, canceled or a rejection reason.
    pub status: String,
    /// Last transition in Unix milliseconds.
    pub status_timestamp: u64,
}

impl InfoClient {
    /// Look up a client order ID on the trading account. None means the exchange
    /// does not currently recognize the ID. A delayed submission may still arrive.
    /// # Errors
    /// Returns transport, decoding or mismatched order identity errors.
    pub fn order_status(
        &self,
        user: Address,
        id: alloy_primitives::B128,
    ) -> Result<Option<OrderStatus>, Error> {
        #[derive(Deserialize)]
        #[serde(tag = "status")]
        enum Reply {
            #[serde(rename = "unknownOid")]
            Unknown,
            #[serde(rename = "order")]
            Found { order: OrderStatus },
        }
        let id = format!("{id:#x}");
        match self.post(&json!({"type":"orderStatus","user":format!("{user:#x}"),"oid":id}))? {
            Reply::Unknown => Ok(None),
            Reply::Found { order }
                if order
                    .order
                    .cloid
                    .as_ref()
                    .is_some_and(|c| c.eq_ignore_ascii_case(&id)) =>
            {
                Ok(Some(order))
            }
            Reply::Found { .. } => Err(Error::Protocol(
                "orderStatus returned a different client order ID".into(),
            )),
        }
    }
}
