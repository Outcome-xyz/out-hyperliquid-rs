//! Search event metadata or look up a question/standalone ID without a wallet.
use outcome_hip4_client::{
    events::{Category, Event, EventQuery},
    read::InfoClient,
};

fn print_event(e: &Event) {
    println!("{}  {}  [{}]", e.id, e.display_title, e.category.id());
    for m in &e.markets {
        println!("  {}  {}", m.outcome, m.name);
        for side in &m.sides {
            println!("    {}  {}", side.coin, side.name);
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1).peekable();
    let endpoint = if args.next_if(|a| a == "--testnet").is_some() {
        "https://api.hyperliquid-testnet.xyz/info"
    } else {
        "https://api.hyperliquid.xyz/info"
    };
    let args: Vec<_> = args.collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["categories"] => for category in Category::ALL {println!("{}",category.id());},
        ["get",id] => {
            let catalog = InfoClient::new(endpoint)?.event_catalog()?;
            print_event(catalog.get(id).ok_or_else(|| format!("unknown event {id}"))?);
        }
        [] | ["list"] | ["list",_] | ["list",_,_] => {
            let category = match args.get(1) {
                None | Some(&"all") => None,
                Some(id) => Some(Category::ALL.into_iter().find(|c| c.id()==*id).ok_or_else(||format!("unknown category {id}"))?),
            };
            let query = EventQuery {category,query:args.get(2).copied().unwrap_or(""),..Default::default()};
            let catalog = InfoClient::new(endpoint)?.event_catalog()?;
            let mut events = catalog.list(query).peekable();
            if events.peek().is_none() {println!("No matching events.");}
            for event in events {print_event(event);}
        }
        _ => return Err("usage: events [--testnet] [categories | list [all|custom|recurring] [QUERY] | get EVENT_ID]".into()),
    }
    Ok(())
}
