# hip4-rs

**Rust SDK for Hyperliquid HIP-4 outcome markets.** Read market templates and outcomes,
build deployer actions, and compute the digests a wallet signs. This is a Rust port of
the [Outcome TypeScript SDK](https://github.com/Outcome-xyz/hip4).

## Crates

| Crate | Use it to |
| --- | --- |
| [`outcome-hip4-core`](core/) | Validate and render templates, decode deployed markets, and inspect venue permissions in `outcomeMeta`. |
| [`outcome-hip4-deployer`](deployer/) | Build venue activation, registration, settlement, and sub-deployer permission actions. |
| [`outcome-hip4-signing`](signing/) | Compute L1 and multisig signing digests and recover signer addresses. The `recovery` feature is enabled by default. |

All three crates work offline by default. Key custody and transaction submission belong
to the caller. An optional `http` feature for core is in development. It adds synchronous,
size-limited reads of public market and token metadata, templates, settlements, order books,
recent trades, and finalized liquidity rewards.

## Quick start

Use Rust 1.94.1 or later. To try the unpublished crates from a sibling checkout named
`hip4-rs`, add these dependencies to your application's `Cargo.toml`:

```toml
[dependencies]
outcome-hip4-deployer = { path = "../hip4-rs/deployer" }
outcome-hip4-signing = { path = "../hip4-rs/signing" }
```

This example computes a testnet digest locally using a fixed example nonce.

```rust
use outcome_hip4_deployer::{DeployerActivation, Venue};
use outcome_hip4_signing::{Chain, Context, l1_action_digest};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let action = DeployerActivation::Activate(Venue::new("zzz")?);
    let nonce = 1_755_530_000_000;
    let digest = l1_action_digest(&action, Context::new(nonce), Chain::Testnet)?;
    println!("{digest}");
    Ok(())
}
```

## Signing and settlement

- **Stored actions.** After loading an `OutcomeDeploy`, call `revalidate()` before
  signing. It checks decimal ranges, keyword order, question sizes, and settlement batches.
  A whole-question settlement requires distinct outcome IDs, binary payouts, and exactly
  one winner. Compare the IDs with current question metadata to verify that the batch
  covers every remaining outcome.
- **Multisig.** For an inner L1 signature, pass `multisig_inner_connection_id()` to
  `agent_digest()`. For the leader, call `MultiSigAction::leader_digest()` on the
  assembled envelope. Use the same nonce, vault, and expiry throughout.
- **Wire compatibility.** MessagePack field order affects every signature. Keep action
  fields in wire order, use `LowerAddress` for hashed addresses, and construct envelopes
  with `MultiSigAction::new()` to normalize signature hex.

## Development

| Command | What it checks |
| --- | --- |
| `just test` | Workspace tests and doctests using committed fixtures. |
| `just ci` | Formatting, Clippy, builds, API docs, tests, feature combinations, and the minimum Rust version. Install the `1.94.1` toolchain for this check. |
| `just vectors` | Regenerates fixtures with the Hyperliquid Python SDK in a temporary environment and checks for drift. Requires Python and network access. |

The signing tests compare encoded actions and digests against the Python reference,
including the final multisig leader digest on both networks. The deployer tests build
actions through the public Rust API and compare their hashes against the same fixtures.
[Signing parity tests](signing/tests/parity.rs) · [Deployer parity tests](deployer/tests/parity.rs)

## Release status

Market classification and pricing, the settlement resolver, and a facade crate are planned.
Outcome Labs has yet to select a Rust licence. The workspace manifest lists
`MIT OR Apache-2.0` as a placeholder pending that decision. The TypeScript SDK uses BUSL-1.1.
