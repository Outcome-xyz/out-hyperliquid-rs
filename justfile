set shell := ["zsh", "-cu"]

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

# Build with every feature combination that is published.
features:
    cargo check --locked -p outcome-hip4-core --no-default-features
    # Digest-only users can disable signer recovery.
    cargo check --locked -p outcome-hip4-signing --no-default-features
    cargo check --locked -p outcome-hip4-signing --all-features
    cargo test --locked -p outcome-hip4-signing --no-default-features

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

# All quality gates and tests, as CI runs them.
ci: check test features msrv deny pins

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
    # Generator and committed file, in pairs. A generator writes the JSON to stdout
    # and anything else to stderr.
    pairs=(
      signing/tests/parity/generate-deployer-vectors.py  signing/tests/parity/deployer-vectors.json
      deployer/tests/parity/generate-deployer-vectors.py deployer/tests/parity/deployer-vectors.json
      trading/tests/parity/generate-trading-vectors.py   trading/tests/parity/trading-vectors.json
    )
    venv=$(mktemp -d)/venv
    trap 'rm -rf "$(dirname "$venv")"' EXIT
    print "installing the reference SDK"
    python3 -m venv "$venv"
    # Pinned, and bumped on purpose: the committed vectors were generated with exactly
    # these, so a red run means the code moved, not the reference.
    "$venv/bin/pip" install --quiet hyperliquid-python-sdk==0.24.1 eth-account==0.13.7
    drifted=0
    for generator file in "${pairs[@]}"; do
      out=$(mktemp)
      "$venv/bin/python" "$generator" > "$out"
      if diff -q "$file" "$out" >/dev/null; then
        print "ok       $file matches the reference"
      else
        print -u2 "drifted  $file differs from the reference:"
        diff "$file" "$out" >&2 || true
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
    pairs=(
      signing/tests/parity/generate-deployer-vectors.py  signing/tests/parity/deployer-vectors.json
      deployer/tests/parity/generate-deployer-vectors.py deployer/tests/parity/deployer-vectors.json
      trading/tests/parity/generate-trading-vectors.py   trading/tests/parity/trading-vectors.json
    )
    venv=$(mktemp -d)/venv
    trap 'rm -rf "$(dirname "$venv")"' EXIT
    python3 -m venv "$venv"
    "$venv/bin/pip" install --quiet hyperliquid-python-sdk==0.24.1 eth-account==0.13.7
    for generator file in "${pairs[@]}"; do
      "$venv/bin/python" "$generator" > "$file"
      print "updated  $file"
    done
    print "review with: git diff"

# Check the hip4 parity vectors still match @outcome.xyz/hip4 1.4.0.
vectors-hip4:
    #!/usr/bin/env zsh
    # Offline: the generator replaces fetch, records what hip4 would post and throws on
    # any other request. The package and viem are pinned by the lockfile; `npm ci` installs
    # exactly that, with no install scripts. Nothing else needs Node.
    set -euo pipefail
    cd trading/tests/parity/hip4
    npm ci --ignore-scripts --no-audit --no-fund --silent
    node generate.mjs --check

# Rewrite the hip4 parity vectors from @outcome.xyz/hip4 1.4.0.
vectors-hip4-update:
    #!/usr/bin/env zsh
    # Review the diff before committing: a change here changes what every
    # signature in the suite is checked against.
    set -euo pipefail
    cd trading/tests/parity/hip4
    npm ci --ignore-scripts --no-audit --no-fund --silent
    node generate.mjs
    print "review with: git diff"

# Dry-run publishing the crates that can be checked. Uploads nothing.
publish-check:
    #!/usr/bin/env zsh
    # Only crates whose dependencies are already on crates.io can be dry-run:
    # cargo resolves path dependencies against the registry when packaging, so
    # outcome-hip4-deployer cannot be verified until outcome-hip4-signing is
    # actually published. Publish in this order for the same reason.
    set -euo pipefail
    cargo publish --locked --dry-run -p outcome-hip4-core
    cargo publish --locked --dry-run -p outcome-hip4-signing
    print "skipped  outcome-hip4-deployer: depends on outcome-hip4-signing, not yet on crates.io"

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
    # Only `just vectors` needs this, and it builds its own throwaway venv.
    print "note     the reference SDK is installed on demand by: just vectors"
    # Only `just vectors-hip4` needs Node; it installs the pinned packages itself.
    print "note     Node 22 or later and npm are needed only by: just vectors-hip4"
    exit "$failed"
