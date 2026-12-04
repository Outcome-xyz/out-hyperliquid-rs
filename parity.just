set shell := ["zsh", "-cu"]

# Check the parity vectors still match the Hyperliquid Python SDK.
python-check:
    #!/usr/bin/env zsh
    # The vectors are the only thing tying this SDK to the protocol rather than to
    # its own opinion of the protocol, so a silent drift from the reference is the
    # one failure worth catching automatically. Nothing else needs Python: the
    # vectors are committed, and `just test` reads them from the repository.
    set -euo pipefail
    # Generator and committed file, in pairs. A generator writes the JSON to stdout
    # and anything else to stderr.
    pairs=(
      crates/hip/tests/parity/generate-deployer-vectors.py  crates/hip/tests/parity/deployer-vectors.json
      crates/hip4/tests/parity/generate-deployer-vectors.py crates/hip4/tests/parity/deployer-vectors.json
      crates/hip4/tests/parity/generate-trading-vectors.py   crates/hip4/tests/parity/trading-vectors.json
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
python-update:
    #!/usr/bin/env zsh
    # Review the diff before committing: a change here changes what every
    # signature in the suite is checked against.
    set -euo pipefail
    pairs=(
      crates/hip/tests/parity/generate-deployer-vectors.py  crates/hip/tests/parity/deployer-vectors.json
      crates/hip4/tests/parity/generate-deployer-vectors.py crates/hip4/tests/parity/deployer-vectors.json
      crates/hip4/tests/parity/generate-trading-vectors.py   crates/hip4/tests/parity/trading-vectors.json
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
hip4-check:
    #!/usr/bin/env zsh
    # Offline: the generator replaces fetch, records what hip4 would post and throws on
    # any other request. The package and viem are pinned by the lockfile; `npm ci` installs
    # exactly that, with no install scripts. Nothing else needs Node.
    set -euo pipefail
    cd crates/hip4/tests/parity/hip4
    npm ci --ignore-scripts --no-audit --no-fund --silent
    node generate.mjs --check

# Rewrite the hip4 parity vectors from @outcome.xyz/hip4 1.4.0.
hip4-update:
    #!/usr/bin/env zsh
    # Review the diff before committing: a change here changes what every
    # signature in the suite is checked against.
    set -euo pipefail
    cd crates/hip4/tests/parity/hip4
    npm ci --ignore-scripts --no-audit --no-fund --silent
    node generate.mjs
    print "review with: git diff"

# Check the TypeScript fixtures still match the SDK checkout at TS_SDK (see PARITY.md).
ts-check:
    #!/usr/bin/env zsh
    set -euo pipefail
    : ${TS_SDK:?set TS_SDK to a checkout of @outcome.xyz/hip4 with dependencies installed}
    print "comparing against @outcome.xyz/hip4 at $(git -C "$TS_SDK" rev-parse --short HEAD)"
    out=$(mktemp -d)
    trap 'rm -rf "$out"' EXIT
    "$TS_SDK/node_modules/.bin/tsc" "$TS_SDK/src/index.ts" --target ES2022 --module commonjs \
      --moduleResolution node --outDir "$out" --skipLibCheck --esModuleInterop --strict
    drifted=0
    for fixture in crates/hip4/tests/parity/events crates/hip4/tests/parity/market-data \
                   crates/hip4/tests/parity/orders crates/hip4/tests/parity/portfolio; do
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
