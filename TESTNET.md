# Live HIP-4 retail checks

Run these opt-in checks from the workspace root. Both target the official Hyperliquid **testnet**. `just ci` exercises fixtures and local mock servers. It never needs a funded account. Historical live coverage is recorded in [PARITY.md](PARITY.md#workflows).

## Before you start

Work from the directory containing `justfile` and `Cargo.toml`. Use Rust and Cargo via rustup (the checkout pins Rust 1.94.1), plus `just` and `zsh` on your `PATH`. Both checks need HTTPS access to `api.hyperliquid-testnet.xyz`; the read check also opens a secure WebSocket to that host.

```sh
cargo --version
zsh --version
just --version
just --show testnet::read
```

If you use Cargo directly, the equivalents are `cargo run --locked -p outcome-hip4 --features ws --example testnet_read` and `cargo run --locked -p outcome-hip4 --features local-signer --example testnet_trade`.

## Public market data

```sh
just testnet::read
```

The runner discovers a live outcome with a quoted side, prints both side mids (an unquoted side is allowed), fetches the selected coin’s HTTP book and waits up to 25 seconds for a WebSocket book for that same coin. A connection acknowledgment alone cannot pass. An unavailable market, request failure or timeout exits nonzero. No account, key file, or environment variables are needed. Success ends with `PASS: received testnet WebSocket book for …`.

## Place, modify and cancel

### One-time account setup

1. Connect the wallet that owns your trading account to the Hyperliquid **testnet** app. It needs enough available quote balance for the chosen buy order. If you need test funds, check the [official faucet eligibility requirements](https://hyperliquid.gitbook.io/hyperliquid-docs/onboarding/testnet-faucet).
2. From that account, approve a dedicated API wallet (agent) on the [testnet API wallet page](https://app.hyperliquid-testnet.xyz/API). `HL_TESTNET_ACCOUNT` is the funded account’s public `0x` address. The runner derives the agent’s address from its key and verifies the account association before signing.
3. Save **the agent’s private key** in a file outside the checkout: one 32-byte hex key, for example `0x` followed by 64 hex digits. A trailing newline is fine. Restrict the file to your user (`chmod 600 /path/to/testnet-agent.key`). Set `HL_TESTNET_AGENT_KEY_FILE` to its path. Keep the master wallet key out of this workflow. Run one lifecycle at a time per agent.

### Per-run inputs

1. Run `cargo run --locked -p outcome-hip4 --example browse -- --testnet` to select a live outcome. Add its numeric ID after `--testnet` to see the book for each side.
2. Set the variables below. Choose two **different** buy limit prices for the same side, below its current ask, and a positive whole-share size that meets the venue minimum. Prices must be strictly between zero and one and representable with five fractional places. Post-only orders can still fill after resting.
3. Set a maximum combined notional in quote units, excluding fees. The runner checks `(original price + replacement price) × shares` against it before signing, so even fills racing with amendment stay within that notional budget.

```sh
export HL_TESTNET_ACCOUNT='YOUR_FUNDED_TESTNET_ACCOUNT_ADDRESS'
export HL_TESTNET_AGENT_KEY_FILE='/absolute/path/to/your/testnet-agent.key'
export HL_TESTNET_OUTCOME='LIVE_OUTCOME_ID'
export HL_TESTNET_SIDE='first'  # or second
# Illustrative terms; choose them from the current book and your own budget.
export HL_TESTNET_PRICE='0.15'
export HL_TESTNET_REPLACEMENT_PRICE='0.14'
export HL_TESTNET_SHARES='10'
export HL_TESTNET_MAX_NOTIONAL='2.90'
```

Once you have replaced the placeholders and reviewed the prices, size and budget, run:

```sh
just testnet::trade
```

This command submits signed testnet orders immediately after preflight. It saves both fresh client order IDs and their terms in `.testnet-runs/` before signing. It verifies the original is open, modifies by its exchange order ID, verifies the replacement is open and the original canceled, then cancels the replacement and verifies its final status. Status reads use the funded account and check the client ID, coin, direction, limit price, original size and remaining size. Success ends with `PASS: placement, replacement and cancellation verified by account status`. A pass requires the entire unfilled lifecycle. The runner never creates another order to compensate for a fill.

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

An unknown ID immediately after an uncertain submission can appear later. Recheck it and the account’s open orders and fills before starting another run. A cancellation removes only the open remainder; any executed shares remain in the account. These two checks cover market data and single-order retail lifecycle. Batch, intentional fills, and deployer operations are outside their scope.
