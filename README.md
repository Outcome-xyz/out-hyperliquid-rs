<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/Outcome-xyz/hip4/2b08a86c1c84cedb609056e0a38925f46b2be0f5/assets/outcome-icon-light.svg">
  <img src="https://raw.githubusercontent.com/Outcome-xyz/hip4/2b08a86c1c84cedb609056e0a38925f46b2be0f5/assets/outcome-icon-dark.svg" alt="Outcome" width="32" height="32">
</picture>

# out-hyperliquid-rs

[![CI status on main](https://github.com/Outcome-xyz/out-hyperliquid-rs/actions/workflows/ci.yml/badge.svg?branch=main&event=push)](https://github.com/Outcome-xyz/out-hyperliquid-rs/actions/workflows/ci.yml?query=branch%3Amain+event%3Apush)
[![Mobile workflow status on main](https://github.com/Outcome-xyz/out-hyperliquid-rs/actions/workflows/mobile.yml/badge.svg?branch=main&event=push)](https://github.com/Outcome-xyz/out-hyperliquid-rs/actions/workflows/mobile.yml?query=branch%3Amain+event%3Apush)
[![Minimum Rust version 1.94.1](https://img.shields.io/badge/MSRV-1.94.1-blue)](Cargo.toml)
[![MIT license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

Rust SDK for [Hyperliquid HIP-4 prediction markets](https://hyperliquid.gitbook.io/hyperliquid-docs/hyperliquid-improvement-proposals-hips/hip-4-outcome-markets). Read market prices, trade outcome shares, deploy and settle markets, and read HIP-3 builder-deployed perpetuals.

## Quick start

With Rust 1.94.1 or later, create a binary project and add the client from Git. The crates are not yet on crates.io.

```sh
cargo new hip4-quickstart
cd hip4-quickstart
cargo add outcome-hip4 --git https://github.com/Outcome-xyz/out-hyperliquid-rs
```

Save this as `src/main.rs` and run `cargo run`. It reads the first live outcome on mainnet and prints the midpoint for each side. Public reads need no wallet or API key.

```rust
use outcome_hip4::read::InfoClient;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let info = InfoClient::new("https://api.hyperliquid.xyz/info")?;
    let meta = info.outcome_meta()?;
    let Some(outcome) = meta.outcomes.first() else {
        println!("No live outcome markets.");
        return Ok(());
    };

    let [first, second] = info.market_price(outcome.outcome)?.midpoints;
    println!("Outcome {} — {}", outcome.outcome, outcome.name);
    println!("First side:  {}", first.as_deref().unwrap_or("unquoted"));
    println!("Second side: {}", second.as_deref().unwrap_or("unquoted"));
    Ok(())
}
```

Prices, sizes and balances use decimal strings. For async reads or deployer submissions, use `async` for `read::AsyncInfoClient` and `async,deployer` for `AsyncExchangeClient`.

## Examples

Run these commands from a checkout of this repository. Enable `ws` for WebSocket streams. Public reads default to mainnet unless noted; writes use testnet.

| Example source | Command |
| --- | --- |
| [List ten live markets, or show both sides of one](crates/hip4/examples/browse.rs) | `cargo run -p outcome-hip4 --example browse -- [--testnet] [OUTCOME_ID]` |
| [Browse and search events](crates/hip4/examples/events.rs) | `cargo run -p outcome-hip4 --example events -- [--testnet] categories \| list [all\|custom\|recurring] [QUERY] \| get EVENT_ID` |
| [Midpoints and two weeks of hourly candles](crates/hip4/examples/chart.rs) | `cargo run -p outcome-hip4 --example chart -- mainnet\|testnet QUERY first\|second` |
| [Stream a side coin's book and trades](crates/hip4/examples/stream.rs) (`market OUTCOME_ID` and `candle COIN INTERVAL` also work) | `cargo run -p outcome-hip4 --features ws --example stream -- [--testnet] COIN` |
| [Live testnet chart](crates/hip4/examples/live_chart.rs) (`perp COIN` for a perpetual) | `cargo run -p outcome-hip4 --features ws --example live_chart -- OUTCOME_ID first\|second` |
| [Balances, open orders, positions, activity and ledger](crates/hip4/examples/account.rs) | `cargo run -p outcome-hip4 --example account -- mainnet\|testnet ACCOUNT` |
| [Trade on testnet; run without arguments for usage](crates/hip4/examples/retail.rs) | `cargo run -p outcome-hip4 --features local-signer --example retail -- place\|status\|cancel\|modify …` |
| [Register or settle a testnet market](crates/hip4/examples/deployer.rs) | `cargo run -p outcome-hip4 --features deployer --example deployer -- register\|settle …` |

`retail` and `deployer` print the request and ask for an external signature as JSON (`r`, `s`, `v`). To sign `retail` orders automatically with an approved testnet agent, set `HL_TESTNET_AGENT_KEY_FILE` to a file holding its hex private key. Keep that file outside the checkout and readable only by you. `retail` writes each attempt to a file in the current directory before signing, so a timed-out order can still be found.

## Crates and features

| Crate | Default build | Optional features |
| --- | --- | --- |
| [`outcome-hip4`](crates/hip4) | Blocking HTTP for events, books, settlements, accounts, retail orders and share conversions | `ws` for streams, `async` for async reads, `local-signer` for local keys, `deployer` for venue administration, `rewards` for the payout service |
| [`outcome-hip3`](crates/hip3) | Blocking HTTP for builder DEX discovery, named instruments, books, trades and midpoints | `async` for async reads, `ws` for streams |
| [`outcome-hyperliquid`](crates/hyperliquid) | Offline signing digests, nonces, network identifiers and market data types | `http` for info and `http,verification` for signed exchange transport, `async` for async HTTP, `ws` for reconnecting streams, `verification` for recovery, `local-signer` for key signing |

A HIP-4 app needs one dependency. Set `default-features = false` to decode markets and build trading actions offline. Add `deployer` alone to build registration and settlement actions offline, or keep the default HTTP feature to submit them. Reading a settled outcome works with the defaults. HIP-4 HTTP enables signature verification. HIP-3 public reads work without it. The [mobile bindings](mobile) use the offline build with `local-signer`.

For HIP-3 market data, run `cargo run -p outcome-hip3 --example builder_market -- xyz`. HIP-3 trading and deployment are outside this release.

The old `outcome-hip4-core` and `outcome-hip4-client` packages remain Git compatibility re-exports. Direct signing, signer, trading and deployer imports move to `outcome_hip4::{signing, signer, actions, deployer}` with the corresponding features. The [parity matrix](PARITY.md) tracks coverage against the [TypeScript SDK](https://github.com/Outcome-xyz/hip4).

## Place an order

You need a funded account and a key that signs for it: the account's own key, or an API wallet the account approved in the Hyperliquid app. [Before you trade](crates/hip4/README.md#before-you-trade) covers the setup, which address goes where, and the nonce rules.

Every write takes a nonce, the expected signer address and a signing callback. With `local-signer` enabled, `LocalSigner` covers a key held in the process. A closure can call a remote signer or hardware wallet instead. Either way, the client recovers the address from the signature and refuses to submit if it isn't the expected signer.

```rust
use outcome_hip4::{ExchangeClient, read::Side, trading::{Direction, LimitOrder, OrderId}};
use outcome_hip4::signing::{Chain, Context, LocalSigner, NonceCounter};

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

The client also covers IOC, post-only, price-protected and native market orders, decimal sizing with a minimum-notional check, mixed batches, amendments, cancellations, scheduled cancel-all, builder fees and share conversions. See the [client README](crates/hip4).

## Deploy and settle a market

Enable `deployer` and build the action with `outcome_hip4::deployer`, then submit it with `ExchangeClient::submit`, or pass it to `outcome_hip4::signing::l1_action_digest` to sign elsewhere. Multisig is supported at the digest level. See the [deployer guide](crates/hip4/DEPLOYER.md).

## Mobile bindings

Swift apps import `OutcomeHip4`. Kotlin apps use `xyz.outcome.hip4`. Both build and sign actions offline. The app manages key storage and submits the signed action. Use `just ios` to build the Swift package’s XCFramework or `just android --release-zip` to build the Android AAR. The [mobile guide](mobile/README.md) covers prerequisites, key handling, Android packaging, device tests and release checksums.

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
