# TypeScript SDK parity

Baseline: [TypeScript 1.4.0 at 2b08a86](https://github.com/Outcome-xyz/hip4/tree/2b08a86c1c84cedb609056e0a38925f46b2be0f5) and [Rust at 276153d](https://github.com/Outcome-xyz/out-hyperliquid-rs/tree/276153d97e83bc9fcda3c3fd138a1c9fdd8ba995). Compare observable behavior, including errors, signing inputs, defaults, and recovery. Update this document and the relevant fixtures when a gap closes.

## Workflows

| Surface | Rust implementation and limits | Verification |
| --- | --- | --- |
| Single limit orders | Whole shares, GTC (default), IOC, post-only, client order ID, place, status and cancel by client ID. Protected buy/sell helpers use an explicit worst price and IOC. Exact TS market-order parity (`FrontendMarket`), configurable notional checks and builder fees remain open. Its high-level order omits the client ID. | GTC placement, open status, partial fill, cancellation, fees and balances verified on testnet. GTC partial fill, uncertain writes, IOC partial fill and post-only acceptance/rejection replayed offline. Testnet IOC executed 14 of 20 at 0.51 with zero open remainder. Crossing post-only was rejected, and resting post-only was observed open and canceled without fills. |
| Batch and order management | Single-order modification by exchange ID with fresh replacement client ID. Batch placement and cancellation by exchange ID return an outcome per input. Scheduled cancellation supports setting, refreshing and clearing the account deadline. Batch modification remains missing. | Testnet amendment changed a 21-share order at 0.49 to 22 shares at 0.47. Verified a new exchange ID, exactly one resting remainder, and cancellation with zero fills. Testnet placement returned resting and rejected entries in input order. Testnet cancellation returned success, rejection, success. Scheduled cancellation covered offline. Testnet rejected arming on an account below its volume threshold; live refresh, clear and expiry are outstanding. |
| Outcome share conversions | Split, merge, merge question, and negate missing. | Pending |
| Discovery and market data | Metadata, templates, settlement, books and trades in InfoClient. MarketStream reconnects and restores book/trade subscriptions. Category/search APIs, candle histories, midprice and context subscriptions missing. | Read and stream fixtures; read-only testnet discovery |
| Accounts | Outcome balances, open orders, recent fills and status lookup by client ID. Missing all-asset balances, time-range activity and named position polling. | Fixtures and testnet |
| Authentication and funding | Rust accepts a signer callback per write; the example can use an already approved agent key. Approval, transfers, withdrawals and bridge helpers missing. | Agent-signed retail writes on testnet |
| Venue operators | Typed builders for activation, registration, settlement and sub-deployers; offline multisig hashes. Missing the end-to-end account setup, staking, multisig submission and operator dashboards. | Deployer loopback tests and Python signing vectors; live deployment and settlement outstanding |
| Rewards | Programme totals and periods; wallet summaries and leaderboard missing. | Read fixtures |
| Configuration and examples | TS adapter defaults to testnet and exposes builder/sub-builder, notional, log and connection options. Rust clients select network/URL explicitly; browse defaults to mainnet and retail trades to testnet. Rust HTTP is blocking, WS async. Browser wallet prompts and DOM examples need host-specific equivalents. | Rust CLI browse, account, retail, stream and deployer examples; browser/provider integration outstanding |

[Export and method inventory](inventory.md) covers both package entry points. Treat implementation, fixture verification and live verification as separate milestones. A typed equivalent alone establishes no wire or signing parity. The ramp source exists in this revision but is absent from both entry points and the composed adapter; track it as a provider integration if exposed upstream.

## Remaining retail order-management gaps

| Work | Acceptance against the pinned SDK |
| --- | --- |
| Batch amendment | Support `batchModify` by exchange ID, preserve input order, distinguish per-entry rejections from uncertain writes, and reconcile replacement IDs. |
| Native market orders | Match the TS `FrontendMarket` action, side-specific wire price and signed bytes; exercise full, partial and unmatched outcomes. Keep the explicit-price IOC helpers available. |
| Sizing and price validation | Compare amount precision and outcome-price formatting, configurable minimum notional, mark-price-based minimum shares, and the per-order precheck bypass. Rust currently accepts whole shares and exact price bounds. Align batch handling for inputs that fail local checks. |
| Builder fees | Add fee approval/readback, adapter defaults, per-order overrides, sub-builder splits and validation of a shared builder across the batch. Compare full signed actions. |

Successful live schedule set/refresh/clear/expiry on an eligible dedicated account is a verification gap. Share conversions and account streams are tracked separately in the workflow table.

## Reference fixtures

[orders.json](orders.json) runs the pinned TS trading adapter against an in-memory exchange. The GTC reply reproduces the observed 13-of-20 execution at 0.51. IOC and post-only replies are simulated. The generator captures the action, TS result and connection ID with a fixed nonce. It adds Rust's required client ID before computing the hash. TS labels the partial execution `filled`; Rust classifies it against the requested size. The Rust exchange test also follows the GTC order through status, cancellation, fills and balance.

To regenerate, point `TS_SDK` to a checkout of the pinned commit with TypeScript installed. Run from the Rust checkout:

```sh
out=$(mktemp -d)
"$TS_SDK/node_modules/.bin/tsc" "$TS_SDK/src/index.ts" --target ES2022 --module commonjs --moduleResolution node --outDir "$out" --skipLibCheck --esModuleInterop --strict
node docs/parity/generate-orders.cjs "$out/index.js" > "$out/orders.json"
diff -u docs/parity/orders.json "$out/orders.json"
cargo test -p outcome-hip4-client --test exchange
```

[Signing vectors](../../signing/tests/parity) separately verify the connection-ID-to-EIP-712-digest step against the Python SDK.

For `scheduleCancel`, the pinned TS adapter sends `time: null` when clearing a deadline. Rust omits the field before signing, as specified by the [exchange API](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/exchange-endpoint#schedule-cancel-dead-mans-switch) and implemented by the [official Python SDK](https://github.com/hyperliquid-dex/hyperliquid-python-sdk/blob/master/hyperliquid/exchange.py).
