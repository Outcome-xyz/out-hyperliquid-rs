set shell := ["zsh", "-cu"]

# Read live HIP-4 HTTP and WebSocket market data.
read:
    cargo run --locked -p outcome-hip4 --features ws --example testnet_read

# Create a password-encrypted testnet owner keystore with Foundry's cast.
create-owner:
    #!/usr/bin/env zsh
    set -eu
    command -v cast >/dev/null || { print -u2 "Install Foundry's cast to create an encrypted keystore."; exit 1; }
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

# Signed retail lifecycle; requires the explicit limits and agent in TESTNET.md.
trade:
    cargo run --locked -p outcome-hip4 --features local-signer --example testnet_trade
