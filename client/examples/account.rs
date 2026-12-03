//! Read a retail trading account on mainnet or testnet without a signer.
use outcome_hip4_client::read::InfoClient;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [network, address] = args.as_slice() else {
        return Err("usage: account mainnet|testnet ACCOUNT_ADDRESS".into());
    };
    let endpoint = match network.as_str() {
        "mainnet" => "https://api.hyperliquid.xyz/info",
        "testnet" => "https://api.hyperliquid-testnet.xyz/info",
        _ => return Err("choose mainnet or testnet".into()),
    };
    let client = InfoClient::new(endpoint)?;
    let user = address.parse()?;
    println!("Balances: {:?}", client.outcome_balances(user)?);
    println!("Open orders: {:?}", client.outcome_open_orders(user)?);
    println!("Recent fills: {:?}", client.recent_outcome_fills(user)?);
    Ok(())
}
