//! Public market data subscriptions over one WebSocket.
use std::{
    collections::{BTreeSet, HashMap},
    time::Duration,
};

use futures_util::{SinkExt, StreamExt};
use outcome_hip4_core::read::{Book, Candle, MarketPrice, Trade};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{
    net::TcpStream,
    time::{Instant, sleep_until, timeout},
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
const IO_TIMEOUT: Duration = Duration::from_secs(10);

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

pub use outcome_hip4_core::read::SpotContext;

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
    OutcomeCreated(outcome_hip4_core::Outcome),
    /// ID of a settled outcome.
    OutcomeSettled(u64),
    /// Current question specification.
    QuestionUpdated(outcome_hip4_core::Question),
    /// ID of a settled question.
    QuestionSettled(u64),
}

#[derive(Deserialize)]
struct MessageBody {
    channel: String,
    #[serde(default)]
    data: Value,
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

/// Errors are surfaced to the caller. After a disconnect, the next read reconnects.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Connection closed or failed, including timeout.
    #[error("market stream disconnected: {0}")]
    Disconnected(String),
    /// Exchange rejected a subscription or sent malformed data.
    #[error("market stream protocol error: {0}")]
    Protocol(String),
    /// A frame did not match the published JSON schema.
    #[error("market stream decoding error: {0}")]
    Decode(#[from] serde_json::Error),
    /// Subscribe to at least one feed before reading.
    #[error("no active subscriptions")]
    Empty,
}

/// Async, pull-driven client. A subscription is unique by feed and coin.
/// Dropping the client closes its connection; no background tasks survive it.
pub struct MarketStream {
    endpoint: String,
    feeds: BTreeSet<Subscription>,
    socket: Option<Socket>,
    retry_at: Instant,
    delay: Duration,
}

impl MarketStream {
    /// Construct a disconnected client for a public WebSocket URL.
    pub fn new(endpoint: impl Into<String>) -> Self {
        Self {
            endpoint: endpoint.into(),
            feeds: BTreeSet::new(),
            socket: None,
            retry_at: Instant::now(),
            delay: Duration::from_millis(250),
        }
    }

    /// Subscribe idempotently. A disconnected client sends all requested feeds on its next read.
    /// # Errors
    /// If a socket write fails the desired subscription is retained for reconnect.
    pub async fn subscribe(&mut self, feed: Subscription) -> Result<(), Error> {
        let wire = feed.wire();
        let subscribed = self.feeds.iter().any(|f| f.wire() == wire);
        if self.feeds.insert(feed) && !subscribed {
            self.update("subscribe", &wire).await?;
        }
        Ok(())
    }

    /// Stop delivering a feed, including messages already in flight.
    /// # Errors
    /// A failed socket write closes that connection. Reconnect excludes the removed feed.
    pub async fn unsubscribe(&mut self, feed: &Subscription) -> Result<(), Error> {
        let wire = feed.wire();
        if self.feeds.remove(feed) && !self.feeds.iter().any(|f| f.wire() == wire) {
            self.update("unsubscribe", &wire).await?;
        }
        Ok(())
    }

    async fn update(&mut self, method: &str, feed: &Subscription) -> Result<(), Error> {
        if let Some(mut socket) = self.socket.take() {
            send(&mut socket, json!({"method":method, "subscription":feed})).await?;
            self.socket = Some(socket);
        }
        Ok(())
    }

    async fn connect(&mut self) -> Result<(), Error> {
        sleep_until(self.retry_at).await;
        // Set the retry deadline before I/O, including failed opening handshakes.
        self.retry_at = Instant::now() + self.delay;
        self.delay = (self.delay * 2).min(Duration::from_secs(8));
        let config = WebSocketConfig::default()
            .max_message_size(Some(2 << 20))
            .max_frame_size(Some(2 << 20));
        let (mut socket, _) = timeout(
            IO_TIMEOUT,
            connect_async_with_config(&self.endpoint, Some(config), true),
        )
        .await
        .map_err(disconnected)?
        .map_err(disconnected)?;
        for feed in self
            .feeds
            .iter()
            .map(Subscription::wire)
            .collect::<BTreeSet<_>>()
        {
            send(
                &mut socket,
                json!({"method":"subscribe", "subscription":feed}),
            )
            .await?;
        }
        self.socket = Some(socket);
        Ok(())
    }

    /// Read the next session boundary or data event. Continue polling after a disconnect
    /// to reconnect with capped backoff and restore the current subscriptions.
    /// # Errors
    /// Reports transport interruptions, server errors, malformed data or an empty feed set.
    pub async fn next_event(&mut self) -> Result<Event, Error> {
        if self.feeds.is_empty() {
            return Err(Error::Empty);
        }
        loop {
            let Some(socket) = self.socket.as_mut() else {
                self.connect().await?;
                return Ok(Event::Connected);
            };
            let result = read_message(socket).await;
            let msg = match result {
                Ok(msg) => msg,
                Err(err) => {
                    self.socket = None;
                    return Err(err);
                }
            };
            let Message::Text(text) = msg else { continue };
            let MessageBody { channel, data } = serde_json::from_str(&text)?;
            if let Some(event) = self.route(&channel, data)? {
                self.delay = Duration::from_millis(250);
                return Ok(event);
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

fn disconnected(e: impl std::fmt::Display) -> Error {
    Error::Disconnected(e.to_string())
}

async fn send(socket: &mut Socket, msg: Value) -> Result<(), Error> {
    timeout(IO_TIMEOUT, socket.send(Message::text(msg.to_string())))
        .await
        .map_err(disconnected)?
        .map_err(disconnected)
}

async fn read_message(socket: &mut Socket) -> Result<Message, Error> {
    let next = if let Ok(next) = timeout(Duration::from_secs(30), socket.next()).await {
        next
    } else {
        send(socket, json!({"method":"ping"})).await?;
        timeout(IO_TIMEOUT, socket.next())
            .await
            .map_err(disconnected)?
    };
    match next {
        None | Some(Ok(Message::Close(_))) => Err(disconnected("peer closed connection")),
        Some(result) => result.map_err(disconnected),
    }
}
