//! HIP-4 market data subscriptions.
use crate::market_data::{Book, Candle, MarketPrice, Trade};
pub use outcome_hyperliquid::ws::Error;
use outcome_hyperliquid::ws::{Frame, Session};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
/// One public per-coin feed.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(tag = "type")]
pub enum Subscription {
    /// All current exchange midprices.
    #[serde(rename = "allMids")]
    AllMids,
    /// Two-sided price changes derived from the shared allMids feed.
    #[serde(rename = "allMids")]
    Price {
        /// Numeric outcome ID, filtered locally.
        #[serde(skip)]
        outcome: u64,
    },
    /// Active spot or perpetual context. The response channel identifies the asset class.
    #[serde(rename = "activeAssetCtx")]
    AssetContext {
        /// Exchange coin identifier.
        coin: String,
    },
    /// Bulk spot context snapshots.
    #[serde(rename = "spotAssetCtxs")]
    SpotContexts,
    /// New and settled outcomes and updated or settled questions.
    #[serde(rename = "outcomeMetaUpdates")]
    Catalog,

    /// Level-two order book snapshots.
    #[serde(rename = "l2Book")]
    Book {
        /// Exchange coin identifier.
        coin: String,
    },
    /// Exchange OHLCV updates for a particular instrument and interval.
    #[serde(rename = "candle")]
    Candle {
        /// Exchange coin identifier.
        coin: String,
        /// Exchange interval, such as 1m or 1h.
        interval: String,
    },
    /// Recent trades as they arrive.
    #[serde(rename = "trades")]
    Trades {
        /// Exchange coin identifier.
        coin: String,
    },
}

impl Subscription {
    fn wire(&self) -> Self {
        match self {
            Self::Price { .. } => Self::AllMids,
            other => other.clone(),
        }
    }
}

pub use crate::market_data::SpotContext;

/// Perpetual asset context.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PerpContext {
    /// Mark price.
    pub mark_px: String,
    /// Oracle price.
    pub oracle_px: String,
    /// Funding rate.
    pub funding: String,
    /// Open interest.
    pub open_interest: String,
    /// Daily notional volume.
    pub day_ntl_vlm: String,
    /// Previous day's price.
    pub prev_day_px: String,
    /// Current premium, when published.
    pub premium: Option<String>,
}

/// Active asset response with its wire instrument.
#[derive(Clone, Debug, Deserialize)]
pub struct ActiveContext<T> {
    /// Subscribed coin.
    pub coin: String,
    /// Exchange asset context.
    pub ctx: T,
}

/// Change to the exchange catalog. Refresh the catalog on updates or reconnect.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CatalogUpdate {
    /// New outcome specification.
    OutcomeCreated(crate::Outcome),
    /// ID of a settled outcome.
    OutcomeSettled(u64),
    /// Current question specification.
    QuestionUpdated(crate::Question),
    /// ID of a settled question.
    QuestionSettled(u64),
}

/// Feed data or a session boundary. Trade updates across a reconnect can have gaps.
#[derive(Debug)]
pub enum Event {
    /// A socket opened and the requested subscriptions were sent.
    Connected,
    /// One mids frame. Includes raw mids if requested and quotes for matching tracked outcomes.
    Mids {
        /// Complete snapshot when subscribed to [`Subscription::AllMids`].
        all: Option<HashMap<String, String>>,
        /// Tracked outcomes with at least one quoted side in this frame.
        prices: Vec<MarketPrice>,
    },
    /// Selected spot context.
    SpotContext(ActiveContext<SpotContext>),
    /// Selected perpetual context.
    PerpContext(ActiveContext<PerpContext>),
    /// All spot contexts.
    SpotContexts(Vec<SpotContext>),
    /// Catalog updates in exchange order.
    Catalog(Vec<CatalogUpdate>),
    /// Exchange OHLCV update. Updates sharing an opening time replace the same bar.
    Candle(Candle),
    /// Full book snapshot.
    Book(Book),
    /// Trade batch from subscribed coins.
    Trades(Vec<Trade>),
}

/// Reconnecting outcome market stream.
pub struct MarketStream {
    session: Session<Subscription>,
    feeds: BTreeSet<Subscription>,
}

