# out-hyperliquid-rs

A Rust SDK for [Hyperliquid HIP-4 outcome markets](https://hyperliquid.gitbook.io/hyperliquid-docs/hyperliquid-improvement-proposals-hips/hip-4-outcome-markets). Use it to decode market data, build deployer actions, or prepare a transaction for your wallet to sign.

Support for [HIP-3 builder-deployed perpetuals](https://hyperliquid.gitbook.io/hyperliquid-docs/hyperliquid-improvement-proposals-hips/hip-3-builder-deployed-perpetuals) is planned.

[TypeScript feature parity and verification](docs/parity/README.md)

## Quick start: follow an outcome market

Browse ten live markets on mainnet with Rust 1.94.1 or later. These public data examples work without a wallet or API key.

```sh
git clone https://github.com/Outcome-xyz/out-hyperliquid-rs.git
cd out-hyperliquid-rs
cargo run -p outcome-hip4-client --example browse
```

Each listing shows the outcome ID and the coin for each side. Enter an ID from the listing to see the best bid and ask on both sides. Then enter one of its side coins (including the leading `#`) to stream that side's books and trades. Press Ctrl-C to stop.

```sh
read -r outcome_id
cargo run -p outcome-hip4-client --example browse -- "$outcome_id"
read -r side_coin
cargo run -p outcome-hip4-client --features ws --example stream -- "$side_coin"
```

### Find a market by event

List event categories, search titles and descriptions, or look up a listed event ID:

```sh
cargo run --example events -- categories
cargo run --example events -- --testnet list recurring BTC
cargo run --example events -- --testnet get "$event_id"
```

Set `event_id` to an ID from the listing. Question IDs start with `q` and standalone
outcome IDs start with `o`. Each result includes numeric outcome IDs for trading and
side coins for book and trade queries. In an app, call `InfoClient::event_catalog()`
once and reuse the snapshot with `list(EventQuery)` and `get(id)`. Call it again to refresh.

### Prices and charts

Read both side midpoints and two weeks of hourly OHLCV for the first matching testnet market.
Use its printed numeric outcome ID for a live chart or market updates.

```sh
cargo run --example chart -- testnet BTC first
cargo run --features ws --example live_chart -- "$outcome_id" first
cargo run --features ws --example live_chart -- perp BTC
cargo run --features ws --example stream -- --testnet market "$outcome_id"
```

`InfoClient::market_price` returns both sides from one snapshot. An unquoted side is
`None`. Use `priced_event_catalog()` for a listing with midpoints. `candles()` accepts
either side, an interval, and Unix millisecond bounds. Prices and volumes are decimal strings.

With the `ws` feature, `chart::PriceFeed` loads history on connection and reconnect.
Outcome chart bars update on midpoints, which carry no traded volume. Perpetual charts
consume exchange candle updates and expose the current midpoint separately.
`ws::MarketStream` also provides all mids, per-asset or bulk spot contexts, and catalog
changes. Refresh the event catalog after a catalog change or reconnect.

## Use it in your app

```sh
cargo add outcome-hip4-client --git https://github.com/Outcome-xyz/out-hyperliquid-rs --features ws
```

`read::InfoClient` fetches templates, live outcomes, settlements, books, and recent trades.
HTTP calls are blocking. In a Tokio application, run them on a blocking thread. The optional
`ws::MarketStream` is async. After a disconnect, continue polling to restore subscriptions.
Each `Connected` event starts a new session. Refresh the book and account for possible gaps in trades.

Run `cargo run --example account -- testnet "$ACCOUNT"` to read all spot balances,
open orders across venues, named outcome positions, 30-day outcome trade activity,
and non-funding ledger updates. Use the address that owns the account. For a
specific Unix millisecond interval, use `activity_by_time` (outcome trades) or
`fills_by_time` (all fills). Both return the exchange's available response window.
`position_updates(account)` is a blocking iterator that fetches immediately and polls
at ten-second intervals while consumed. Drop it to stop. A missing midprice is valued
at zero, following the TypeScript account adapter.

[Market browsing example](client/examples/browse.rs) · [Streaming example](client/examples/stream.rs) · [HIP-4 read API](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/hip-4-deployer-actions#read-api)

## Trade an outcome on testnet

Use a funded testnet trading account and its own signer or an approved API wallet.
List markets with `cargo run --example browse -- --testnet`. Add an outcome ID to see
both sides and their best prices. Choose a side, a limit price strictly
between 0 and 1, and a positive whole number of shares. Orders default to good until canceled.
Generate a fresh 16-byte client order ID for each new order and save it.

```sh
CLOID="0x$(openssl rand -hex 16)"
cargo run --example retail -- place "$ACCOUNT" "$CLOID" "$SIGNER" "$OUTCOME" first buy "$PRICE" "$SHARES"
cargo run --example retail -- status "$ACCOUNT" "$CLOID"
# To cancel an open remainder:
cargo run --example retail -- cancel "$ACCOUNT" "$CLOID" "$SIGNER" "$OUTCOME" first
cargo run --example retail -- status "$ACCOUNT" "$CLOID"
cargo run --example account -- testnet "$ACCOUNT"
```

Append `ioc` to the placement command to execute available shares at the limit or better
and cancel any remainder automatically. Append `post-only` to rest on the book; an
order that would immediately match is rejected. Both use the same client-ID status lookup.

To amend a resting order, keep its original client ID and generate a new ID for the
replacement. Supply the complete new price and share quantity. The example verifies
the original account order, sends one modify request by exchange order ID, and
records the new ID for status checks and cancellation.

```sh
NEW_CLOID="0x$(openssl rand -hex 16)"
cargo run --example retail -- modify "$ACCOUNT" "$NEW_CLOID" "$SIGNER" "$OUTCOME" first "$CLOID" buy "$NEW_PRICE" "$NEW_SHARES" post-only
cargo run --example retail -- status "$ACCOUNT" "$NEW_CLOID"
```

If the exchange only acknowledges the amendment, or the request times out, inspect
both client IDs and open orders before deciding whether another action is needed.

A default GTC placement can execute immediately and leave shares open. For example, buying 20
shares and executing 13 at 0.51 costs 6.63 before fees. The receipt reports a
partial fill. Check `status` for the remaining 7. After cancellation those shares
are unexecuted and the 13 executed shares remain in the account. Match the receipt’s
exchange order ID to recent fills to check the execution price and fee.

For unattended signing, set `SIGNER` to the approved testnet agent’s public address and
`HL_TESTNET_AGENT_KEY_FILE` to the path of a local file containing its hex private key.
Keep the file outside the checkout and readable only by its owner. Use the funded
account address for `ACCOUNT`. With the key file unset, the example prompts for an
external signature. Status queries require only the account address and client order ID.

The example displays the request before signing.
It records each placement attempt in the current directory before signing. Keep that
file and reuse the same directory. If submission times out, run `status` with the
original account and ID. An unknown ID can mean the order has yet to appear.
[Retail example](client/examples/retail.rs) · [Exchange API](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/exchange-endpoint)

For an immediate buy with a maximum price per share, use the protected buy helper:

```rust
let order = LimitOrder::protected_buy(id, "0.51", shares)?;
let receipt = client.place_limit(&order, context, signer, sign)?;
```

`LimitOrder::protected_sell(id, "0.49", shares)` sets a minimum sale price.
Both bounds apply before fees. These helpers use IOC: available shares can fill
at the bound or better, and unfilled shares expire. If the exchange rejects an
unmatched order, the client returns that rejection. After an uncertain response,
use the original client ID to check status before taking further action.

For a native market order, call `client.place_market(id, direction, shares, context, signer, sign)`.
This uses `FrontendMarket` with a wire price of 0.99999 for buys or 0.00001 for sells.
Use `place_market_decimal` for a decimal share amount. Use the protected helpers when you need a tighter price bound.

For decimal limit sizes and a local minimum-notional check, use
`OrderSizing::default().limit(id, direction, price, shares, NotionalCheck::LimitPrice)`.
Pass price and shares as decimal strings. The builder rounds the price half-up to
five places and defaults to a $1 minimum. For example, `0.999995` rounds to
`1`. Show `order.price()` before requesting a signature. Use `OrderSizing::new("2.50")` for a
higher floor, `MarkPrice(mark)` to check against an outcome mark, or `Skip` to
bypass the local notional check. The exchange determines allowed size precision.
Pass the builder results to `place_checked_limits` to submit valid entries and
receive each local error or exchange receipt in input order.

Builder fees are opt-in. The account owner's master wallet signs
`approve_builder_fee(builder, max_fee, nonce, owner, sign)`; a zero ceiling revokes
approval. Read the ceiling with `InfoClient::max_builder_fee(owner, builder)`.
Both the ceiling and the order fee use tenths of a basis point (25 = 0.025%).

```rust
let fee = BuilderFee::new(builder, 25).with_splits(&[(partner, 50_000)])?;
let trading = client.clone().with_builder_fee(Some(fee));
```

This directs half the builder fee to the partner. Each limit order can override
the client default with `LimitOrder::with_builder_fee`. Market orders use the
selected client's default. All submitted orders in a batch must resolve to the
same builder, rate, and splits. [Hyperliquid builder codes](https://hyperliquid.gitbook.io/hyperliquid-docs/trading/builder-codes)

Use `ExchangeClient::convert_shares` to split quote tokens into paired Yes and No
shares, or redeem pairs for quote tokens. Pass the outcome ID from metadata.
Both outcome and question merges accept `MergeAmount::Exact("12.5")` or
`MergeAmount::All` for the maximum available. `NegateOutcome` converts No shares
of one outcome to Yes shares of every other outcome in its question.

```rust
use outcome_hip4_client::trading::ShareConversion;

let split = ShareConversion::SplitOutcome { outcome: 5, amount: "12.5" };
client.convert_shares(split, context, signer, sign)?;
```

To mix limits and native market orders in one signed batch:

```rust
let entries = [
    Ok(BatchOrder::from(&limit)),
    BatchOrder::market(market_order_id, Direction::Sell, "2.5"),
];
let results = client.place_orders(entries, context, signer, sign)?;
```

Here `market_order_id` is an `OrderId` with its own client order ID. Results retain
input order, including local validation errors. Read the configured limit-order
floor with `sizing.min_order_notional()`.

For batches, use `ExchangeClient::place_limits` with distinct client IDs or
`cancel_orders` with exchange order IDs and their outcome sides. Each call signs
one request. Inspect every result in input order: some entries can succeed while
others are rejected. Reconcile uncertain entries before retrying.

To amend several resting orders in one request, pass `modify_orders` a slice of
`(original_exchange_order_id, replacement_limit_order)` pairs. Save a fresh client ID
for each replacement before signing. Inspect each returned result in input order.
If the exchange only acknowledges the batch (`Ok(None)`) or the submission is
unconfirmed, check the original orders and replacement client IDs before retrying.

Use `ExchangeClient::schedule_cancel(Some(deadline_ms), context, signer, sign)` to
cancel all open orders on the trading account at a Unix timestamp in milliseconds.
Refresh the deadline with a fresh nonce while the bot is healthy, or pass `None`
to disarm it. The exchange requires at least five seconds of lead time. An
unconfirmed refresh can leave the prior deadline active.
[Scheduled cancellation](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/exchange-endpoint#schedule-cancel-dead-mans-switch)

## Choose a crate

| If you want to… | Use |
| --- | --- |
| Read accounts and markets, place or cancel orders, submit deployer actions, or stream market data | [`outcome-hip4-client`](client/src/lib.rs) |
| Decode outcomes and their parent questions, inspect venue permissions, or validate and render market templates | [`outcome-hip4-core`](core/src/lib.rs) |
| Build actions to activate a venue, register or settle markets, or grant sub-deployer permissions | [`outcome-hip4-deployer`](deployer/src/lib.rs) |
| Compute signing digests for a single signer or multisig, or recover the address that signed a digest | [`outcome-hip4-signing`](signing/src/lib.rs) |

Core, deployer, and signing work offline by default. Applications supply their own signer. TypeScript users can use the [companion SDK](https://github.com/Outcome-xyz/hip4).

## Signing deployer actions

For wire formats and worked examples, see Hyperliquid’s [deployer action reference](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/hip-4-deployer-actions) and [signing guide](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/signing).

Build the action with `outcome-hip4-deployer`, then pass it to `l1_action_digest` with the network and nonce. The result is the digest your wallet signs. For multisig, each inner signer signs an `agent_digest` derived from `multisig_inner_connection_id`. Once their signatures are assembled, the leader signs `MultiSigAction::leader_digest`. Use the same nonce, vault, and expiry throughout. [Deployer example](deployer/src/lib.rs) · [Signing examples](signing/tests/parity.rs)

If you load an action from storage, call `OutcomeDeploy::revalidate()` before signing. For whole-question settlement, also compare the batch with current question metadata to confirm it covers every remaining outcome. [Settlement builder](deployer/src/settlement.rs)

### Register and settle on testnet

Signed submission has been exercised against a local test exchange.

The [testnet example](client/examples/deployer.rs) uses an authorized deployer or agent
address and a caller-controlled raw-digest signer. It fetches the registry, validates a
standalone template, prints the action for review, and asks for a signature as JSON
(`r`, `s`, `v`). Choose a current template and supply its keyword values as a JSON object.

```sh
cargo run -p outcome-hip4-client --example deployer -- register "$SIGNER" "$VENUE" "$TEMPLATE" "$KEYWORDS_JSON"
cargo run -p outcome-hip4-client --example deployer -- settle "$SIGNER" "$VENUE" "$OUTCOME_ID" "$FIRST_SIDE_FRACTION"
```

Registration consumes venue capacity. Verify the reported ID and contract before the
separate settlement command, which pays out the specified fraction to the first side.
The client posts once. If it returns `ExchangeError::Unconfirmed`, check the live
or settled outcome before considering another submission. Concurrent callers must
coordinate nonces per signer.

## Development

Run `just test` for the workspace tests or `just ci` for the full checks, including the minimum Rust version. The test suite checks action encoding and signing digests against fixtures generated by the Hyperliquid Python SDK. Run `just vectors` to regenerate the fixtures in a temporary environment and check for drift.

## Licence

[MIT](LICENSE) © 2026 Outcome Labs.
