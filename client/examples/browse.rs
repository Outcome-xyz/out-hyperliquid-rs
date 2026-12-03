//! Browse current outcomes and show both sides of one market, without a wallet.
use outcome_hip4_client::read::{InfoClient, Side, side_coin};
use outcome_hip4_core::{find, read_deployed_outcomes, render};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1).peekable();
    let endpoint = if args.next_if(|arg| arg == "--testnet").is_some() {
        "https://api.hyperliquid-testnet.xyz/info"
    } else {
        "https://api.hyperliquid.xyz/info"
    };
    let selected = args.next().map(|id| id.parse::<u64>()).transpose()?;
    if args.next().is_some() {
        return Err("usage: browse [--testnet] [OUTCOME_ID]".into());
    }
    let info = InfoClient::new(endpoint)?;
    let snapshot = info.outcome_meta()?;
    let templates = info.templates()?;
    let decoded = read_deployed_outcomes(&snapshot.outcomes, &snapshot.questions, None);
    for (outcome, market) in snapshot
        .outcomes
        .iter()
        .zip(&decoded)
        .filter(|(o, _)| selected.is_none_or(|id| o.outcome == id))
        .take(if selected.is_some() { 1 } else { 10 })
    {
        let title = market
            .template_id
            .as_deref()
            .and_then(|id| find(&templates, id))
            .map_or_else(
                || outcome.name.clone(),
                |template| render(&template.name, &market.keywords),
            );
        println!("{}  {title}", outcome.outcome);
        for (index, side) in [Side::First, Side::Second].into_iter().enumerate() {
            let coin = side_coin(outcome.outcome, side);
            let label = &market.side_names[index];
            let name = label.strip_prefix("template:").unwrap_or(label);
            if selected.is_none() {
                println!("  {name}  {coin}");
                continue;
            }
            if let Some(book) = info.book(&coin)? {
                let [bids, asks] = book.levels;
                let bid = bids.first().map_or("—", |l| l.px.as_str());
                let ask = asks.first().map_or("—", |l| l.px.as_str());
                println!("  {name}  {coin}  bid {bid}  ask {ask}");
            } else {
                println!("  {name}  {coin}  no book available");
            }
        }
    }
    if let Some(id) = selected {
        if snapshot.outcome(id).is_none() {
            return Err(format!("Outcome {id} is no longer live").into());
        }
    } else if decoded.is_empty() {
        println!("No live outcome markets.");
    }
    Ok(())
}
