# outcome-hip4-client

The network layer. Use it to read markets and accounts, trade outcome shares, submit deployer actions and stream market data. HTTP is blocking. The optional WebSocket client runs on Tokio. It re-exports the read API from `outcome-hip4-core` as `read` and `events`.

## Reading

```rust
use outcome_hip4_client::read::InfoClient;

let info = InfoClient::new("https://api.hyperliquid.xyz/info")?;
let catalog = info.priced_event_catalog()?;          // events with side midpoints
let positions = info.positions(account)?;            // named, marked outcome positions
```

In an async application, run blocking calls on a blocking thread.

## Trading

`ExchangeClient::new(Chain)` targets the official exchange. `with_endpoint` takes any trusted URL. Every write takes a `Context` (nonce, plus an optional vault and expiry), the expected signer address and a `sign` callback. The client builds the action, computes the digest, calls `sign`, recovers the signer and checks it, then POSTs once.

| Need | API |
| --- | --- |
| Limit order (GTC by default, or IOC, post-only) | `LimitOrder::new`, `place_limit` |
| Immediate order with a worst price | `LimitOrder::protected_buy` / `protected_sell` (IOC) |
| Native market order | `place_market`, `place_market_decimal` (`FrontendMarket`, wire price 0.99999 / 0.00001) |
| Decimal sizes with a minimum-notional check | `OrderSizing::limit`, then `place_checked_limits` (rounds price half-up to five places; $1 floor by default) |
| Several orders in one request | `place_limits`, or `place_orders` for mixed limit and market orders |
| Amend | `modify_order`, `modify_orders` (by exchange order ID, with a fresh client ID for each replacement) |
| Cancel | `cancel_order` (by client ID), `cancel_orders` (by exchange ID) |
| Cancel everything at a deadline | `schedule_cancel(Some(ms))`, refreshed with each new nonce; `None` disarms it. Needs at least five seconds of lead time. |
| Builder fees | `approve_builder_fee` (master wallet; zero revokes), `BuilderFee::with_splits`, `with_builder_fee`. Rates are tenths of a basis point. |
| Split, merge or negate shares | `convert_shares(ShareConversion::…)`, with `MergeAmount::Exact` or `MergeAmount::All` |
| Deployer actions | `submit` (revalidates the action first), `submit_activation` |
| Check an order | `InfoClient::order_status(account, cloid)` |

Batch calls sign one request and return a result per input, in input order. Some entries can succeed while others fail.

### When a write is uncertain

`ExchangeError` tells you whether a request was sent:

| Error | Meaning |
| --- | --- |
| `InvalidOrder`, `InvalidBuilder`, `InvalidAction`, `Signing`, `Signer` | Nothing was sent |
| `Rejected` | The exchange refused the request |
| `Unconfirmed { nonce, .. }` | The request may have landed. Check by client order ID, open orders or metadata before sending another. |

The client never retries a signed request and never follows redirects.

## Streaming (`ws` feature)

```rust
use outcome_hip4_client::ws::{MarketStream, Subscription};

let mut stream = MarketStream::new("wss://api.hyperliquid.xyz/ws");
stream.subscribe(Subscription::Book { coin: "#120".into() }).await?;
loop {
    match stream.next_event().await {
        Ok(event) => { /* … */ }
        Err(err) => eprintln!("{err}"), // the next call reconnects
    }
}
```

Subscriptions cover books, trades, candles, all mids, two-sided outcome prices, spot and perp asset contexts, and catalog changes. After a disconnect, the next read reconnects with capped backoff and restores the subscriptions. Each `Event::Connected` starts a new session: trades may have a gap, so refresh books, the account and the event catalog. Dropping the stream closes it. No background tasks are left running.

`chart::PriceFeed` loads candle history and then updates live. It reloads history after a reconnect. Outcome bars are built from midpoints, so they carry no volume. Perp bars come from the exchange's candles.

## Design

- **Small, explicit transport.** 15-second timeouts, a 1 MiB limit on write responses, no redirects, no automatic retries.
- **The caller owns keys and nonces.** The client never stores a key, and it signs only through the callback. Concurrent writers on one signer must coordinate nonces.
- **Validate before signing.** Prices, sizes, builder splits and deployer actions are checked before `sign` is called.

## Features

| Feature | Default | Adds |
| --- | --- | --- |
| `ws` | no | `ws::MarketStream` and `chart::PriceFeed` on Tokio |

## Dependencies

`outcome-hip4-core` (with `http`), `outcome-hip4-deployer`, `outcome-hip4-signing`, `reqwest` (blocking, rustls), `serde`, `serde_json`, `bigdecimal` (exact share sizes), `alloy-primitives`, `thiserror`. With `ws`: `tokio`, `tokio-tungstenite` (rustls), `futures-util`.

## Examples and tests

The runnable examples are listed in the [root README](../README.md#examples). `tests/exchange.rs` runs trading flows against a local mock exchange and replays [TypeScript fixtures](tests/parity). `tests/streams.rs` covers reconnects and subscription payloads.
