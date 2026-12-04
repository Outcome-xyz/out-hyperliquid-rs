# out-hyperliquid-rs

A Rust SDK for [Hyperliquid HIP-4 outcome markets](https://hyperliquid.gitbook.io/hyperliquid-docs/hyperliquid-improvement-proposals-hips/hip-4-outcome-markets), the on-chain prediction markets: read markets and accounts, trade outcome shares, deploy and settle markets, and compute the exact digests your wallet signs.

It is the Rust counterpart of the TypeScript SDK [`@outcome.xyz/hip4`](https://github.com/Outcome-xyz/hip4). [PARITY.md](PARITY.md) tracks what is covered and how it is verified. Support for HIP-3 builder-deployed perpetuals is planned.

## Crates

| Crate | Use it to | Network |
| --- | --- | --- |
| [`outcome-hip4-client`](client) | Read markets and accounts, trade, submit deployer actions, stream market data | HTTP (blocking or opt-in async for typed reads and deployer submissions), WebSocket (Tokio, `ws` feature) |
| [`outcome-hip4-core`](core) | Decode outcomes and questions, validate and render market templates, browse events | None by default; `http` adds read clients |
| [`outcome-hip4-deployer`](deployer) | Build venue activation, registration, settlement and sub-deployer actions | None |
| [`outcome-hip4-signing`](signing) | Compute L1 and multisig signing digests, sign with a local key, issue nonces, recover and verify signers | None |
| [`outcome-hip4-trading`](trading) | Build mobile trading actions, format prices and prepare wallet approval data | None |
| [`outcome-hip4-signer`](signer) | Sign a digest or L1 action with a key supplied for one call | None |
| [`outcome-hip4-uniffi`](mobile/uniffi) | Call the trading builders and agent signer from Swift or Kotlin | None |

`client` depends on `core`, `deployer` and `signing`, and re-exports the read API. Most Rust applications only need `client`.

## Install

The crates are not on crates.io yet. Add the client from Git:

```sh
cargo add outcome-hip4-client --git https://github.com/Outcome-xyz/out-hyperliquid-rs --features ws
```

Rust 1.94.1 or later.

## Read a market

Public reads need no wallet or API key.

```rust
use outcome_hip4_client::read::{InfoClient, Side, side_coin};

let info = InfoClient::new("https://api.hyperliquid.xyz/info")?;
let meta = info.outcome_meta()?;
let outcome = &meta.outcomes[0];
let book = info.book(&side_coin(outcome.outcome, Side::First))?;
let price = info.market_price(outcome.outcome)?; // both sides, from one snapshot
```

For discovery, `info.event_catalog()` returns a snapshot you can filter with `list(EventQuery)` and look up with `get(id)`. Prices, sizes and balances stay decimal strings, so you choose the arithmetic.

## Place an order

You need a funded account and a key that signs for it: the account's own key, or an API wallet the account approved in the Hyperliquid app. [Before you trade](client/README.md#before-you-trade) covers the setup, which address goes where, and the nonce rules.

Every write takes a nonce, the expected signer address and a signing callback. `LocalSigner` covers a key held in the process. A closure can call a remote signer or hardware wallet instead. Either way, the client recovers the address from the signature and refuses to submit if it isn't the expected signer.

```rust
use outcome_hip4_client::{ExchangeClient, read::Side, trading::{Direction, LimitOrder, OrderId}};
use outcome_hip4_signing::{Chain, Context, LocalSigner, NonceCounter};

let signer = LocalSigner::from_hex(&std::fs::read_to_string(&key_file)?)?;
let nonces = NonceCounter::new();
let client = ExchangeClient::new(Chain::Testnet)?;
let id = OrderId::new(outcome, Side::First, cloid)?;          // cloid: a fresh 16-byte client order ID
let order = LimitOrder::new(id, Direction::Buy, "0.51", shares)?;
let receipt = client.place_limit(&order, Context::new(nonces.next()), signer.address(), signer.callback())?;
```

Three rules keep writes safe:

- **Signed requests are posted once and never retried.** `ExchangeError::Unconfirmed` means the write may have landed. Check order status by client order ID, or the account, before sending anything else.
- **Save the client order ID before signing.** It is how you find an order after a timeout.
- **One nonce sequence per signer.** Share one `NonceCounter` per signer, and give each process its own agent.

The client also covers IOC, post-only, price-protected and native market orders, decimal sizing with a minimum-notional check, mixed batches, amendments, cancellations, scheduled cancel-all, builder fees and share conversions. See the [client README](client).

## Deploy and settle a market

Build the action with `outcome-hip4-deployer`, then submit it with `ExchangeClient::submit`, or pass it to `outcome_hip4_signing::l1_action_digest` to sign elsewhere. Multisig is supported at the digest level. See the [deployer README](deployer).

## Mobile bindings

Swift apps import `OutcomeHip4`. Kotlin apps use `xyz.outcome.hip4`. Both build and sign actions offline. The app manages key storage and submits the signed action. Use `just ios` to build the Swift package’s XCFramework or `just android --release-zip` to build the Android AAR. The [mobile guide](mobile/README.md) covers prerequisites, key handling, Android packaging, device tests and release checksums.

## Examples

All examples are in [`client/examples`](client/examples). Public reads default to mainnet unless noted; writes use testnet.

| Command | Does |
| --- | --- |
| `cargo run --example browse -- [--testnet] [OUTCOME_ID]` | List ten live markets, or show both sides of one |
| `cargo run --example events -- [--testnet] categories \| list [all\|custom\|recurring] [QUERY] \| get EVENT_ID` | Browse and search events |
| `cargo run --example chart -- mainnet\|testnet QUERY first\|second` | Midpoints and two weeks of hourly candles |
| `cargo run --features ws --example stream -- [--testnet] COIN` | Stream a side coin's book and trades (`market OUTCOME_ID` and `candle COIN INTERVAL` also work) |
| `cargo run --features ws --example live_chart -- OUTCOME_ID first\|second` | Live testnet chart (`perp COIN` for a perpetual) |
| `cargo run --example account -- mainnet\|testnet ACCOUNT` | Balances, open orders, positions, activity and ledger |
| `cargo run --example retail -- place\|status\|cancel\|modify …` | Trade on testnet; run without arguments for usage |
| `cargo run --example deployer -- register\|settle …` | Register or settle a testnet market |

`retail` and `deployer` print the request and ask for an external signature as JSON (`r`, `s`, `v`). To sign `retail` orders automatically with an approved testnet agent, set `HL_TESTNET_AGENT_KEY_FILE` to a file holding its hex private key. Keep that file outside the checkout and readable only by you. `retail` writes each attempt to a file in the current directory before signing, so a timed-out order can still be found.

## What the SDK guarantees

- **Digests match the reference.** Action encodings and signing digests are tested against vectors generated by the official Hyperliquid Python SDK, not by Outcome code. Trading behaviour is tested against fixtures from the TypeScript SDK.
- **Wire order is fixed at compile time.** Signatures cover a MessagePack encoding whose field order follows struct declaration order. Reordering a field of a wire type is a breaking protocol change.
- **Addresses are signed lowercase, decimals canonical.** Checksummed addresses and decimals with trailing zeros hash differently from what the exchange expects. The types prevent both.
- **Inputs are validated before signing.** Invalid prices, sizes, templates or settlements return an error before your signer is called.

## Development

```sh
just test      # workspace tests, parity fixtures and doctests
just ci        # fmt, clippy, docs, feature combinations, MSRV, tests
just vectors   # regenerate the Python SDK vectors and check for drift
just vectors-hip4 # check the mobile trading vectors against the TypeScript SDK
just parity-ts # regenerate the TypeScript fixtures and check for drift (TS_SDK=path)
```

## Licence

[MIT](LICENSE) © 2026 Outcome Labs.
