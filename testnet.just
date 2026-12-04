set shell := ["zsh", "-cu"]

[private]
default:
    @just --list testnet

# Read live HIP-4 HTTP and WebSocket market data.
read:
    cargo run --locked -p outcome-hip4 --features ws --example testnet_read

# Install Foundry with Homebrew if the CLI wallet tool is missing.
tools:
    #!/usr/bin/env zsh
    set -eu
    if ! command -v cast >/dev/null; then
      command -v brew >/dev/null || { print -u2 "Homebrew unavailable. Install Foundry using the instructions in TESTNET_ACCOUNT.md."; exit 1; }
      brew install foundry
    fi
    cast --version

# Create a password-encrypted testnet owner keystore with Foundry's cast.
create-owner:
    #!/usr/bin/env zsh
    set -eu
    command -v cast >/dev/null || { print -u2 "Missing Foundry cast. Run just testnet::tools or see TESTNET_ACCOUNT.md."; exit 1; }
    umask 077
    dir="$HOME/.config/outcome-testnet"
    mkdir -p "$dir"
    if [[ -e "$dir/owner" || -L "$dir/owner" ]]; then
      print -u2 "Owner keystore already exists at $dir/owner"
      exit 1
    fi
    cast wallet new "$dir" owner

# Inspect the owner's testnet spot balances, positions, orders and activity.
account address:
    cargo run --locked -p outcome-hip4 --example account -- testnet {{quote(address)}}

# Place, modify and cancel, then attempt a fill and verify builder codes. Executed shares remain in the account.
trade address:
    cargo run --locked -p outcome-hip4 --features local-signer --example testnet_trade -- {{quote(address)}} fill

# Verify post-only placement, modification and cancellation.
orders address:
    cargo run --locked -p outcome-hip4 --features local-signer --example testnet_trade -- {{quote(address)}}
