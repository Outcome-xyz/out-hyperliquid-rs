//! Testnet-only deployment example with an external raw-digest signer.
//! See the README for registering and settling in separate invocations.
use std::{
    collections::{BTreeMap, HashSet},
    io,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use alloy_primitives::{Address, B256};
use outcome_hip4_client::{ExchangeClient, read::InfoClient};
use outcome_hip4_core::{RoleKind, assert_instance, instance_description, require};
use outcome_hip4_deployer::{OutcomeDeploy, SettleableOutcome, Venue, fee_scale, settle_fraction};
use outcome_hip4_signing::{Chain, Context, Signature};

type Error = Box<dyn std::error::Error + Send + Sync>;

fn sign(digest: B256) -> Result<Signature, Error> {
    eprintln!(
        "Sign this raw testnet digest with the specified account and enter signature JSON (r, s, v):\n{digest}"
    );
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
}

fn submit(action: &OutcomeDeploy, signer: Address) -> Result<(), Error> {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_millis()
        .try_into()?;
    eprintln!(
        "Action for review (nonce {nonce}): {}",
        serde_json::to_string_pretty(action)?
    );
    let response =
        ExchangeClient::new(Chain::Testnet)?.submit(action, Context::new(nonce), signer, sign)?;
    println!("Exchange acknowledged: {response}");
    Ok(())
}

fn main() -> Result<(), Error> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let info = InfoClient::new("https://api.hyperliquid-testnet.xyz/info")?;
    match args.as_slice() {
        [cmd, signer, venue, id, keywords] if cmd == "register" => {
            let venue = Venue::new(venue)?;
            let templates = info.templates()?;
            let template = require(&templates, id)?;
            if template.role.kind() != RoleKind::StandaloneOutcome { return Err("select a standalone outcome template".into()); }
            let values: BTreeMap<String, String> = serde_json::from_str(keywords)?;
            assert_instance(template, &values, &outcome_hip4_core::ValidateOptions::default())?;
            let description = instance_description(&values);
            let name = format!("template:{id}");
            let before: HashSet<_> = info.outcome_meta()?.outcomes.into_iter().map(|o| o.outcome).collect();
            let action = OutcomeDeploy::register_standalone_outcome(venue.clone(), id, values, fee_scale("0")?)?;
            submit(&action, signer.parse()?)?;
            for _ in 0..5 {
                let snapshot = info.outcome_meta()?;
                let matches: Vec<_> = snapshot.outcomes.iter().filter(|o| !before.contains(&o.outcome) &&
                    o.venue.as_deref() == Some(venue.as_str()) && o.name == name && o.description == description).collect();
                match matches.as_slice() {
                    [outcome] => { println!("Matching new outcome ID: {}", outcome.outcome); return Ok(()); }
                    [] => std::thread::sleep(Duration::from_secs(1)),
                    _ => return Err("multiple matching new outcomes; inspect the venue manually".into()),
                }
            }
            Err("registration acknowledged, ID not visible yet; inspect outcomeMeta before retrying".into())
        }
        [cmd, signer, venue, id, fraction] if cmd == "settle" => {
            let id = id.parse()?;
            let snapshot = info.outcome_meta()?;
            let outcome = snapshot.outcome(id).ok_or("outcome is not live")?;
            if outcome.venue.as_deref() != Some(venue) || snapshot.questions.iter().any(|q| q.all_outcomes().contains(&id)) {
                return Err("select a standalone outcome belonging to this venue".into());
            }
            let live = SettleableOutcome { outcome: id, name: outcome.name.clone(), description: outcome.description.clone(),
                side_names: outcome.side_specs.iter().map(|s| s.name.clone()).collect() };
            submit(&OutcomeDeploy::settle_outcome(Venue::new(venue)?, &live, settle_fraction(fraction)?)?, signer.parse()?)
        }
        _ => Err("usage: deployer register SIGNER VENUE TEMPLATE KEYWORDS_JSON | settle SIGNER VENUE OUTCOME_ID FIRST_SIDE_FRACTION".into()),
    }
}
