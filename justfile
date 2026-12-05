set shell := ["zsh", "-cu"]

# Swift and Kotlin bindings, builds and tests.
mod mobile

# Check and regenerate SDK parity fixtures.
mod parity

# Live HIP-4 testnet checks.
mod testnet

# List the top-level recipes when no recipe is provided.
default:
    @just --list

# Run all non-test quality gates without modifying source files.
check:
    cargo fmt --all -- --check
    cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
    cargo check --locked --workspace --all-targets --all-features
    cargo doc --locked --workspace --no-deps --all-features

# Run the test suite, including the parity vectors and the doctests.
test:
    cargo test --locked --workspace --all-targets --all-features
    cargo test --locked --workspace --doc --all-features

# Measure line coverage for the SDK libraries and write an HTML report.
coverage:
    #!/usr/bin/env zsh
    set -euo pipefail
    report=target/coverage
    mkdir -p "$report"
    cargo llvm-cov clean --workspace
    cargo llvm-cov --locked -p outcome-hip -p outcome-hip3 -p outcome-hip4 --all-features --lib --tests --examples --no-report
    exclude='/(tests|examples|mobile)/'
    cargo llvm-cov report --html --output-dir "$report" --ignore-filename-regex "$exclude"
    cargo llvm-cov report --json --summary-only --ignore-filename-regex "$exclude" | python3 scripts/coverage-summary.py "$report/percentage.txt" > "$report/summary.md"
    cat "$report/summary.md"

# Check product features independently so workspace feature unification cannot hide leaks.
features:
    #!/usr/bin/env zsh
    set -euo pipefail
    for package in outcome-hip outcome-hip4 outcome-hip3; do
      cargo check --all-targets --locked -p "$package"
      cargo check --all-targets --locked -p "$package" --no-default-features
      for feature in http async ws verification local-signer; do
        cargo check --all-targets --locked -p "$package" --no-default-features --features "$feature"
      done
    done
    cargo check --all-targets --locked -p outcome-hip4 --no-default-features --features deployer
    cargo check --all-targets --locked -p outcome-hip4 --no-default-features --features rewards
    cargo check --all-targets --locked -p outcome-hip4 --no-default-features --features templates
    # Intra-doc links must resolve without the default features too, which gate `templates`.
    RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps -p outcome-hip4 --no-default-features
    for feature in local-signer deployer templates; do
      RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps -p outcome-hip4 --no-default-features --features "$feature"
    done
    hip3_tree=$(cargo tree --locked -p outcome-hip3 -e normal,build --prefix none)
    if print -r -- "$hip3_tree" | grep -E '^(outcome-hip4|k256) '; then
      print -u2 "read-only HIP-3 depends on HIP-4 or signing keys"
      exit 1
    fi
    offline_tree=$(cargo tree --locked -p outcome-hip4 --no-default-features --features deployer -e normal,build --prefix none)
    if print -r -- "$offline_tree" | grep -E '^(reqwest|tokio|rustls|k256) '; then
      print -u2 "offline deployer pulled in networking or key handling"
      exit 1
    fi

# Check the crates still build on the declared MSRV.
msrv:
    #!/usr/bin/env zsh
    set -euo pipefail
    version=$(sed -n 's/^rust-version = "\(.*\)"/\1/p' Cargo.toml | head -1)
    if ! rustup toolchain list | grep -q "^${version}"; then
      print -u2 "missing  Rust ${version}; install with: rustup toolchain install ${version}"
      exit 1
    fi
    print "checking against Rust ${version}"
    cargo "+${version}" check --locked --workspace --all-targets --all-features

# Check advisories, licences, duplicate and wildcard dependencies, and sources (deny.toml).
deny:
    cargo deny --locked check

# Check dependency policy, pinned versions, RustSec advisories and committed secrets.
security: deny pins
    cargo audit --file Cargo.lock
    gitleaks git --redact --log-opts=HEAD

# All quality gates and tests, as CI runs them.
ci: check test features msrv deny pins mobile::tree-check mobile::bindings-check

