# HIP-4 deployment

Typed builders for the HIP-4 deployer actions: activating a venue, registering outcomes and questions, settling them, and granting sub-deployer permissions. Enable `deployer` to build actions. For an offline-only build, set `default-features = false`. With the default `http` feature, submit through `ExchangeClient`.

```rust
use outcome_hip4::deployer::{OutcomeDeploy, Venue, fee_scale};
use outcome_hip4::signing::{Chain, Context, l1_action_digest};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let action = OutcomeDeploy::register_standalone_outcome(
        Venue::new("zzz")?,
        "binaryPrice4",
        [("perp".into(), "BTC".into()), ("threshold".into(), "50000".into())],
        fee_scale("0")?,
    )?;
    let digest = l1_action_digest(&action, Context::new(1_700_000_000_000), Chain::Testnet)?;
    println!("{digest:#x}");
    Ok(())
}
```

The example uses a fixed nonce for an offline digest. For a live submission allocate a fresh nonce and pass a signer callback to `ExchangeClient::submit`. For an externally obtained signature, pass the original action, context, expected signer and signature to `submit_signed`.

## Before you deploy

- **Activate the account as a deployer.** `DeployerActivation::Activate(venue)` claims a venue name and locks the deployer's stake for at least 183 days. The account must use Standard account abstraction; check the account mode before activation. Deactivation is permanent, and the venue name stays reserved either way.
- **Choose who signs.** Actions can be signed by the deployer account, its approved agent, or a sub-deployer granted that specific operation with `set_sub_deployers`. Signer setup, the `Context` and nonce rules are the same as for trading: see [Before you trade](README.md#before-you-trade).
- **Expect irreversible effects.** Registration uses up venue capacity, so check the new outcome ID and its text before settling. Settlement pays out immediately. Never resend an `Unconfirmed` submission until you have checked the live and settled outcomes.

## Actions

| Builder | Action |
| --- | --- |
| `DeployerActivation` | Claim a venue and stake as an outcome deployer (locked 183 days), or deactivate permanently |
| `OutcomeDeploy::register_standalone_outcome` | Register a single outcome from a template |
| `OutcomeDeploy::register_question` | Register a question that groups named outcomes |
| `OutcomeDeploy::register_and_associate_named_outcome` | Register an outcome and attach it to a question |
| `OutcomeDeploy::settle_outcome` | Settle one outcome with the fraction paid to its first side |
| `settle_question` | Settle the remaining named outcomes in one action, given an unsettled winner |
| `OutcomeDeploy::set_sub_deployers` | Grant or revoke sub-deployer permissions |

## Design

- **One envelope.** Deploy and settle actions are `{"type":"outcomeDeploy","venue":…,"operation":{…}}`, which matches the published reference. Two older shapes still circulate: `spotDeploy`, and a variant without the venue wrapper. The exchange no longer accepts either.
- **Field order is wire order.** The signature covers the MessagePack encoding, and `rmp_serde` writes fields in declaration order. Reordering a field of any wire type here is a protocol change.
- **Values are valid when built.** `Venue` takes 2–4 lowercase letters and rejects the reserved name `spot`. `Decimal` has no sign, exponent or trailing zeros. Fee scale is 0–10, settlement fraction 0–1, and a question holds at most 100 outcomes. Addresses are `LowerAddress`.
- **Stored actions are re-checked.** Action tags round-trip strictly, so a stored record cannot be relabelled. Call `OutcomeDeploy::revalidate` before signing an action loaded from storage. For a whole-question settlement, also compare the batch with current question metadata.

## Tests

The [deployer tests](tests/deployer_parity.rs) compare Rust outputs with fixtures built from locally assembled actions and the official Hyperliquid Python SDK’s signing functions. The [round-trip tests](tests/roundtrip.rs) cover serialization and validation. Live deployment and settlement remain unverified. See the [protocol testing guide](../../PARITY.md#workflows).
