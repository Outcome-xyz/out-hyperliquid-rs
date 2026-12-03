# out-hyperliquid-rs

A Rust SDK for [Hyperliquid HIP-4 outcome markets](https://hyperliquid.gitbook.io/hyperliquid-docs/hyperliquid-improvement-proposals-hips/hip-4-outcome-markets). Use it to decode market data, build deployer actions, or prepare a transaction for your wallet to sign.

Support for [HIP-3 builder-deployed perpetuals](https://hyperliquid.gitbook.io/hyperliquid-docs/hyperliquid-improvement-proposals-hips/hip-3-builder-deployed-perpetuals) is planned.

## Quick start

Read a market snapshot and print the underlying asset and threshold for each price market that has both. You’ll need Rust 1.94.1 or later.

```sh
cargo new hip4-demo
cd hip4-demo
cargo add outcome-hip4-core --git https://github.com/Outcome-xyz/out-hyperliquid-rs
cargo add serde_json
```

Replace `src/main.rs` with:

```rust
use outcome_hip4_core::{OutcomeMeta, read_deployed_outcomes};
use std::io;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let snapshot: OutcomeMeta = serde_json::from_reader(io::stdin().lock())?;
    for market in read_deployed_outcomes(&snapshot.outcomes, &snapshot.questions, None) {
        if let (Some(asset), Some(threshold)) = (market.perp, market.threshold) {
            println!("#{}: {asset} threshold {threshold}", market.outcome_id);
        }
    }
    Ok(())
}
```

Try it with a sample snapshot:

```sh
echo '{"outcomes":[{"outcome":7,"name":"template:binaryPrice4","description":"perp:BTC|threshold:50000"}],"questions":[]}' | cargo run --quiet
# Output: #7: BTC threshold 50000
```

For live data, pipe the mainnet response into the same program. Hyperliquid documents the `outcomeMeta` and `outcomeTemplates` requests in the [HIP-4 read API](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/hip-4-deployer-actions#read-api).

```sh
curl -fsS https://api.hyperliquid.xyz/info \
  -H 'Content-Type: application/json' -d '{"type":"outcomeMeta"}' | cargo run --quiet
```

## HTTP and live market data

Use `outcome-hip4-client` for blocking HTTP reads and signed deployer requests. Its
`read::InfoClient` fetches templates, outcome and token metadata, settlements, books,
and recent trades. `read::RewardsClient` reads public reward totals and finalized periods.
In async applications, run the blocking HTTP clients on a blocking thread.

```rust
use outcome_hip4_client::read::InfoClient;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let info = InfoClient::new("https://api.hyperliquid.xyz/info")?;
    let snapshot = info.outcome_meta()?;
    println!("{} live outcomes", snapshot.outcomes.len());
    Ok(())
}
```

Enable the client's `ws` feature to subscribe to books and trades with Tokio. From a checkout:

```sh
cargo run -p outcome-hip4-client --features ws --example stream -- BTC
```

Pass a side coin such as `'#70'` for outcome 7, side 0. A new `Connected` event marks
each session. Continue polling after `Disconnected` to reconnect and restore your feeds.
Use a fresh book snapshot after reconnect. Trades may have gaps during an interruption.

## Choose a crate

| If you want to… | Use |
| --- | --- |
| Fetch snapshots, submit signed deployer actions, or stream public market data | [`outcome-hip4-client`](client/src/lib.rs) |
| Decode outcomes and their parent questions, inspect venue permissions, or validate and render market templates | [`outcome-hip4-core`](core/src/lib.rs) |
| Build actions to activate a venue, register or settle markets, or grant sub-deployer permissions | [`outcome-hip4-deployer`](deployer/src/lib.rs) |
| Compute signing digests for a single signer or multisig, or recover the address that signed a digest | [`outcome-hip4-signing`](signing/src/lib.rs) |

Core, deployer, and signing work offline by default. Applications supply their own signer. TypeScript users can use the [companion SDK](https://github.com/Outcome-xyz/hip4).

## Signing deployer actions

For wire formats and worked examples, see Hyperliquid’s [deployer action reference](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/hip-4-deployer-actions) and [signing guide](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/signing).

Build the action with `outcome-hip4-deployer`, then pass it to `l1_action_digest` with the network and nonce. The result is the digest your wallet signs. For multisig, each inner signer signs an `agent_digest` derived from `multisig_inner_connection_id`. Once their signatures are assembled, the leader signs `MultiSigAction::leader_digest`. Use the same nonce, vault, and expiry throughout. [Deployer example](deployer/src/lib.rs) · [Signing examples](signing/tests/parity.rs)

If you load an action from storage, call `OutcomeDeploy::revalidate()` before signing. For whole-question settlement, also compare the batch with current question metadata to confirm it covers every remaining outcome. [Settlement builder](deployer/src/settlement.rs)

### Register and settle on testnet

Signed submission has been exercised against a local test exchange.

The [testnet example](client/examples/deployer.rs) uses an authorized deployer or agent
address and a caller-controlled raw-digest signer. It fetches the registry, validates a
standalone template, prints the action for review, and asks for a signature as JSON
(`r`, `s`, `v`). Choose a current template and supply its keyword values as a JSON object.

```sh
cargo run -p outcome-hip4-client --example deployer -- register "$SIGNER" "$VENUE" "$TEMPLATE" "$KEYWORDS_JSON"
cargo run -p outcome-hip4-client --example deployer -- settle "$SIGNER" "$VENUE" "$OUTCOME_ID" "$FIRST_SIDE_FRACTION"
```

Registration consumes venue capacity. Verify the reported ID and contract before the
separate settlement command, which pays out the specified fraction to the first side.
The client posts once. If it returns `ExchangeError::Unconfirmed`, check the live
or settled outcome before considering another submission. Concurrent callers must
coordinate nonces per signer.

## Development

Run `just test` for the workspace tests or `just ci` for the full checks, including the minimum Rust version. The test suite checks action encoding and signing digests against fixtures generated by the Hyperliquid Python SDK. Run `just vectors` to regenerate the fixtures in a temporary environment and check for drift.

## Licence

Outcome Labs has yet to select a licence for the Rust SDK. The `MIT OR Apache-2.0` entry in the workspace manifest is a placeholder.
