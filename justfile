set shell := ["zsh", "-cu"]

# List the top-level recipes when no recipe is provided.
default:
    @just --list

# Run all non-test quality gates without modifying source files.
check:
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets --all-features -- -D warnings
    cargo check --workspace --all-targets --all-features
    cargo doc --workspace --no-deps --all-features

# Run the test suite, including the parity vectors and the doctests.
test:
    cargo test --workspace --all-targets --all-features
    cargo test --workspace --doc --all-features

# Build with every feature combination that is published.
features:
    cargo check -p outcome-hip4-core --no-default-features
    # Digest-only users can disable signer recovery.
    cargo check -p outcome-hip4-signing --no-default-features
    cargo check -p outcome-hip4-signing --all-features
    cargo test -p outcome-hip4-signing --no-default-features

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
    cargo "+${version}" check --workspace --all-targets --all-features

# All quality gates and tests, as CI runs them.
ci: check test features msrv

# Format the workspace in place.
fmt:
    cargo fmt --all

# Check the parity vectors still match the Hyperliquid Python SDK.
vectors:
    #!/usr/bin/env zsh
    # The vectors are the only thing tying this SDK to the protocol rather than to
    # its own opinion of the protocol, so a silent drift from the reference is the
    # one failure worth catching automatically. Nothing else needs Python: the
    # vectors are committed, and `just test` reads them from the repository.
    set -euo pipefail
    venv=$(mktemp -d)/venv
    trap 'rm -rf "$(dirname "$venv")"' EXIT
    print "installing the reference SDK"
    python3 -m venv "$venv"
    "$venv/bin/pip" install --quiet hyperliquid-python-sdk
    drifted=0
    for crate in signing deployer; do
      out=$(mktemp)
      "$venv/bin/python" "$crate/tests/parity/generate-deployer-vectors.py" > "$out"
      if diff -q "$crate/tests/parity/deployer-vectors.json" "$out" >/dev/null; then
        print "ok       $crate vectors match the reference"
      else
        print -u2 "drifted  $crate vectors differ from the reference:"
        diff "$crate/tests/parity/deployer-vectors.json" "$out" >&2 || true
        drifted=1
      fi
      rm -f "$out"
    done
    exit "$drifted"

# Rewrite the parity vectors from the reference.
vectors-update:
    #!/usr/bin/env zsh
    # Review the diff before committing: a change here changes what every
    # signature in the suite is checked against.
    set -euo pipefail
    venv=$(mktemp -d)/venv
    trap 'rm -rf "$(dirname "$venv")"' EXIT
    python3 -m venv "$venv"
    "$venv/bin/pip" install --quiet hyperliquid-python-sdk
    "$venv/bin/python" signing/tests/parity/generate-deployer-vectors.py \
      > signing/tests/parity/deployer-vectors.json
    cp signing/tests/parity/deployer-vectors.json deployer/tests/parity/deployer-vectors.json
    print "updated  both crates; review with: git diff"

# Check the TypeScript fixtures still match the SDK checkout at TS_SDK (see PARITY.md).
parity-ts:
    #!/usr/bin/env zsh
    set -euo pipefail
    : ${TS_SDK:?set TS_SDK to a checkout of @outcome.xyz/hip4 with dependencies installed}
    print "comparing against @outcome.xyz/hip4 at $(git -C "$TS_SDK" rev-parse --short HEAD)"
    out=$(mktemp -d)
    trap 'rm -rf "$out"' EXIT
    "$TS_SDK/node_modules/.bin/tsc" "$TS_SDK/src/index.ts" --target ES2022 --module commonjs \
      --moduleResolution node --outDir "$out" --skipLibCheck --esModuleInterop --strict
    drifted=0
    for fixture in core/tests/parity/events core/tests/parity/market-data \
                   client/tests/parity/orders client/tests/parity/portfolio; do
      name=${fixture:t}
      node "${fixture:h}/generate-$name.cjs" "$out/index.js" > "$out/$name.json"
      if diff -q "$fixture.json" "$out/$name.json" >/dev/null; then
        print "ok       $name"
      else
        print -u2 "drifted  $name:"
        diff "$fixture.json" "$out/$name.json" >&2 || true
        drifted=1
      fi
    done
    exit "$drifted"

# Dry-run publishing the crates that can be checked. Uploads nothing.
publish-check:
    #!/usr/bin/env zsh
    # Only crates whose dependencies are already on crates.io can be dry-run:
    # cargo resolves path dependencies against the registry when packaging, so
    # outcome-hip4-deployer cannot be verified until outcome-hip4-signing is
    # actually published. Publish in this order for the same reason.
    set -euo pipefail
    cargo publish --dry-run -p outcome-hip4-core
    cargo publish --dry-run -p outcome-hip4-signing
    print "skipped  outcome-hip4-deployer: depends on outcome-hip4-signing, not yet on crates.io"

# Verify the local toolchain has what the recipes above need.
doctor:
    #!/usr/bin/env zsh
    set -euo pipefail
    failed=0
    for tool in cargo rustup python3; do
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
    # Only `just vectors` needs this, and it builds its own throwaway venv.
    print "note     the reference SDK is installed on demand by: just vectors"
    exit "$failed"
