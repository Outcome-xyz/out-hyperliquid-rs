//! Read a retail trading account on mainnet or testnet without a signer.
use outcome_hip4::read::InfoClient;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [network, address] = args.as_slice() else {
        return Err("usage: account mainnet|testnet ACCOUNT_ADDRESS".into());
    };
    let endpoint = match network.as_str() {
        "mainnet" => outcome_hip4::network::MAINNET_INFO_URL,
        "testnet" => outcome_hip4::network::TESTNET_INFO_URL,
        _ => return Err("choose mainnet or testnet".into()),
    };
    let client = InfoClient::new(endpoint)?;
    let user = address.parse()?;
    let report = serde_json::json!({
        "spotBalances": client.spot_balances(user)?,
        "positions": client.positions(user)?,
        "openOrders": client.open_orders(user)?,
        "activity": client.activity(user)?,
        "ledgerUpdates": client.ledger_updates(user)?,
    });
    println!("{report:#}");
    Ok(())
}
