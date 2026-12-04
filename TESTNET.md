# Live HIP-4 retail checks

Run these opt-in checks from the workspace root. Both target the official Hyperliquid **testnet**. `just ci` exercises fixtures and local mock servers. It never needs a funded account. Historical live coverage is recorded in [PARITY.md](PARITY.md#workflows).

## Before you start

Work from the directory containing `justfile` and `Cargo.toml`. Use Rust and Cargo via rustup (the checkout pins Rust 1.94.1), plus `just` and `zsh` on your `PATH`. Both checks need HTTPS access to `api.hyperliquid-testnet.xyz`; the read check also opens a secure WebSocket to that host.

```sh
cargo --version
zsh --version
just --version
just --list testnet
```

If you use Cargo directly, the equivalents are `cargo run --locked -p outcome-hip4 --features ws --example testnet_read` and `cargo run --locked -p outcome-hip4 --features local-signer --example testnet_trade`.

## Public market data

```sh
just testnet::read
```

Discovery skips quoted sides whose HTTP book is missing or empty. For the selected coin, the runner prints both side mids and waits up to 25 seconds for a WebSocket book. It validates each snapshot independently. A one-sided book is valid. Each level must have a positive size and a price strictly between 0 and 1 with at most five decimal places. When both sides exist, the best bid must be below the best ask. An unavailable market, request failure or timeout exits nonzero. No account, key file, or environment variables are needed. Success ends with `PASS: received testnet WebSocket book for …`.

## Place, modify and cancel

### One-time account setup

Follow the [testnet account setup guide](TESTNET_ACCOUNT.md) to fund the owner and authorize an agent. For each run, set `HL_TESTNET_ACCOUNT` to the owner’s public address and `HL_TESTNET_AGENT_KEY_FILE` to the saved agent key file.

### Per-run inputs

With the funded owner address and approved agent key file exported, run:

```sh
just testnet::trade
```

The runner finds a live outcome side with a quoted ask. It places a post-only buy at half the ask rounded down to five decimals, then replaces it one tick lower. It uses the smallest whole-share size that gives both orders at least 1 quote unit of notional. The default combined cap is 3 quote units before fees. Resting orders can fill.

To change the cap alone, set `HL_TESTNET_MAX_NOTIONAL`. To supply your own market and orders, set all five of `HL_TESTNET_OUTCOME`, `HL_TESTNET_SIDE` (first or second), `HL_TESTNET_PRICE`, `HL_TESTNET_REPLACEMENT_PRICE` and `HL_TESTNET_SHARES`. Unset all five to resume discovery. Both buys must fit within the combined cap: `(price + replacement price) × shares`.

Each run exercises one post-only buy through placement, a price update and cancellation. The runner submits the order as soon as preflight passes.

1. **Preflight.** Verify the signer is an approved agent of the owner. Check that the owner’s spendable spot balance (`total - hold`) covers the larger buy before fees. Use the market’s quote token, defaulting to USDH for legacy metadata. Check both prices against the current ask and save both client order IDs and their terms in `.testnet-runs/`.
2. **Place and modify.** Verify the original buy is open, then modify its price by exchange order ID. Verify the replacement is open at the new price and the original is canceled. The side and share count stay the same.
3. **Cancel and verify.** Cancel the replacement, verify its canceled status, and confirm neither order appears in the owner’s open orders. Unrelated orders may remain.

Success ends with `PASS: placement, replacement and cancellation verified by account status`. A fill or partial fill triggers the recovery procedure below.

### Verify sub-builder attribution on a fill

Run `just testnet::trade fill` with the same account and agent settings. After the unfilled lifecycle passes, it buys the smallest whole-share size worth at least one quote unit at the refreshed best ask, using an immediate-or-cancel limit order. The existing notional cap applies. Partial or complete execution changes your testnet position and may incur fees.

The runner submits once, records the client ID in a separate `.testnet-runs/*-ioc.json` file, and looks up the acknowledged exchange order ID in the owner's unaggregated `userFills`. It prints the matching fill. Success requires the SDK address in sub-builder data. When the fill omits the tag, the runner requests testnet explorer `txDetails` using the fill hash and verifies the owner, client order ID and SDK sub-builder on the accepted order action. This confirms a tagged execution. Volume credited to the sub-builder requires separate accounting evidence. If execution is uncertain, use the account and client ID from the IOC record with the status command below before considering another run.

## Recover after a failure or interruption

A fill or partial fill stops the lifecycle. On an ordinary error the runner looks up each possibly submitted order and tries to cancel a matching open remainder. It reports unresolved IDs if it cannot establish the final state. A process kill can interrupt cleanup. Keep the printed JSON record until you have reconciled **both** IDs.

Open the JSON file whose path the runner printed. Restore `HL_TESTNET_ACCOUNT`, `HL_TESTNET_OUTCOME` and `HL_TESTNET_SIDE` from its `account`, `outcome` and `side` fields. Set `SIGNER` to its `signer` address. Set `CLOID` to `orders[0].cloid` for the first lookup, then repeat for `orders[1].cloid`. A status lookup only needs the public account and order ID. For cancellation, restore `HL_TESTNET_AGENT_KEY_FILE` as well.

```sh
retail() { cargo run --locked -p outcome-hip4 --features local-signer --example retail -- "$@"; }
retail status "$HL_TESTNET_ACCOUNT" "$CLOID"
# Only for a confirmed open order. SIGNER is the agent address in the record.
retail cancel "$HL_TESTNET_ACCOUNT" "$CLOID" "$SIGNER" "$HL_TESTNET_OUTCOME" "$HL_TESTNET_SIDE"
retail status "$HL_TESTNET_ACCOUNT" "$CLOID"
```

An unknown ID immediately after an uncertain submission can appear later. Recheck it and the account’s open orders and fills before starting another run. A cancellation removes only the open remainder; any executed shares remain in the account. These two checks cover market data and single-order retail lifecycle. Batch and deployer operations are outside their scope.
