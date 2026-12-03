# TypeScript SDK parity

Baseline: [TypeScript 1.4.0 at 2b08a86](https://github.com/Outcome-xyz/hip4/tree/2b08a86c1c84cedb609056e0a38925f46b2be0f5) and [Rust at 276153d](https://github.com/Outcome-xyz/out-hyperliquid-rs/tree/276153d97e83bc9fcda3c3fd138a1c9fdd8ba995). Compare observable behavior, including errors, signing inputs, defaults, and recovery. Update this document and the relevant fixtures when a gap closes.

## Workflows

| Surface | Rust implementation and limits | Verification |
| --- | --- | --- |
| Single limit orders | Whole or decimal shares, GTC (default), IOC, post-only, client order ID, place, status and cancel by client ID. Protected buy/sell helpers use an explicit worst price and IOC. Native market orders use the TS `FrontendMarket` action. Decimal limit sizing includes configurable and mark-based notional checks. Placements support optional builder fees and splits. Its high-level order omits the client ID. | GTC placement, open status, partial fill, cancellation, fees and balances verified on testnet. Native market buy and sell wire actions, signing digests, full and partial fills, and an unmatched rejection verified offline. GTC partial fill, uncertain writes, IOC partial fill and post-only acceptance/rejection replayed offline. Testnet IOC executed 14 of 20 at 0.51 with zero open remainder. Crossing post-only was rejected, and resting post-only was observed open and canceled without fills. |
| Batch and order management | Single-order modification by exchange ID with fresh replacement client ID. Mixed native market and limit batch placement and cancellation by exchange ID return an outcome per input. The limit sizing floor is readable. Scheduled cancellation supports setting, refreshing and clearing the account deadline. Batch modification accepts original exchange IDs and distinct replacement client IDs. Mixed per-entry statuses, bare acknowledgements and uncertain submissions are tested offline; live batch amendment is pending. | Testnet amendment changed a 21-share order at 0.49 to 22 shares at 0.47. Verified a new exchange ID, exactly one resting remainder, and cancellation with zero fills. Testnet placement returned resting and rejected entries in input order. Testnet cancellation returned success, rejection, success. Scheduled cancellation verified offline only. |
| Outcome share conversions | Split and merge outcome shares, merge question shares, and negate an outcome. Both merges support exact and maximum quantities. | Six offline TS action and signing vectors; live conversion and balance reconciliation pending. |
| Discovery and market data | Metadata, templates, settlement, books and trades in InfoClient. MarketStream reconnects and restores book/trade subscriptions. Event listing, lookup, category filtering, title/description search and pagination share a reusable snapshot. Two-sided prices, priced event catalogs, historical candles, live outcome and perpetual charts, asset contexts and catalog updates are available. | Pinned SDK discovery and market-data fixtures, reconnect replay and public testnet reads. Catalog mutation payloads replayed offline. |
| Accounts | All spot balances, cross-venue open orders, recent and time-range fills, 30-day outcome activity, non-funding ledger updates, marked named positions and ten-second polling. A missing mid is zero. The blocking iterator reports each polling error to its caller. | TS replay on fixed and testnet account snapshots; read-only testnet account example |
| Authentication and funding | Rust accepts a signer callback per write; the example can use an already approved agent key. Approval, transfers, withdrawals and bridge helpers missing. | Agent-signed retail writes on testnet |
| Venue operators | Typed builders for activation, registration, settlement and sub-deployers; offline multisig hashes. Missing the end-to-end account setup, staking, multisig submission and operator dashboards. | Deployer loopback tests and Python signing vectors; live deployment and settlement outstanding |
| Rewards | Programme totals and periods; wallet summaries and leaderboard missing. | Read fixtures |
| Configuration and examples | TS adapter defaults to testnet and exposes builder/sub-builder, notional, log and connection options. Rust clients select network/URL explicitly; browse defaults to mainnet and retail trades to testnet. Rust HTTP is blocking, WS async. Browser wallet prompts and DOM examples need host-specific equivalents. | Rust CLI browse, account, retail, stream and deployer examples; browser/provider integration outstanding |

[Export and method inventory](inventory.md) covers both package entry points. Treat implementation, fixture verification and live verification as separate milestones. A typed equivalent alone establishes no wire or signing parity. The ramp source exists in this revision but is absent from both entry points and the composed adapter; track it as a provider integration if exposed upstream.

Decimal sizes are supported for limit and native market orders. Rust uses exact decimal marks, including at boundaries where TypeScript floating-point subtraction can raise the minimum by a share. A mixed-validity limit batch is verified against the pinned adapter.

## Retail verification gaps

Builder-fee wallet approval and revocation, approved-builder reads, order defaults, overrides, and split-batch signing are covered offline. Live fee approval, charging and split attribution on a fill remain unverified.

Successful live schedule set/refresh/clear/expiry on an eligible dedicated account is a verification gap. Share conversions and position polling are tracked in the workflow table. Mixed market/limit batches have offline signing and receipt coverage; live mixed placement is pending.

## Reference fixtures

[orders.json](orders.json) runs the pinned TS trading adapter against an in-memory exchange. The GTC reply reproduces the observed 13-of-20 execution at 0.51. IOC, post-only and native market replies are simulated. The generator captures the action, TS result and connection ID with a fixed nonce. It adds Rust's required client ID before computing the hash. TS labels the partial execution `filled`; Rust classifies it against the requested size. The Rust exchange test also follows the GTC order through status, cancellation, fills and balance.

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


[Event fixtures](events.json) cover discovery fields, category IDs, lookup, filtering, and pagination.
Use the metadata-only catalog or request midpoint enrichment with `priced_event_catalog()`. Both refresh explicitly.
A template request failure is returned to the caller. To replay a captured snapshot of the
two public info responses against the pinned SDK:

```sh
node docs/parity/generate-events.cjs "$out/index.js" meta.json templates.json > /tmp/hip4-events.json
HIP4_EVENT_FIXTURE=/tmp/hip4-events.json cargo test -p outcome-hip4-core --test events
```


[Portfolio fixtures](portfolio.json) compare positions and activity to the pinned adapter.
The Rust position resolver uses the full event catalog and reports transport errors.
To regenerate, run `node docs/parity/generate-portfolio.cjs "$out/index.js"`.
An optional JSON snapshot with `meta`, `templates`, `mids`, `balances`, and `fills` can
be passed as the last argument. Replay the generated output by setting
`HIP4_PORTFOLIO_FIXTURE` to its path when running the client exchange tests.

[Market data fixtures](market-data.json) compare two-sided prices, historical candle requests
and subscription channels with the pinned adapter. Regenerate with
`node docs/parity/generate-market-data.cjs "$out/index.js"`. Rust preserves exact decimal
strings and millisecond timestamps. A missing midpoint stays optional, with a zero display
fallback available. Live charts use fixed minute, hour and day intervals, keep one bar
before the window, and reload exchange history after reconnect. History failures surface
to the caller and can be retried. Perpetual chart gaps remain visible.
