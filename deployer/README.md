# outcome-hip4-deployer

Typed builders for the HIP-4 deployer actions: activating a venue, registering outcomes and questions, settling them, and granting sub-deployer permissions. Each builder returns the exact value that is encoded and signed. Nothing here touches the network or holds a key.

```rust
use outcome_hip4_deployer::{OutcomeDeploy, Venue, fee_scale};
use outcome_hip4_signing::{Chain, Context, l1_action_digest};

let action = OutcomeDeploy::register_standalone_outcome(
    Venue::new("zzz")?,
    "binaryPrice4",
    [("perp".into(), "BTC".into()), ("threshold".into(), "50000".into())],
    fee_scale("0")?,
)?;
let digest = l1_action_digest(&action, Context::new(nonce), Chain::Testnet)?;
```

Submit it with `outcome_hip4_client::ExchangeClient::submit`, or sign and post it yourself.

## Actions

| Builder | Action |
| --- | --- |
| `DeployerActivation` | Claim a venue and stake as an outcome deployer (locked 183 days), or deactivate permanently |
| `OutcomeDeploy::register_standalone_outcome` | Register a single outcome from a template |
| `OutcomeDeploy::register_question` | Register a question that groups named outcomes |
| `OutcomeDeploy::register_and_associate_named_outcome` | Register an outcome and attach it to a question |
| `OutcomeDeploy::settle_outcome` | Settle one outcome with the fraction paid to its first side |
| `settle_question` | Settle every remaining outcome of a question in one batch, given the winner |
| `OutcomeDeploy::set_sub_deployers` | Grant or revoke sub-deployer permissions |

## Design

- **One envelope.** Deploy and settle actions are `{"type":"outcomeDeploy","venue":…,"operation":{…}}`, which matches the published reference. Two older shapes still circulate: `spotDeploy`, and a variant without the venue wrapper. The exchange no longer accepts either.
- **Field order is wire order.** The signature covers the MessagePack encoding, and `rmp_serde` writes fields in declaration order. Reordering a field of any wire type here is a protocol change.
- **Values are valid when built.** `Venue` takes 2–4 lowercase letters and rejects the reserved name `spot`. `Decimal` has no sign, exponent or trailing zeros. Fee scale is 0–10, settlement fraction 0–1, and a question holds at most 100 outcomes. Addresses are `LowerAddress`.
- **Stored actions are re-checked.** Action tags round-trip strictly, so a stored record cannot be relabelled. Call `OutcomeDeploy::revalidate` before signing an action loaded from storage. For a whole-question settlement, also compare the batch with current question metadata.

## Dependencies

`outcome-hip4-signing` (`LowerAddress`, digests), `alloy-primitives`, `serde`, `thiserror`. No optional features.

## Tests

`tests/parity.rs` checks every action against [vectors](tests/parity) from the official Hyperliquid Python SDK. `tests/roundtrip.rs` covers serialisation round trips and validation.
