set shell := ["zsh", "-cu"]

# Read live HIP-4 HTTP and WebSocket market data.
read:
    cargo run --locked -p outcome-hip4 --features ws --example testnet_read

# Inspect the owner's testnet spot balances, positions, orders and activity.
account address:
    cargo run --locked -p outcome-hip4 --example account -- testnet {{quote(address)}}

# Signed retail lifecycle; requires the explicit limits and agent in TESTNET.md.
trade:
    cargo run --locked -p outcome-hip4 --features local-signer --example testnet_trade
