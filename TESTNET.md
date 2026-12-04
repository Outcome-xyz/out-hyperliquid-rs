# Live HIP-4 retail checks

Run these opt-in checks from the workspace root. They target the official Hyperliquid **testnet**. `just ci` exercises fixtures and local mock servers. It never needs a funded account. Historical live coverage is recorded in [PARITY.md](PARITY.md#workflows).

| Command | Required environment variables |
| --- | --- |
| `just testnet::read` | None |
| `just testnet::account OWNER_ADDRESS` | None. Pass the public owner address as the argument. |
| `just testnet::orders OWNER_ADDRESS` or `just testnet::trade OWNER_ADDRESS` | `HL_TESTNET_AGENT_KEY_FILE` (approved agent key file path) |

## Before you start

Work from the directory containing `justfile` and `Cargo.toml`. Use Rust and Cargo via rustup (the checkout pins Rust 1.94.1), plus `just` and `zsh` on your `PATH`. These commands need HTTPS access to `api.hyperliquid-testnet.xyz`. The read check also opens a secure WebSocket to that host. Fill verification can query `rpc.hyperliquid-testnet.xyz` over HTTPS.

```sh
cargo --version
zsh --version
just --version
just testnet
```

To run the checks directly with Cargo, choose the command for the intended test.

| Recipe | Cargo equivalent |
| --- | --- |
| `testnet::read` | `cargo run --locked -p outcome-hip4 --features ws --example testnet_read` |
| `testnet::account` | `cargo run --locked -p outcome-hip4 --example account -- testnet OWNER_ADDRESS` |
| `testnet::orders` | `cargo run --locked -p outcome-hip4 --features local-signer --example testnet_trade -- OWNER_ADDRESS` |
| `testnet::trade` | `cargo run --locked -p outcome-hip4 --features local-signer --example testnet_trade -- OWNER_ADDRESS fill` |

## Public market data

```sh
just testnet::read
```

Discovery skips quoted sides whose HTTP book is missing or empty. For the selected coin, the runner prints both side mids and waits up to 25 seconds for a WebSocket book. It validates each snapshot independently. A one-sided book is valid. Each level must have a positive size and a price strictly between 0 and 1 with at most five decimal places. When both sides exist, the best bid must be below the best ask. An unavailable market, request failure or timeout exits nonzero. No account, key file, or environment variables are needed. Success ends with `PASS: received testnet WebSocket book for …`.

## Place, modify and cancel

### One-time account setup

Follow the [testnet account setup guide](TESTNET_ACCOUNT.md) to fund the owner and authorize an agent. The guide shows how to save the owner address and export the agent key file path.

### Run with automatic market selection

Pass the funded owner address as the first argument. If you saved it in a shell variable during setup, run:

```sh
just testnet::orders "$owner_address"
```

The runner finds a live outcome side with a quoted ask. It places a post-only buy at half the ask rounded down to five decimals, then replaces it one tick lower. It uses the smallest whole-share size that gives both orders at least 1 quote unit of notional. The default combined cap is 3 quote units before fees. Resting orders can fill.

Each run exercises one post-only buy through placement, a price update and cancellation. The runner submits the order as soon as preflight passes.

1. **Preflight.** Verify the signer is an approved agent of the owner. Check that the owner’s spendable spot balance (`total - hold`) covers the larger buy before fees. Use the market’s quote token, defaulting to USDH for legacy metadata. Check both prices against the current ask and save both client order IDs and their terms in `.testnet-runs/`.
2. **Place and modify.** Verify the original buy is open, then modify its price by exchange order ID. Verify the replacement is open at the new price and the original is canceled. The side and share count stay the same.
3. **Cancel and verify.** Cancel the replacement, verify its canceled status, and confirm neither order appears in the owner’s open orders. Unrelated orders may remain.

The post-only phase ends with `PASS: placement, replacement and cancellation verified by account status`. Any execution during this phase triggers the recovery procedure below.

### Optional overrides

`HL_TESTNET_MAX_NOTIONAL` sets the cap independently in either automatic or manual mode. For the post-only lifecycle, the runner checks `(price + replacement price) × shares` against the cap.

Setting **any one** of the five variables below selects manual mode, even if its value is empty. Manual mode requires values for all five. Use `first` or `second` for the side.

To resume automatic market selection in your current shell, run:

```sh
unset HL_TESTNET_OUTCOME HL_TESTNET_SIDE HL_TESTNET_PRICE \
      HL_TESTNET_REPLACEMENT_PRICE HL_TESTNET_SHARES
```

To also restore the default cap of 3 quote units, run `unset HL_TESTNET_MAX_NOTIONAL`.

### Verify sub-builder attribution on a fill

Run `just testnet::trade OWNER_ADDRESS` with the same account and agent settings. After the unfilled lifecycle passes, it buys the smallest whole-share size worth at least one quote unit at the refreshed best ask, using an immediate-or-cancel limit order. The existing notional cap applies. Partial or complete execution changes your testnet position and may incur fees.

The runner submits once, records the client ID in a separate `.testnet-runs/*-ioc.json` file, and looks up the acknowledged exchange order ID in the owner's unaggregated `userFills`. It prints the matching fill. The runner requests testnet explorer `txDetails` using the fill hash and verifies the owner, client order ID, testnet primary builder, zero builder fee and SDK sub-builder with its configured share on the accepted order action. This confirms a tagged execution. Volume credited to the sub-builder requires separate accounting evidence. If execution is uncertain, use the account and client ID from the IOC record with the status command below before considering another run.

## Recover after a failure or interruption

A fill or partial fill stops the post-only phase. The subsequent IOC check accepts either a partial or a full fill. On an ordinary error the runner looks up each possibly submitted order and tries to cancel a matching open remainder. It reports unresolved IDs if it cannot establish the final state. A process kill can interrupt cleanup. Keep the printed JSON record until you have reconciled **both** IDs.

For a status lookup, pass the journal’s owner address and client order ID directly. In the post-only journal, check each entry in `orders`. In the IOC journal, use the top-level `cloid`. Replace the uppercase arguments below with journal values.

```sh
retail() { cargo run --locked -p outcome-hip4 --features local-signer --example retail -- "$@"; }
retail status OWNER_ADDRESS CLIENT_ORDER_ID
```

For a confirmed open post-only order, use the same journal’s `signer`, `outcome` and `side` to cancel. The local signing path reads `HL_TESTNET_AGENT_KEY_FILE`. Without it, the retail example prompts for an external signature.

```sh
retail cancel OWNER_ADDRESS CLIENT_ORDER_ID SIGNER_ADDRESS OUTCOME_ID SIDE
retail status OWNER_ADDRESS CLIENT_ORDER_ID
```

An unknown ID immediately after an uncertain submission can appear later. Recheck it and the account’s open orders and fills before starting another run. A cancellation removes only the open remainder; any executed shares remain in the account. These two checks cover market data and single-order retail lifecycle. Batch and deployer operations are outside their scope.
