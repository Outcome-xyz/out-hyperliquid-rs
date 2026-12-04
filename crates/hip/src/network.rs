//! Official Hyperliquid endpoint URLs for each network.

use crate::signing::Chain;

/// Mainnet API base URL.
pub const MAINNET_API_URL: &str = "https://api.hyperliquid.xyz";
/// Mainnet info URL.
pub const MAINNET_INFO_URL: &str = "https://api.hyperliquid.xyz/info";
/// Mainnet exchange URL.
pub const MAINNET_EXCHANGE_URL: &str = "https://api.hyperliquid.xyz/exchange";
/// Mainnet explorer RPC URL.
pub const MAINNET_EXPLORER_URL: &str = "https://rpc.hyperliquid.xyz/explorer";
/// Mainnet WebSocket URL.
pub const MAINNET_WS_URL: &str = "wss://api.hyperliquid.xyz/ws";
/// Testnet API base URL.
pub const TESTNET_API_URL: &str = "https://api.hyperliquid-testnet.xyz";
/// Testnet info URL.
pub const TESTNET_INFO_URL: &str = "https://api.hyperliquid-testnet.xyz/info";
/// Testnet exchange URL.
pub const TESTNET_EXCHANGE_URL: &str = "https://api.hyperliquid-testnet.xyz/exchange";
/// Testnet explorer RPC URL.
pub const TESTNET_EXPLORER_URL: &str = "https://rpc.hyperliquid-testnet.xyz/explorer";
/// Testnet WebSocket URL.
pub const TESTNET_WS_URL: &str = "wss://api.hyperliquid-testnet.xyz/ws";

/// API base URL, without a trailing slash.
#[must_use]
pub const fn api_base(chain: Chain) -> &'static str {
    match chain {
        Chain::Mainnet => MAINNET_API_URL,
        Chain::Testnet => TESTNET_API_URL,
    }
}

/// The `/info` URL.
#[must_use]
pub const fn info_url(chain: Chain) -> &'static str {
    match chain {
        Chain::Mainnet => MAINNET_INFO_URL,
        Chain::Testnet => TESTNET_INFO_URL,
    }
}

/// The `/exchange` URL.
#[must_use]
pub const fn exchange_url(chain: Chain) -> &'static str {
    match chain {
        Chain::Mainnet => MAINNET_EXCHANGE_URL,
        Chain::Testnet => TESTNET_EXCHANGE_URL,
    }
}

/// The explorer RPC URL, for `userDetails`, `txDetails` and `blockDetails`.
#[must_use]
pub const fn explorer_url(chain: Chain) -> &'static str {
    match chain {
        Chain::Mainnet => MAINNET_EXPLORER_URL,
        Chain::Testnet => TESTNET_EXPLORER_URL,
    }
}

/// The market data WebSocket URL.
#[must_use]
pub const fn ws_url(chain: Chain) -> &'static str {
    match chain {
        Chain::Mainnet => MAINNET_WS_URL,
        Chain::Testnet => TESTNET_WS_URL,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_extend_the_api_base() {
        for chain in [Chain::Mainnet, Chain::Testnet] {
            assert_eq!(info_url(chain), format!("{}/info", api_base(chain)));
            assert_eq!(exchange_url(chain), format!("{}/exchange", api_base(chain)));
        }
    }
}
