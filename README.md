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

## Use it in your app

```sh
cargo add outcome-hip4-client --git https://github.com/Outcome-xyz/out-hyperliquid-rs --features ws
```

`read::InfoClient` fetches templates, live outcomes, settlements, books, and recent trades.
HTTP calls are blocking. In a Tokio application, run them on a blocking thread. The optional
`ws::MarketStream` is async. After a disconnect, continue polling to restore subscriptions.
Each `Connected` event starts a new session. Refresh the book and account for possible gaps in trades.

Read outcome balances, open orders, and recent fills with a public trading account address.
Run `cargo run -p outcome-hip4-client --example account -- mainnet "$ACCOUNT"` from a checkout.
Use the address that owns the account when trading through an agent. The fill list covers
only the exchange's recent account-wide window.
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
five places and defaults to a $1 minimum. Use `OrderSizing::new("2.50")` for a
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
| Build order, cancel, modify, referrer and account-mode actions with a builder and sub-builders, turn price text into outcome wire form, or get the approval typed data a wallet signs. No keys, no network | [`outcome-hip4-trading`](trading/src/lib.rs) |
| Sign a digest or an L1 action with a secp256k1 key lent for one call (k256 0.14.0). The only crate that touches a key | [`outcome-hip4-signer`](signer/src/lib.rs) |
| Call the trading builders, price text, approvals and agent signing from Swift or Kotlin (UniFFI 0.33.0). Not published; built into the mobile libraries | [`outcome-hip4-uniffi`](mobile/uniffi/src/lib.rs) |

