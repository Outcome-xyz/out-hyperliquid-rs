# outcome-hip

Shared Hyperliquid protocol types, signing digests and transports for `outcome-hip3` and `outcome-hip4`. The default build computes digests offline. HTTP, WebSockets and key handling are opt-in.

## Compute a digest offline

This prints the EIP-712 digest the account owner would sign for a testnet builder-fee approval. The percentage string and nonce must match the eventual submission exactly.

```rust
use outcome_hip::signing::{Chain, builder_fee_digest};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let builder = "0x0000000000000000000000000000000000000001".parse()?;
    let digest = builder_fee_digest(Chain::Testnet, builder, "0.01%", 1_700_000_000_000);
    println!("{digest:#x}");
    Ok(())
}
```

## Features

| Task | Enable | Entry point |
| --- | --- | --- |
| Compute signing digests and allocate nonces | Default | `signing` |
| Read public market data over HTTP | `http` | `info::InfoClient` |
| Use async HTTP | `async` | `info::AsyncInfoClient` |
| Stream market data | `ws` | `ws::Session` |
| Recover and check a signer | `verification` | `Signature::recover`, `Signature::verify` |
| Post a verified signed request | `http` + `verification` | `exchange::Transport` |
| Sign with an in-process key | `local-signer` | `signing::LocalSigner` |

## Signing L1 actions

`l1_action_digest` hashes the MessagePack action and its `Context` (nonce, optional vault and expiry), then binds that hash to the network through an EIP-712 agent digest. Declare action fields in wire order and use `LowerAddress` for address strings. Changing either encoding changes the digest.

Share one `NonceCounter` per signer. To resume after a restart, persist its last value and use `NonceCounter::after(last)`. For multisig, all participants must use the same context. The [signing module](src/signing/mod.rs) documents the inner and leader digests. The [parity guide](../../PARITY.md#run-the-checks) explains how to verify the committed encodings and digests against the official Hyperliquid Python SDK.
