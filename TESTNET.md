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

The **owner wallet** holds the test funds and approves the **API wallet** (agent). The test runner signs orders with the agent. Only the owner’s public address and the agent’s key file go into the runner.

1. **Create or choose the owner wallet.** In an EVM wallet such as Rabby or MetaMask, create an account, back up its recovery phrase privately, and connect it to the [Hyperliquid testnet app](https://app.hyperliquid-testnet.xyz/). Copy its public address and set it in the shell you’ll use for the test:

   ```sh
   export HL_TESTNET_ACCOUNT='YOUR_OWNER_0x_ADDRESS'
   ```

2. **Fund the owner on testnet.** If the same address has previously deposited on Hyperliquid mainnet, it is eligible to claim mock USDC from the [testnet faucet](https://app.hyperliquid-testnet.xyz/drip). A freshly generated address alone does not qualify. For a fresh owner, arrange a transfer of testnet funds from an already funded Hyperliquid testnet account. Use the owner address as the recipient. [Faucet eligibility](https://hyperliquid.gitbook.io/hyperliquid-docs/onboarding/testnet-faucet)

3. **Check the spendable spot balance.** Look up the quote token for your chosen outcome in the testnet app. If the faucet credited your perps balance, move the required amount to spot in the app. If the market uses a different quote token, such as USDH, exchange enough testnet USDC for that token. Then run:

   ```sh
   just testnet::account "$HL_TESTNET_ACCOUNT"
   ```

   Find the quote token under `Spot balances`. Its `total` minus `hold` should cover your intended buy and any exchange fees. This check uses only the public owner address.

4. **Create and approve the agent.** With the owner connected, open the [testnet API wallet page](https://app.hyperliquid-testnet.xyz/API), generate a dedicated agent, save its private key, and sign the approval with the owner. Keep the owner’s private key in its wallet. Store only the agent key in a private file outside the checkout. The following creates an empty, owner-only file with a unique name. Open it in your editor and paste the agent key as a single line of 64 hex digits, optionally prefixed with `0x`.

   ```sh
   mkdir -p -m 700 "$HOME/.config/outcome-testnet"
   export HL_TESTNET_AGENT_KEY_FILE="$(mktemp "$HOME/.config/outcome-testnet/agent.XXXXXXXX")"
   vi "$HL_TESTNET_AGENT_KEY_FILE"
   ```

   Keep this file path for subsequent runs. The runner derives the signer address from the key and checks that Hyperliquid lists it as an agent of `HL_TESTNET_ACCOUNT` before signing. Run one lifecycle at a time per agent.

### Per-run inputs

1. Run `cargo run --locked -p outcome-hip4 --example browse -- --testnet` to select a live outcome. Add its numeric ID after `--testnet` to see the book for each side.
2. Set the variables below. Choose two **different** buy limit prices for the same side, below its current ask, and a positive whole-share size that meets the venue minimum. Prices must be strictly between zero and one and representable with five fractional places. Post-only orders can still fill after resting.
3. Set a maximum combined notional in quote units, excluding fees. The runner checks `(original price + replacement price) × shares` against it before signing, so even fills racing with amendment stay within that notional budget.

```sh
# Use the owner address and agent key file from the one-time setup.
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
