//! Subscription framing, reconnect replay, stale data and unsubscribe over loopback.
#![cfg(feature = "ws")]
use futures_util::{SinkExt, StreamExt};
use outcome_hip4_client::ws::{Error, Event, MarketStream, Subscription};
use serde_json::{Value, json};
use tokio::{
    net::{TcpListener, TcpStream},
    time::{Duration, timeout},
};
use tokio_tungstenite::{WebSocketStream, accept_async, tungstenite::Message};

async fn request(socket: &mut WebSocketStream<TcpStream>, method: &str, feed: &str) {
    let msg = socket.next().await.unwrap().unwrap();
    let wire: Value = serde_json::from_str(msg.to_text().unwrap()).unwrap();
    assert_eq!(
        wire,
        json!({"method":method,"subscription":{"type":feed,"coin":"#70"}})
    );
}

#[tokio::test]
async fn subscriptions_survive_reconnect_and_ignore_removed_feeds() {
    timeout(Duration::from_secs(5), async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut client = MarketStream::new(format!("ws://{}",listener.local_addr().unwrap()));
        let peer = tokio::spawn(async move {
            let mut first = accept_async(listener.accept().await.unwrap().0).await.unwrap();
            request(&mut first, "subscribe","l2Book").await;
            request(&mut first, "subscribe","trades").await;
            first.close(None).await.unwrap();
            let mut second = accept_async(listener.accept().await.unwrap().0).await.unwrap();
            request(&mut second,"subscribe","l2Book").await;
            request(&mut second,"subscribe","trades").await;
            request(&mut second,"unsubscribe","l2Book").await;
            for msg in [json!({"channel":"l2Book","data":{"coin":"#70","time":1,"levels":[[],[]]}}),
                json!({"channel":"trades","data":[{"coin":"#70","time":2,"px":"0.51","sz":"1","tid":7,"side":"B"}]})] {
                second.send(Message::text(msg.to_string())).await.unwrap();
            }
            request(&mut second,"unsubscribe","trades").await;
        });
        let book = Subscription::Book { coin:"#70".into() };
        let trades = Subscription::Trades { coin:"#70".into() };
        client.subscribe(book.clone()).await.unwrap();
        client.subscribe(book.clone()).await.unwrap();
        client.subscribe(trades.clone()).await.unwrap();
        assert!(matches!(client.next_event().await.unwrap(),Event::Connected));
        assert!(matches!(client.next_event().await,Err(Error::Disconnected(_))));
        assert!(matches!(client.next_event().await.unwrap(),Event::Connected));
        client.unsubscribe(&book).await.unwrap();
        assert!(matches!(client.next_event().await.unwrap(),Event::Trades(v) if v[0].tid==7));
        client.unsubscribe(&trades).await.unwrap();
        assert!(matches!(client.next_event().await,Err(Error::Empty)));
        peer.await.unwrap();
    }).await.unwrap();
}