# Check the pinned dependencies resolve to exactly the reviewed versions.
pins:
    #!/usr/bin/env zsh
    # k256 is the curve under every signature: one copy, the reviewed version, or
    # the build fails. Two copies in the tree would mean two curve implementations.
    set -euo pipefail
    if ! git ls-files --error-unmatch Cargo.lock >/dev/null 2>&1; then
      print -u2 "missing  Cargo.lock is not tracked, so nothing holds the pins"
      exit 1
    fi
    # The whole tree rather than `-i k256`, which refuses to answer when two
    # versions are present: that is exactly the case to report.
    versions=$(cargo tree --locked -e normal,dev --workspace --target all --prefix none -f '{p}' \
      | sed -n 's/^k256 v\([^ ]*\).*/\1/p' | sort -u)
    if [[ "$versions" == "0.14.0" ]]; then
      print "ok       k256 0.14.0"
    else
      print -u2 "drifted  k256 resolves to: ${versions//$'\n'/, } (want exactly 0.14.0)"
      exit 1
    fi
    # UniFFI: the bindings are generated by the same version that builds the library.
    uniffi_versions=$(cargo tree --locked -e normal,dev --workspace --target all --prefix none -f '{p}' \
      | sed -n 's/^uniffi v\([^ ]*\).*/\1/p' | sort -u)
    if [[ "$uniffi_versions" == "0.33.0" ]]; then
      print "ok       uniffi 0.33.0"
    else
      print -u2 "drifted  uniffi resolves to: ${uniffi_versions//$'\n'/, } (want exactly 0.33.0)"
      exit 1
    fi
    # That the phone library links none of the generator's tooling is `just mobile::tree-check`.

# Format the workspace in place.
fmt:
    cargo fmt --all

# Verify all publishable crates and their packaged license notices.
publish-check:
    #!/usr/bin/env zsh
    set -euo pipefail
    cargo publish --locked --dry-run -p outcome-hip -p outcome-hip3 -p outcome-hip4
    target=$(cargo metadata --locked --no-deps --format-version 1 | jq -r '.target_directory')
    for crate in outcome-hip outcome-hip3 outcome-hip4; do
      version=$(cargo pkgid -p "$crate" | sed 's/.*[#@]//')
      tar -xzOf "$target/package/tmp-crate/$crate-$version.crate" "$crate-$version/LICENSE" | cmp LICENSE -
    done

# Verify the local toolchain has what the recipes above need.
doctor:
    #!/usr/bin/env zsh
    set -euo pipefail
    failed=0
    for tool in cargo rustup python3 just; do
      if command -v "$tool" >/dev/null 2>&1; then
        print "ok       $tool"
      else
        print "missing  $tool"
        failed=1
      fi
    done
    for pair in "fmt:rustfmt" "clippy:clippy"; do
      subcommand="${pair%%:*}"
      component="${pair##*:}"
      if cargo "$subcommand" --version >/dev/null 2>&1; then
        print "ok       $component"
      else
        print "missing  $component (rustup component add $component)"
        failed=1
      fi
    done
    version=$(sed -n 's/^rust-version = "\(.*\)"/\1/p' Cargo.toml | head -1)
    if rustup toolchain list | grep -q "^${version}"; then
      print "ok       Rust ${version} (MSRV)"
    else
      print "missing  Rust ${version} (rustup toolchain install ${version})"
      failed=1
    fi
    # `just deny` needs it; 0.21.0 is the newest release that builds on the pinned toolchain.
    if deny_version=$(cargo deny --version 2>/dev/null); then
      print "ok       ${deny_version}"
    else
      print "missing  cargo-deny (cargo install --locked cargo-deny --version 0.21.0)"
      failed=1
    fi
    if command -v cast >/dev/null; then
      print "ok       Foundry cast (just testnet::create-owner)"
    else
      print "optional Foundry cast for just testnet::create-owner (install with just testnet::tools or see TESTNET_ACCOUNT.md)"
    fi
    # Only `just parity::python-check` needs this, and it builds its own throwaway venv.
    print "note     the reference SDK is installed on demand by: just parity::python-check"
    # Only `just mobile::android` and `just mobile::android-test` need these; they are notes, not failures.
    # mobile/scripts/build-android.sh requires exactly this version: it shapes the libraries' bytes.
    ndk_version=$(cargo ndk --version 2>/dev/null || true)
    if [[ "$ndk_version" == "cargo-ndk 4.1.2" ]]; then
      print "note     ${ndk_version} (just mobile::android)"
    else
      print "note     cargo-ndk 4.1.2 is needed by just mobile::android, found: ${ndk_version:-none} (cargo install --locked cargo-ndk --version 4.1.2)"
    fi
    for var in JAVA_HOME ANDROID_HOME ANDROID_NDK_HOME; do
      if [[ -n "${(P)var:-}" && -d "${(P)var}" ]]; then
        print "note     ${var}=${(P)var}"
      else
        print "note     ${var} is unset or not a folder; just mobile::android / mobile::android-test need it"
      fi
    done
    exit "$failed"