impl MarketStream {
    /// Create a disconnected stream.
    pub fn new(endpoint: impl Into<String>) -> Self {
        Self {
            session: Session::new(endpoint),
            feeds: BTreeSet::new(),
        }
    }
    /// Subscribe idempotently. A disconnected client sends all requested feeds on its next read.
    /// # Errors
    /// If a socket write fails the desired subscription is retained for reconnect.
    pub async fn subscribe(&mut self, feed: Subscription) -> Result<(), Error> {
        let wire = feed.wire();
        let subscribed = self.feeds.iter().any(|f| f.wire() == wire);
        if self.feeds.insert(feed) && !subscribed {
            self.session.subscribe(wire).await?;
        }
        Ok(())
    }

    /// Stop delivering a feed, including messages already in flight.
    /// # Errors
    /// A failed socket write closes that connection. Reconnect excludes the removed feed.
    pub async fn unsubscribe(&mut self, feed: &Subscription) -> Result<(), Error> {
        let wire = feed.wire();
        if self.feeds.remove(feed) && !self.feeds.iter().any(|f| f.wire() == wire) {
            self.session.unsubscribe(&wire).await?;
        }
        Ok(())
    }

    /// Read the next session boundary or subscribed event.
    /// # Errors
    /// Reports connection, decoding and protocol errors.
    pub async fn next_event(&mut self) -> Result<Event, Error> {
        loop {
            match self.session.next_event().await? {
                Frame::Connected => return Ok(Event::Connected),
                Frame::Data { channel, data } => {
                    if let Some(event) = self.route(&channel, data)? {
                        return Ok(event);
                    }
                }
            }
        }
    }

    fn route(&self, channel: &str, data: Value) -> Result<Option<Event>, Error> {
        let event = match channel {
            "allMids" => {
                #[derive(Deserialize)]
                struct Frame {
                    mids: HashMap<String, String>,
                }
                let Frame { mids } = serde_json::from_value(data)?;
                let prices: Vec<_> = self
                    .feeds
                    .iter()
                    .filter_map(|f| match f {
                        Subscription::Price { outcome } => {
                            Some(MarketPrice::from_mids(*outcome, &mids))
                        }
                        _ => None,
                    })
                    .filter(|p| p.midpoints.iter().any(Option::is_some))
                    .collect();
                let all = self.feeds.contains(&Subscription::AllMids).then_some(mids);
                if all.is_none() && prices.is_empty() {
                    return Ok(None);
                }
                Event::Mids { all, prices }
            }
            "activeSpotAssetCtx" | "activeAssetCtx" => {
                let coin = data["coin"]
                    .as_str()
                    .ok_or_else(|| Error::Protocol("asset context missing coin".into()))?;
                if !self.feeds.contains(&Subscription::AssetContext {
                    coin: coin.to_owned(),
                }) {
                    return Ok(None);
                }
                if channel == "activeSpotAssetCtx" {
                    Event::SpotContext(serde_json::from_value(data)?)
                } else {
                    Event::PerpContext(serde_json::from_value(data)?)
                }
            }
            "spotAssetCtxs" if self.feeds.contains(&Subscription::SpotContexts) => {
                Event::SpotContexts(serde_json::from_value(data)?)
            }
            "outcomeMetaUpdates" if self.feeds.contains(&Subscription::Catalog) => {
                Event::Catalog(serde_json::from_value(data)?)
            }
            "candle" => {
                let candle: Candle = serde_json::from_value(data)?;
                if !self.feeds.contains(&Subscription::Candle {
                    coin: candle.coin.clone(),
                    interval: candle.interval.clone(),
                }) {
                    return Ok(None);
                }
                Event::Candle(candle)
            }
            "l2Book" => {
                let book: Book = serde_json::from_value(data)?;
                if !self.feeds.contains(&Subscription::Book {
                    coin: book.coin.clone(),
                }) {
                    return Ok(None);
                }
                Event::Book(book)
            }
            "trades" => {
                let mut trades: Vec<Trade> = serde_json::from_value(data)?;
                trades.retain(|t| {
                    self.feeds.contains(&Subscription::Trades {
                        coin: t.coin.clone(),
                    })
                });
                if trades.is_empty() {
                    return Ok(None);
                }
                Event::Trades(trades)
            }
            "error" => return Err(Error::Protocol(data.to_string())),
            "spotAssetCtxs" | "outcomeMetaUpdates" | "subscriptionResponse" | "pong" => {
                return Ok(None);
            }
            _ => return Err(Error::Protocol("unrecognized market stream channel".into())),
        };
        Ok(Some(event))
    }
}
