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
    println!("Spot balances: {:?}", client.spot_balances(user)?);
    println!("Outcome positions: {:?}", client.positions(user)?);
    println!("Open orders: {:?}", client.open_orders(user)?);
    println!("Outcome activity (30 days): {:?}", client.activity(user)?);
    println!("Ledger updates: {:?}", client.ledger_updates(user)?);
    Ok(())
}
