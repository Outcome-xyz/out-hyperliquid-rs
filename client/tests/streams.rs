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

#[tokio::test]
async fn shared_mids_subscription_survives_reconnect_and_unsubscribes_once() {
    timeout(Duration::from_secs(5), async {
        let listener=TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut client=MarketStream::new(format!("ws://{}",listener.local_addr().unwrap()));
        let peer=tokio::spawn(async move {
            for reconnect in [false,true] {
                let mut ws=accept_async(listener.accept().await.unwrap().0).await.unwrap();
                let msg=ws.next().await.unwrap().unwrap();
                assert_eq!(serde_json::from_str::<Value>(msg.to_text().unwrap()).unwrap(),json!({"method":"subscribe","subscription":{"type":"allMids"}}));
                if !reconnect { ws.close(None).await.unwrap(); continue; }
                for mids in [json!({"#70":"0.4"}),json!({"#80":"0.5"}),json!({"#71":"0"})] {
                    ws.send(Message::text(json!({"channel":"allMids","data":{"mids":mids}}).to_string())).await.unwrap();
                }
                let msg=ws.next().await.unwrap().unwrap();
                assert_eq!(serde_json::from_str::<Value>(msg.to_text().unwrap()).unwrap(),json!({"method":"unsubscribe","subscription":{"type":"allMids"}}));
            }
        });
        let tracked=Subscription::Price{outcome:7};
        client.subscribe(tracked.clone()).await.unwrap();
        assert!(matches!(client.next_event().await.unwrap(),Event::Connected));
        client.subscribe(Subscription::AllMids).await.unwrap();
        assert!(matches!(client.next_event().await,Err(Error::Disconnected(_))));
        assert!(matches!(client.next_event().await.unwrap(),Event::Connected));
        assert!(matches!(client.next_event().await.unwrap(),Event::Mids{all:Some(_),prices} if prices.len()==1 && prices[0].midpoints[1].is_none()));
        client.unsubscribe(&Subscription::AllMids).await.unwrap();
        assert!(matches!(client.next_event().await.unwrap(),Event::Mids{all:None,prices} if prices[0].midpoints==[None,Some("0".into())]));
        client.unsubscribe(&tracked).await.unwrap();
        peer.await.unwrap();
    }).await.unwrap();
}

#[tokio::test]
async fn typed_context_and_catalog_events_use_ts_wire_channels() {
    use outcome_hip4_client::ws::CatalogUpdate;
    let f: Value =
        serde_json::from_str(include_str!("../../core/tests/parity/market-data.json")).unwrap();
    let subs = [
        Subscription::Price { outcome: 7 },
        Subscription::AllMids,
        Subscription::AssetContext { coin: "#70".into() },
        Subscription::AssetContext { coin: "BTC".into() },
        Subscription::SpotContexts,
        Subscription::Catalog,
    ];
    for (sub, row) in subs.iter().zip(f["subscriptions"].as_array().unwrap()) {
        assert_eq!(serde_json::to_value(sub).unwrap(), row["sub"]);
    }
    let spot = json!({"coin":"#70","markPx":"0.6","prevDayPx":"0.4","dayNtlVlm":"1","dayBaseVlm":"2","midPx":null,"circulatingSupply":"4","totalSupply":"4"});
    let perp = json!({"markPx":"1","prevDayPx":"1","dayNtlVlm":"2","oraclePx":"1","openInterest":"2","funding":"0"});
    let updates = json!([{"outcomeCreated":{"name":"new","outcome":7}},{"outcomeSettled":7},{"questionUpdated":{"question":3,"name":"changed"}},{"questionSettled":3}]);
    timeout(Duration::from_secs(5),async {
        let listener=TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut client=MarketStream::new(format!("ws://{}",listener.local_addr().unwrap()));
        for sub in subs.into_iter().skip(2){client.subscribe(sub).await.unwrap();}
        let peer=tokio::spawn(async move {
            let mut ws=accept_async(listener.accept().await.unwrap().0).await.unwrap();
            for _ in 0..4 {ws.next().await.unwrap().unwrap();}
            for (i,data) in [(2,json!({"coin":"#80","ctx":{}})),(2,json!({"coin":"#70","ctx":spot})),(3,json!({"coin":"BTC","ctx":perp})),(4,json!([spot])),(5,updates)]{
                ws.send(Message::text(json!({"channel":f["subscriptions"][i]["channel"],"data":data}).to_string())).await.unwrap();
            }
        });
        assert!(matches!(client.next_event().await.unwrap(),Event::Connected));
        assert!(matches!(client.next_event().await.unwrap(),Event::SpotContext(s) if s.ctx.mid_px.is_none()));
        assert!(matches!(client.next_event().await.unwrap(),Event::PerpContext(p) if p.ctx.oracle_px=="1"));
        assert!(matches!(client.next_event().await.unwrap(),Event::SpotContexts(s) if s[0].coin=="#70"));
        assert!(matches!(client.next_event().await.unwrap(),Event::Catalog(v) if matches!(v.as_slice(),[CatalogUpdate::OutcomeCreated(_),CatalogUpdate::OutcomeSettled(7),CatalogUpdate::QuestionUpdated(_),CatalogUpdate::QuestionSettled(3)])));
        peer.await.unwrap();
    }).await.unwrap();
}
