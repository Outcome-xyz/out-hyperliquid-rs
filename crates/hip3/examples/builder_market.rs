//! Read the first live instrument, its book and its DEX midpoint without a signer.
use outcome_hip3::{info::InfoClient, market_data, network, signing::Chain};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dex = std::env::args().nth(1).ok_or("usage: builder_market DEX")?;
    let chain = Chain::Mainnet;
    let markets = market_data::instruments(chain, &dex)?;
    let Some(market) = markets.first() else {
        println!("No live markets on {dex}.");
        return Ok(());
    };
    let info = InfoClient::new(network::info_url(chain))?;
    let book = info.book(&market.coin)?;
    let mids = info.dex_mids(&dex)?;
    println!("{} (asset {})", market.coin, market.asset_id);
    println!(
        "Mid: {}",
        mids.get(&market.coin).map_or("unquoted", String::as_str)
    );
    if let Some(book) = book {
        println!(
            "Bid: {}  Ask: {}",
            book.levels[0].first().map_or("unquoted", |l| &l.px),
            book.levels[1].first().map_or("unquoted", |l| &l.px)
        );
    }
    Ok(())
}
