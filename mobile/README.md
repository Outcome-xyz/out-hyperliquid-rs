# HIP-4 mobile bindings

Build trading actions and sign them offline from Swift or Kotlin. Your app stores the key, allocates the nonce and posts the signed action. For agent and builder-fee approvals, the bindings return the action JSON and EIP-712 digest for the owner wallet to sign. They also format outcome prices.

## Swift package

Use Swift 6 with iOS 17 or macOS 14 and later. From a checkout on a Mac, run `just mobile::ios`, add [mobile/swift](swift) as a local Swift package, depend on the `OutcomeHip4` product and `import OutcomeHip4`. The local package expects `OutcomeHip4FFI.xcframework` beside `Package.swift`.

For a release integration, use the XCFramework URL and SwiftPM checksum from the same GitHub Release in your binary target alongside the matching generated Swift source. Handle `CoreError` for SDK errors and other thrown errors for UniFFI internal failures.

## Android library

Use the release AAR, or build `dist/outcome-hip4.aar` with `just mobile::android --release-zip`. Place it in the app’s `libs` directory and configure Gradle:

```kotlin
dependencies {
    implementation(files("libs/outcome-hip4.aar"))
    implementation("net.java.dev.jna:jna:5.19.1@aar")
}
android.defaultConfig.ndk.abiFilters += listOf("arm64-v8a", "x86_64")
```

Import `xyz.outcome.hip4`. The library targets API 28 and later. The ABI filter keeps JNA and the native HIP-4 library on the same supported architectures. Catch `CoreException` for SDK errors and `InternalException` for a Rust panic. Apps using R8 need keep rules for `com.sun.jna` and `xyz.outcome.hip4`. The AAR ships without keep rules, and minified builds are untested.

## Sign an agent action

Pass wire JSON from an action builder, a fresh nonce, the network and an approved agent’s 32-byte secp256k1 key. `signAgentAction` accepts order, cancel, modify, set-referrer and agent-set-abstraction actions up to 256 KiB. It signs with no vault or expiry. For orders, supply the builder explicitly or omit it. The zero-fee Outcome default applies to the Rust HTTP client. Wallet approvals require the account wallet to sign their typed data separately.

In Swift, pass a mutable `Data` buffer and clear it after the synchronous call. In Kotlin, pass a **direct** `ByteBuffer`. Its bytes between `position()` and `limit()` must contain exactly the key. A heap buffer raises `IllegalArgumentException`; an invalid scalar raises an SDK invalid-key error. Keep the buffer reachable until the call returns and wipe it even on failure. For example, given an `actionJson`, `nonce` and an exclusively owned `key` buffer positioned for reading:

```kotlin
val signed = try {
    signAgentAction(actionJson, nonce, Network.TESTNET, key)
} finally {
    key.clear()
    while (key.hasRemaining()) key.put(0.toByte())
}
```

The bindings borrow the key for the call. Wiping the app buffer does not erase other copies or all temporary values used by the signing library. The [Swift tests](swift/Tests/OutcomeHip4Tests/VectorTests.swift) exercise signing, invalid inputs and key slices.

## Maintainers

### Bindings and builds

Build the phone crate with `-p outcome-hip4-uniffi`. A workspace-wide build also selects the [binding generator](uniffi-bindgen) and unifies its tooling dependencies. `just mobile::tree-check` checks the phone targets for network and generator dependencies, and for date crates (chrono, iana-time-zone, core-foundation-sys, android_system_properties, android-tzdata), which come only with outcome-hip4's `templates` feature. After changing exported APIs or their doc comments, run `just mobile::bindings`. `just mobile::bindings-check` compares generated files with the checked-in Swift and Kotlin sources.

| Platform | Prerequisites | Build and test from the repository root |
| --- | --- | --- |
| Apple | macOS, Xcode, Rust targets `aarch64-apple-ios`, `aarch64-apple-ios-sim`, `aarch64-apple-darwin` | `just mobile::ios-test` builds the XCFramework and runs Swift tests on the Mac and an iPhone simulator. `just mobile::ios --release-zip` packages the XCFramework and prints its checksum. |
| Android | JDK 17, Android SDK 35, `cargo-ndk` 4.1.2, NDK `29.0.14206865`, Rust targets `aarch64-linux-android` and `x86_64-linux-android`. Set `JAVA_HOME`, `ANDROID_HOME` and `ANDROID_NDK_HOME`. | Start a device or emulator and run `just mobile::android-test` for JVM tests, APK alignment checks and device tests. `just mobile::android --release-zip` packages the AAR and native libraries. |

Both builds remap source paths, reject binaries containing build-machine paths and compare generated bindings. Android packaging checks 16 KiB alignment. The [Gradle wrapper](android/gradle/wrapper/gradle-wrapper.properties) and [dependency verification metadata](android/gradle/verification-metadata.xml) pin checksums. After a dependency update, run `./gradlew --write-verification-metadata sha256 testDebugUnitTest assembleRelease assembleDebugAndroidTest` from `mobile/android` and review the diff. Gradle records the `aapt2` JAR for the host OS. Verify the SHA-256 hashes of the other OS variants against fresh Google Maven downloads before adding them to the metadata.

### Releases

Tag `v<version>` or `v<version>-rc.<n>` using the `outcome-hip4-uniffi` package version. The [release workflow](../.github/workflows/release.yml) builds and tests on clean runners and publishes the XCFramework zip, Android zip, AAR, generated binding files, parity vectors and `SHA256SUMS`. Use the checksums in that release. Local Android builds on macOS can differ from release artifacts built on Linux.

The `ios-ci` pull request label enables the iOS job for the current head and subsequent pushes while the label is present. Pushes to `main` run Rust and Android checks. Release tags also run the iOS build.
