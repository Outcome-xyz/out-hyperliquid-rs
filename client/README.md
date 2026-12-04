# outcome-hip4-client

The network layer. Use it to read markets and accounts, trade outcome shares, submit deployer actions and stream market data. HTTP is blocking by default. The optional WebSocket client runs on Tokio. It re-exports the read API from `outcome-hip4-core` as `read` and `events`.

## Reading

```rust
use outcome_hip4_client::read::InfoClient;

let info = InfoClient::new("https://api.hyperliquid.xyz/info")?;
let catalog = info.priced_event_catalog()?;          // events with side midpoints
let positions = info.positions(account)?;            // named, marked outcome positions
```

Enable the `async` feature for `read::AsyncInfoClient` and `AsyncExchangeClient`. The async clients cover typed info reads and deployer submissions, including `submit_signed` for a signature obtained earlier. Retail trading and portfolio helpers use the blocking client. Run those on a blocking thread in a Tokio application.

Attach a `read::Observer` with `with_observer` to record HTTP call outcomes and elapsed time. If an async submission future is dropped after transmission, reconcile the action before submitting again.

## Before you trade

Signed requests need three things.

1. **A funded account.** This is the address that holds balances and positions. Fund it in the Hyperliquid app: the SDK has no deposit, transfer or withdrawal actions yet.
2. **A key that signs for it.** Use either the account's own key or an API wallet (agent) the account has approved. Approve agents in the Hyperliquid app, once per network; the SDK can't approve them yet. Agents suit automation because they only sign trading actions. Transfers, withdrawals and builder-fee approvals need the account's own key.
3. **A signing callback.** For a key held in the process, use `LocalSigner`. For a hardware wallet, HSM or custodian, write a closure that returns `Signature::from_parts(r, s, v)`. Either way, the client recovers the signer before posting.

```rust
use outcome_hip4_signing::{Chain, Context, LocalSigner, NonceCounter};

let signer = LocalSigner::from_hex(&std::fs::read_to_string(&key_file)?)?; // agent key
let nonces = NonceCounter::new();                                         // one per signer
let client = ExchangeClient::new(Chain::Testnet)?;
client.place_limit(&order, Context::new(nonces.next()), signer.address(), signer.callback())?;
```

Use the right address in each place:

| Where | Address |
| --- | --- |
| Reads: balances, orders, positions, `order_status` | The account. An agent's address returns empty results. |
| The `signer` argument | The key that signs: the account or its agent |
| `Context::vault` | The subaccount or vault you trade for, if any |

**Nonces.** Hyperliquid tracks nonces per signer. A nonce must be within two days before and one day after the current time in milliseconds, must be higher than the smallest of that signer's 100 highest nonces, and can never be reused. In practice:

- Keep one `NonceCounter` per signer and share it across threads.
- Use a separate agent for each process and each subaccount. Subaccounts signed by one agent share its nonces.
- Don't reuse an agent's address after it is removed or expires. Its old signed requests could be replayed.
- If you send more than one request per millisecond, save `nonces.last()` and resume with `NonceCounter::after`.

The network is part of the signature. If `Chain` doesn't match the endpoint, the exchange recovers a different signer and rejects the request.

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
| `NotSent { nonce, .. }` | Request construction failed or the connection could not be opened. No signed request was written. |
| `Rejected` | The exchange refused the request |
| `Unconfirmed { nonce, .. }` | The request may have landed. Check by client order ID, open orders or metadata before sending another. |

The client never retries a signed request and never follows redirects. A gateway error such as HTTP 502 or 429 leaves the submission unconfirmed even if its body reports a rejection.

When updating from an earlier revision, add a fallback arm to exhaustive matches on `ExchangeError` and `read::Error`. Both enums are now non-exhaustive. Read timeouts have their own `read::Error::Timeout` variant.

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
- **The caller owns keys and nonces.** The client never stores a key and signs only through the callback. `LocalSigner` and `NonceCounter` are conveniences from `outcome-hip4-signing`, not requirements.
- **Validate before signing.** Prices, sizes, builder splits and deployer actions are checked before `sign` is called.

## Features

| Feature | Default | Adds |
| --- | --- | --- |
| `ws` | no | `ws::MarketStream` and `chart::PriceFeed` on Tokio |

## Dependencies

`outcome-hip4-core` (with `http`), `outcome-hip4-deployer`, `outcome-hip4-signing`, `reqwest` (blocking, rustls), `serde`, `serde_json`, `bigdecimal` (exact share sizes), `alloy-primitives`, `thiserror`. With `ws`: `tokio`, `tokio-tungstenite` (rustls), `futures-util`.

## Examples and tests

The runnable examples are listed in the [root README](../README.md#examples). `tests/exchange.rs` runs trading flows against a local mock exchange and replays [TypeScript fixtures](tests/parity). `tests/streams.rs` covers reconnects and subscription payloads.
