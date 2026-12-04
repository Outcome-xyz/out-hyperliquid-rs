set shell := ["zsh", "-cu"]

# Read live HIP-4 HTTP and WebSocket market data.
read:
    cargo run --locked -p outcome-hip4 --features ws --example testnet_read

# Signed retail lifecycle; requires the explicit limits and agent in TESTNET.md.
trade:
    cargo run --locked -p outcome-hip4 --features local-signer --example testnet_trade
