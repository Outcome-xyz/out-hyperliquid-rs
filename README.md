<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/Outcome-xyz/hip4/2b08a86c1c84cedb609056e0a38925f46b2be0f5/assets/outcome-icon-light.svg">
  <img src="https://raw.githubusercontent.com/Outcome-xyz/hip4/2b08a86c1c84cedb609056e0a38925f46b2be0f5/assets/outcome-icon-dark.svg" alt="Outcome" width="32" height="32">
</picture>

# outcome-hyperliquid-rs

[![CI status on main](https://github.com/Outcome-xyz/outcome-hyperliquid-rs/actions/workflows/ci.yml/badge.svg?branch=main&event=push)](https://github.com/Outcome-xyz/outcome-hyperliquid-rs/actions/workflows/ci.yml?query=branch%3Amain+event%3Apush)
[![Mobile workflow status on main](https://github.com/Outcome-xyz/outcome-hyperliquid-rs/actions/workflows/mobile.yml/badge.svg?branch=main&event=push)](https://github.com/Outcome-xyz/outcome-hyperliquid-rs/actions/workflows/mobile.yml?query=branch%3Amain+event%3Apush)
[![Minimum Rust version 1.94.1](https://img.shields.io/badge/MSRV-1.94.1-blue)](Cargo.toml)
[![MIT license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

Rust SDK for Hyperliquid, developed by [Outcome Labs](https://outcome.xyz).
Discover, trade, deploy and settle [HIP-4 prediction markets](https://hyperliquid.gitbook.io/hyperliquid-docs/hyperliquid-improvement-proposals-hips/hip-4-outcome-markets).
Discover [HIP-3 builder-deployed perpetuals](https://hyperliquid.gitbook.io/hyperliquid-docs/hyperliquid-improvement-proposals-hips/hip-3-builder-deployed-perpetuals) and read or stream their market data. HIP-3 support is read-only.

## Crates and features

Most apps depend directly on `outcome-hip4` or `outcome-hip3`. Both use `outcome-hip` for shared protocol types and transports.

| Crate | Default build | Optional features |
| --- | --- | --- |
| [`outcome-hip`](crates/hip) | Offline primitives | `http` · public reads<br>`verification` · signer recovery<br>`async` · async HTTP<br>`ws` · market streams<br>`local-signer` · key signing |
| [`outcome-hip4`](crates/hip4) | `http`<br>`templates` | `ws` · market streams<br>`async` · async reads<br>`deployer` · venue admin<br>`rewards` · payouts<br>`local-signer` · key signing |
| [`outcome-hip3`](crates/hip3) | Blocking HTTP<br>Market data | `async` · async reads<br>`ws` · market streams<br>`verification` · signer recovery<br>`local-signer` · key signing |

In `outcome-hip`, enable both `http` and `verification` to submit signed requests.

In `outcome-hip4`, `http` enables blocking reads and trading, including signer verification and templates. For offline market decoding and order construction, set `default-features = false`. Add `templates` for template and event support, `verification` for signer recovery, or `deployer` for registration and settlement actions.

## Quick start

From a checkout, try either public mainnet example without a wallet or API key:

```sh
# List live HIP-4 outcome markets
cargo run -p outcome-hip4 --example browse

# Show a HIP-3 instrument on the xyz DEX, its midpoint and its best bid and ask
cargo run -p outcome-hip3 --example builder_market -- xyz
```

## Live HIP-4 testnet checks

| Command | What it does |
| --- | --- |
| `just testnet::read` | Validates live HTTP and WebSocket order books. No wallet needed. |
| `just testnet::account "$HL_TESTNET_ACCOUNT"` | Prints the owner's balances, positions, open orders, activity and ledger updates as JSON. Requires only the public address. |
| `just testnet::trade` | Selects a market, places a post-only buy, updates its price and cancels it. Submits signed testnet orders. |

For the account report, export the owner's public address as `HL_TESTNET_ACCOUNT`. For the signed test, fund the owner, approve an agent and export its key file path as `HL_TESTNET_AGENT_KEY_FILE`. See [account setup](TESTNET_ACCOUNT.md) and the [trade runbook](TESTNET.md#place-modify-and-cancel) for order limits and recovery.

## Read outcome prices

With Rust 1.94.1 or later, create a binary project and add the client from Git. The crates are not yet on crates.io.

```sh
cargo new hip4-quickstart
cd hip4-quickstart
cargo add outcome-hip4 --git https://github.com/Outcome-xyz/outcome-hyperliquid-rs
```

Save this as `src/main.rs` and run `cargo run`. It reads the first live outcome on mainnet and prints the midpoint for each side. Public reads need no wallet or API key.

```rust
use outcome_hip4::read::InfoClient;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let info = InfoClient::new(outcome_hip4::network::MAINNET_INFO_URL)?;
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

Prices, sizes and balances use decimal strings. Enable `async` for nonblocking reads with `read::AsyncInfoClient`.

### Examples

Run these public reads from the repository root. Stop a live stream with Ctrl-C.

| Example | Command |
| --- | --- |
| [List recurring events](crates/hip4/examples/events.rs) | `cargo run -p outcome-hip4 --example events -- list recurring` |
| [Read hourly candles](crates/hip4/examples/chart.rs) | `cargo run -p outcome-hip4 --example chart -- mainnet '' first` |
| [Stream book and trades](crates/hip4/examples/stream.rs) | `cargo run -p outcome-hip4 --features ws --example stream -- BTC` |
| [Follow a live testnet chart](crates/hip4/examples/live_chart.rs) | `cargo run -p outcome-hip4 --features ws --example live_chart -- perp BTC` |
| [Read wallet portfolio](crates/hip4/examples/account.rs) | `cargo run -p outcome-hip4 --example account -- mainnet 0x0000000000000000000000000000000000000001` |

## Place an order

You need a funded account and a key that signs for it: the account's own key, or an API wallet the account approved in the Hyperliquid app. [Before you trade](crates/hip4/README.md#before-you-trade) covers signer selection, account addresses and nonce rules.

For the integration excerpt below, enable local signing in your application:

```sh
cargo add outcome-hip4 --git https://github.com/Outcome-xyz/outcome-hyperliquid-rs --features local-signer
```

Supply the agent's `key_file` path, a live testnet `outcome` ID, a fresh 16-byte client order ID (`cloid`) and a positive whole-share count (`shares`, a `NonZeroU64`). The client verifies the signature against the expected signer address before submission. A signing callback can also use a remote signer or hardware wallet.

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

When submitting orders:

- **Signed requests are posted once and never retried.** `ExchangeError::Unconfirmed` means the write may have landed. Check order status by client order ID, or the account, before sending anything else.
- **Save the client order ID before signing.** It is how you find an order after a timeout.
- **One nonce sequence per signer.** Share one `NonceCounter` per signer, and give each process its own agent.

New HIP-4 orders placed through `ExchangeClient` include Outcome’s builder code with a **0% builder fee**. Optional [sub-builders](crates/hip4/README.md#builder-code) require distinct addresses. Set a custom builder with `with_builder_fee(Some(builder))` or omit the code with `with_builder_fee(None)`. Standard exchange fees still apply.

The client also covers IOC, post-only, price-protected and native market orders, decimal sizing with a minimum-notional check, mixed batches, amendments, cancellations, scheduled cancel-all, builder fees and share conversions. See the [HIP-4 trading guide](crates/hip4).

For a runnable place–modify–cancel example, use [`just testnet::trade`](TESTNET.md#place-modify-and-cancel). The separate [retail example](crates/hip4/examples/retail.rs) also supports external signatures.

## Deploy and settle a market

Enable `deployer` to build an action with `outcome_hip4::deployer`. With HTTP enabled, `ExchangeClient::submit` signs through your callback. Use `submit_signed` when you already have the signature. Enable `async,deployer` for `AsyncExchangeClient`. The SDK also provides multisig digests. See the [deployer guide](crates/hip4/DEPLOYER.md) and [testnet deployment example](crates/hip4/examples/deployer.rs).

## Mobile bindings

Swift apps import `OutcomeHip4`. Kotlin apps use `xyz.outcome.hip4`. Both build and sign actions offline. The app manages key storage and submits the signed action. Use `just mobile::ios` to build the Swift package’s XCFramework or `just mobile::android --release-zip` to build the Android AAR. The [mobile guide](mobile/README.md) covers prerequisites, key handling, Android packaging, device tests and release checksums.

## What the SDK guarantees

- **Signing matches the reference vectors.** L1 actions use ordered MessagePack fields to compute the connection ID that goes into the signing digest. Wallet approvals such as builder-fee approval use EIP-712 typed data directly. Tests compare encodings and digests against the Hyperliquid Python SDK.
- **Order inputs are checked before signing.** HIP-4 order builders validate prices and sizes and encode decimal amounts in canonical form. Wire types lowercase addresses where the exchange expects address strings.
- **Trading behaviour is checked against the TypeScript SDK.** The [parity matrix](PARITY.md) distinguishes fixture coverage from flows exercised on testnet.

## Development

```sh
just test                  # workspace tests, parity fixtures and doctests
just ci                    # fmt, clippy, docs, feature combinations, MSRV, tests
just parity::python-check  # regenerate the Python SDK vectors and check for drift
just parity::hip4-check    # check the mobile trading vectors against the TypeScript SDK
TS_SDK=../hip4 just parity::ts-check  # compare fixtures with a TypeScript SDK checkout
```

## Licence

[MIT](LICENSE) © 2026 Outcome Labs.
