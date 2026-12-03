//! Public order book and trade subscriptions over one WebSocket.
use std::{collections::BTreeSet, time::Duration};

use futures_util::{SinkExt, StreamExt};
use outcome_hip4_core::read::{Book, Trade};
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
    /// Level-two order book snapshots.
    #[serde(rename = "l2Book")]
    Book {
        /// Exchange coin identifier.
        coin: String,
    },
    /// Recent trades as they arrive.
    #[serde(rename = "trades")]
    Trades {
        /// Exchange coin identifier.
        coin: String,
    },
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
        if self.feeds.insert(feed.clone()) {
            self.update("subscribe", &feed).await?;
        }
        Ok(())
    }

    /// Stop delivering a feed, including messages already in flight.
    /// # Errors
    /// A failed socket write closes that connection. Reconnect excludes the removed feed.
    pub async fn unsubscribe(&mut self, feed: &Subscription) -> Result<(), Error> {
        if self.feeds.remove(feed) {
            self.update("unsubscribe", feed).await?;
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
        for feed in &self.feeds {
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
            match channel.as_str() {
                "l2Book" => {
                    let book: Book = serde_json::from_value(data)?;
                    if self.feeds.contains(&Subscription::Book {
                        coin: book.coin.clone(),
                    }) {
                        self.delay = Duration::from_millis(250);
                        return Ok(Event::Book(book));
                    }
                }
                "trades" => {
                    let mut trades: Vec<Trade> = serde_json::from_value(data)?;
                    trades.retain(|t| {
                        self.feeds.contains(&Subscription::Trades {
                            coin: t.coin.clone(),
                        })
                    });
                    if !trades.is_empty() {
                        self.delay = Duration::from_millis(250);
                        return Ok(Event::Trades(trades));
                    }
                }
                "error" => return Err(Error::Protocol(data.to_string())),
                "subscriptionResponse" | "pong" => (),
                _ => return Err(Error::Protocol("unrecognized market stream channel".into())),
            }
        }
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
