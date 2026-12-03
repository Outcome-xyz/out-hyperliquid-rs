//! Official Hyperliquid endpoint URLs for each network.

use outcome_hip4_signing::Chain;

/// API base URL, without a trailing slash.
#[must_use]
pub const fn api_base(chain: Chain) -> &'static str {
    match chain {
        Chain::Mainnet => "https://api.hyperliquid.xyz",
        Chain::Testnet => "https://api.hyperliquid-testnet.xyz",
    }
}

/// The `/info` URL.
#[must_use]
pub const fn info_url(chain: Chain) -> &'static str {
    match chain {
        Chain::Mainnet => "https://api.hyperliquid.xyz/info",
        Chain::Testnet => "https://api.hyperliquid-testnet.xyz/info",
    }
}

/// The `/exchange` URL.
#[must_use]
pub const fn exchange_url(chain: Chain) -> &'static str {
    match chain {
        Chain::Mainnet => "https://api.hyperliquid.xyz/exchange",
        Chain::Testnet => "https://api.hyperliquid-testnet.xyz/exchange",
    }
}

/// The explorer RPC URL, for `userDetails`, `txDetails` and `blockDetails`.
#[must_use]
pub const fn explorer_url(chain: Chain) -> &'static str {
    match chain {
        Chain::Mainnet => "https://rpc.hyperliquid.xyz/explorer",
        Chain::Testnet => "https://rpc.hyperliquid-testnet.xyz/explorer",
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