Core, deployer, signing, trading, signer, and the mobile bindings work offline by default. Your application handles key storage. TypeScript users can use the [companion SDK](https://github.com/Outcome-xyz/hip4).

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

## Mobile bindings

Use `outcome-hip4-client` to read markets and send orders over HTTP from a server or CLI. Use `outcome-hip4-trading` and `outcome-hip4-signer` (through `outcome-hip4-uniffi` on phones) to build and sign actions offline, with no network code in the library; the app posts the signed action itself.

`outcome-hip4-uniffi` exposes the trading builders, `format_outcome_price`, the two approvals and `sign_agent_action` to Swift (module `OutcomeHip4`) and Kotlin (package `xyz.outcome.hip4`). `sign_agent_action` signs only the five agent actions, read strictly from their wire JSON (at most 256 KiB), under a nonce with no vault or expiry. Nothing in the bindings signs an arbitrary digest.

The agent key is passed as bytes and borrowed for the call; the library keeps nothing after it returns. The bindings make no copy of their own, but k256 moves the secret scalar through stack temporaries that are not all wiped. On Swift pass `Data`. On Kotlin pass a **direct** `ByteBuffer` (`ByteBuffer.allocateDirect(32)`); its bytes from `position()` to `limit()` are the key, and a heap buffer is refused with `IllegalArgumentException`. Keep the buffer reachable until the call returns, then wipe it. A key that is not 32 bytes holding a valid secp256k1 scalar is refused with `CoreError.InvalidKey`, and no error carries key bytes.

The generators are vendored in `mobile/uniffi-bindgen` at the same UniFFI version. Phone builds must use `-p outcome-hip4-uniffi`. A `--workspace` build selects the generator too, and Cargo then compiles the generator's tooling (`cargo_metadata`, `clap` and the rest) into the phone library; no check can see that, because it depends on the command a script runs. `uniffi-bindgen` is left out of the workspace's default members, so a bare `cargo build --target …` at the root keeps the generator out; it does build the HTTP `client` crate, so phone builds still use `-p outcome-hip4-uniffi`. `just phone-tree-check` checks both: the `-p outcome-hip4-uniffi` dependency tree on each phone target, and the default members.

The generated bindings are checked in: Swift in `mobile/swift` (sources, and the C header and module map of module `OutcomeHip4FFI`), Kotlin in `mobile/android`. After changing the exported API or its doc comments, run `just bindings` to regenerate them; `just bindings-check`, part of `just ci`, fails while they are stale.

### Swift package

`mobile/swift` is a Swift package (Swift 6, iOS 17, macOS 14) with one product, `OutcomeHip4`. Its binary target is `OutcomeHip4FFI.xcframework`, which is built locally and not checked in. On a Mac with Xcode and the Rust targets `aarch64-apple-ios`, `aarch64-apple-ios-sim` and `aarch64-apple-darwin`:

- `just ios` (`mobile/scripts/build-ios.sh`) builds the static library for iOS devices, the iOS simulator and Apple-silicon Macs, packs it with the C header and module map into the XCFramework, copies the vector files the Swift tests read, prints each library's size, and checks that the bindings generated from the iOS library equal the checked-in ones. Source paths are remapped (`mobile/scripts/phone-build-env.sh`) and the build fails if a library still holds a path of the build machine. `just ios --release-zip` also writes `dist/OutcomeHip4FFI.xcframework.zip`, reproducibly (fixed timestamps, sorted entries), and prints its SwiftPM checksum.
- `just ios-test` builds, then runs the Swift tests with `swift test` on the Mac and with `xcodebuild test` on the first available iPhone simulator (`mobile/scripts/test-ios-sim.sh`). The tests run both reference vector sets through the generated Swift API.

Today `Package.swift` points at the XCFramework by local path, so the package works only as a local dependency of a checkout where `just ios` has run. Apps consume the release zip and its checksum, which the release workflow publishes (see Releases below), through a `url:` and `checksum:` binary target. Either way, depend on the `OutcomeHip4` product. Catch `CoreError` and, separately, any other error: a panic inside the library arrives as UniFFI's internal error type, not as `CoreError`.

### Android library

`mobile/android` is a Gradle Android library (namespace `xyz.outcome.hip4`, min SDK 28, compile SDK 35, JDK 17) with the generated Kotlin and the native libraries for `arm64-v8a` and `x86_64`. The native libraries are built locally into `src/main/jniLibs` and not checked in. With `cargo-ndk` 4.1.2 (the script requires exactly this version, since it shapes the libraries' bytes), the Rust targets `aarch64-linux-android` and `x86_64-linux-android`, NDK `29.0.14206865` in `ANDROID_NDK_HOME`, `ANDROID_HOME` and `JAVA_HOME`:

- `just android` (`mobile/scripts/build-android.sh`) builds both libraries for API 28 and up, and the host library the JVM tests load. As for iOS, source paths are remapped and the build fails if a library holds a path of the build machine. It also fails if a library has an ELF `LOAD` segment aligned below 16 KB (`mobile/scripts/check-16kb.sh`), which Android 15 devices with 16 KB pages cannot load, then prints each library's size and checks that the bindings generated from the Android library equal the checked-in ones. `just android --release-zip` also writes `dist/outcome-hip4-android.zip` (both libraries and the Kotlin file) and `dist/outcome-hip4.aar` (`./gradlew assembleRelease`), both reproducibly; the AAR passes the same 16 KB check. The Gradle distribution and every Gradle dependency are verified by sha256 (`gradle/wrapper/gradle-wrapper.properties`, `gradle/verification-metadata.xml`); after changing a dependency, regenerate the metadata with `./gradlew --write-verification-metadata sha256 testDebugUnitTest assembleRelease assembleDebugAndroidTest` and review the diff. Regeneration records only the `aapt2` jar of the machine it runs on (`aapt2-<version>-osx.jar` on a Mac); add the `-linux.jar` and `-windows.jar` hashes for the same version by hand, checked against fresh downloads from Google Maven, or the Linux CI job fails verification.
- `just android-test` builds, runs the Kotlin tests on the JVM, checks the test APK (every library 16 KB aligned, only the two ABI folders, `zipalign -c -P 16`), then runs the same tests on the connected device or emulator. Start an emulator first, for example an arm64 API 35 image. The tests run both reference vector sets through the generated Kotlin API.

The AAR does not carry its dependency: add `implementation("net.java.dev.jna:jna:5.19.1@aar")` next to it. Set `ndk { abiFilters += listOf("arm64-v8a", "x86_64") }` in the app's `defaultConfig`: JNA's AAR also ships 32-bit and other ABIs, and an app that keeps them installs on a device this library has no build for and fails on the first call with `UnsatisfiedLinkError`. Pass the key in a direct `ByteBuffer`, keep a reference to it until the call returns and wipe it afterwards, as the tests do. Catch `CoreException` and, separately, `InternalException`: a panic inside the library arrives as the latter. An app that minifies with R8 has to keep `com.sun.jna` and `xyz.outcome.hip4` classes, which JNA reads by reflection; the AAR ships no keep rules yet and a minified build is not tested.

Linked size added to an app, per ABI (stripped, as packed in the APK): `arm64-v8a` about 0.74 MB for the core plus 0.17 MB for JNA's `libjnidispatch.so`; `x86_64` about 0.81 MB plus 0.12 MB.

### Releases

Pushing a tag `v<version>` (or `v<version>-rc.<n>`, published as a pre-release), where `<version>` is `outcome-hip4-uniffi`'s version, runs `.github/workflows/release.yml`: every quality gate, the iOS and Android builds and tests from scratch with no cache, then a GitHub Release with `OutcomeHip4FFI.xcframework.zip`, `outcome-hip4-android.zip`, `outcome-hip4.aar`, the two generated binding files, `vectors.zip` and `SHA256SUMS`. The release notes carry the `binaryTarget` snippet with its URL and SwiftPM checksum.

The release checksums (the SwiftPM checksum of the XCFramework zip, and the sha256 of the Android zip and the AAR) come only from that CI run: the XCFramework is built on the macOS runner, the Android files on the Linux runner. Never take them from a local build. Each build is reproducible on its own OS, but the Android files built on macOS differ from those built on Linux, so a local checksum is not the published one.

On a pull request, the iOS job runs only when the `ios-ci` label is on it: adding the label runs it once (`ios-label.yml`), and every later push runs it again while the label stays. A push to `main` runs the Rust and Android jobs but not the iOS job; apart from labelled pull requests, the iOS job runs on a release tag.

## Development

Repository layout: the SDK crates (`core`, `deployer`, `signing`, `client`, `trading`, `signer`) sit at the root and build without any phone tooling. `mobile/` is the phone packaging and bindings: the UniFFI crate (`mobile/uniffi`), its vendored generator (`mobile/uniffi-bindgen`), the Swift package (`mobile/swift`), the Android library (`mobile/android`) and the scripts that build and check them (`mobile/scripts`).

Run `just test` for the workspace tests or `just ci` for the full checks, including the minimum Rust version. The test suite checks action encoding and signing digests against fixtures generated by the Hyperliquid Python SDK. Run `just vectors` to regenerate the fixtures in a temporary environment and check for drift. The trading actions are also checked against vectors generated offline from `@outcome.xyz/hip4` `1.4.0`; `just vectors-hip4` regenerates them with Node 22 or later and checks for drift.

## Licence

[MIT](LICENSE) © 2026 Outcome Labs.
