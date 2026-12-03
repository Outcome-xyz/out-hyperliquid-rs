//! Parity against **`@outcome.xyz/hip4` `1.4.0`**: trading actions, their hashes and digests,
//! and the outcome price text.
//!
//! `tests/parity/hip4/vectors/*.json` are generated offline by `tests/parity/hip4/generate.mjs`,
//! which drives hip4's own adapter and approval helpers and records what hip4 would post. For
//! every vector this test builds the action from the core's input, checks it writes hip4's
//! JSON key for key, reads that JSON back through the strict reader and hashes it. The
//! signatures are checked in `outcome-hip4-signer`'s `tests/parity_hip4.rs`.
//!
//! The Python SDK vectors use other nonces, so their hashes are never compared with these;
//! the two sets agree when the core reproduces both. Where both sets hold the same input,
//! `both_references_emit_the_same_action_json` checks that the two references built the
//! same action.
//!
//! Regenerate with `just vectors-hip4-update`; `just vectors-hip4` fails on drift.

mod common;

use common::{any_order, b256, build_l1, build_user_signed, chain, label, str_of, u64_of};
use outcome_hip4_signing::{Context, agent_digest, connection_id};
use outcome_hip4_trading::{AgentAction, format_outcome_price, strip_zeros};
use serde_json::Value;

/// What the generator printed. A file that silently lost vectors fails here.
const L1_COUNT: usize = 42;
const USER_SIGNED_COUNT: usize = 12;
const PRICE_COUNT: usize = 53;
const STRIP_COUNT: usize = 13;

/// Inputs both reference sets hold: 16 agent actions and 4 approvals, on both networks.
const SHARED_L1: usize = 32;
const SHARED_USER_SIGNED: usize = 8;

fn l1_file() -> Value {
    serde_json::from_str(include_str!("parity/hip4/vectors/l1-actions.json")).unwrap()
}

fn user_signed_file() -> Value {
    serde_json::from_str(include_str!("parity/hip4/vectors/user-signed.json")).unwrap()
}

fn price_file() -> Value {
    serde_json::from_str(include_str!("parity/hip4/vectors/price-format.json")).unwrap()
}

fn python_file() -> Value {
    serde_json::from_str(include_str!("parity/trading-vectors.json")).unwrap()
}

fn array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key]
        .as_array()
        .unwrap_or_else(|| panic!("{key} is an array"))
}

#[test]
fn hip4_headers_name_the_pinned_versions() {
    let python = python_file();
    for file in [l1_file(), user_signed_file(), price_file()] {
        assert_eq!(file["sdk"], "1.4.0");
        assert_eq!(file["viem"], "2.48.1");
        // The same throwaway keys as the Python vectors.
        assert_eq!(file["keys"], python["keys"]);
    }
}

#[test]
fn hip4_l1_vectors_match() {
    let file = l1_file();
    for vector in array(&file, "vectors") {
        let name = label(vector);
        let chain = chain(vector);
        assert_eq!(vector["signedBy"], "agent", "{name}");
        assert!(vector["vaultAddress"].is_null(), "{name}: no vault");
        // `preserve_order`: hip4's key order survives the round trip.
        let reference = serde_json::to_string(&vector["action"]).unwrap();

        let built = build_l1(&vector["coreInput"]);
        assert_eq!(built.to_json().unwrap(), reference, "{name}: built JSON");

        let parsed =
            AgentAction::from_json(&reference).unwrap_or_else(|e| panic!("{name}: from_json: {e}"));
        assert_eq!(parsed, built, "{name}: parsed equals built");

        let hash = connection_id(&parsed, Context::new(u64_of(vector, "nonce"))).unwrap();
        assert_eq!(hash, b256(vector, "actionHash"), "{name}: action hash");
        assert_eq!(
            agent_digest(chain, hash),
            b256(vector, "agentDigest"),
            "{name}: agent digest"
        );
    }
}

#[test]
fn hip4_user_signed_vectors_match() {
    let file = user_signed_file();
    for vector in array(&file, "vectors") {
        let name = label(vector);
        assert_eq!(vector["signedBy"], "user", "{name}");
        let request = &vector["request"];
        // The top-level copies are what hip4 posted.
        assert_eq!(vector["action"], request["action"], "{name}: action");
        assert_eq!(
            vector["signature"], request["signature"],
            "{name}: signature"
        );
        assert_eq!(
            request["nonce"], vector["coreInput"]["nonce"],
            "{name}: request nonce"
        );
        // The signature hip4 posted is the wallet's hex signature split, byte for byte.
        let sig = &vector["signature"];
        let joined = format!(
            "0x{}{}{:02x}",
            &str_of(sig, "r")[2..],
            &str_of(sig, "s")[2..],
            u64_of(sig, "v")
        );
        assert_eq!(joined, str_of(vector, "signatureHex"), "{name}: split");

        let (json, digest) = build_user_signed(&vector["coreInput"], chain(vector));
        assert_eq!(
            json,
            serde_json::to_string(&vector["action"]).unwrap(),
            "{name}: built JSON"
        );
        assert_eq!(digest, b256(vector, "digest"), "{name}: digest");
    }
}

#[test]
fn hip4_price_text_matches() {
    let file = price_file();
    for case in array(&file, "vectors") {
        let price = str_of(case, "price");
        assert_eq!(
            format_outcome_price(price).unwrap(),
            str_of(case, "formatted"),
            "formatOutcomePrice({price:?})"
        );
    }
    for case in array(&file, "stripZeros") {
        let input = str_of(case, "input");
        assert_eq!(
            strip_zeros(input),
            str_of(case, "output"),
            "stripZeros({input:?})"
        );
    }
}

#[test]
fn hip4_vector_counts() {
    assert_eq!(array(&l1_file(), "vectors").len(), L1_COUNT);
    assert_eq!(
        array(&user_signed_file(), "vectors").len(),
        USER_SIGNED_COUNT
    );
    let prices = price_file();
    assert_eq!(array(&prices, "vectors").len(), PRICE_COUNT);
    assert_eq!(array(&prices, "stripZeros").len(), STRIP_COUNT);
}

/// Every case the hip4 set is meant to hold is there, on both networks.
#[test]
fn hip4_vector_set_covers_every_case() {
    let file = l1_file();
    let l1 = array(&file, "vectors");
    let has = |pred: &dyn Fn(&Value) -> bool| {
        [true, false].iter().all(|&mainnet| {
            l1.iter()
                .any(|x| x["isMainnet"].as_bool() == Some(mainnet) && pred(x))
        })
    };
    let action = |pred: &'static dyn Fn(&Value) -> bool| move |x: &Value| pred(&x["action"]);

    for tif in ["Gtc", "Alo", "Ioc", "FrontendMarket"] {
        assert!(
            has(&|x: &Value| any_order(&x["action"], |o| o["t"]["limit"]["tif"] == tif)),
            "{tif}"
        );
    }
    assert!(
        has(&action(
            &|a| a["type"] == "order" && a.get("builder").is_none()
        )),
        "no builder"
    );
    for subs in [1, 5] {
        assert!(
            has(&|x: &Value| x["action"]["builder"]["s"]
                .as_array()
                .is_some_and(|s| s.len() == subs)),
            "{subs} sub-builders"
        );
    }
    assert!(
        has(&action(
            &|a| a["builder"].is_object() && a["builder"].get("s").is_none()
        )),
        "builder without sub-builders"
    );
    assert!(
        has(&action(&|a| a["builder"]["f"] == 1000)),
        "the largest builder fee"
    );
    assert!(
        has(&action(
            &|a| a["type"] == "order" && a["orders"].as_array().unwrap().len() == 2
        )),
        "two-order batch"
    );
    assert!(
        has(&|x: &Value| x["input"]["params"]["skipMinNotionalCheck"] == true),
        "an order under $1"
    );
    let big = 1_u64 << 32;
    assert!(
        has(&|x: &Value| x["action"]["type"] == "cancel"
            && array(&x["action"], "cancels")
                .iter()
                .any(|c| c["o"].as_u64().unwrap() > big)),
        "cancel oid above 2^32"
    );
    assert!(
        has(&|x: &Value| x["action"]["type"] == "modify"
            && x["action"]["oid"].as_u64().unwrap() > big),
        "modify oid above 2^32"
    );
    for kind in ["setReferrer", "agentSetAbstraction"] {
        assert!(has(&|x: &Value| x["action"]["type"] == kind), "{kind}");
    }

    let file = user_signed_file();
    let user = array(&file, "vectors");
    for kind in ["approveAgent", "approveBuilderFee"] {
        for (mainnet, chain_id) in [(true, "0xa4b1"), (false, "0x66eee")] {
            assert!(
                user.iter()
                    .any(|x| x["isMainnet"].as_bool() == Some(mainnet)
                        && x["action"]["type"] == kind
                        && x["action"]["signatureChainId"] == chain_id),
                "{kind} {chain_id}"
            );
        }
    }

    // Prices at both edges, and half-way ties below and above 1.
    let prices = price_file();
    let formatted = |price: &str| {
        array(&prices, "vectors")
            .iter()
            .find(|c| c["price"] == price)
            .map_or_else(
                || panic!("no price case {price}"),
                |c| str_of(c, "formatted").to_owned(),
            )
    };
    for (price, want) in [
        ("0.000004", "0"),
        ("0.000005", "0.00001"),
        ("0.999995", "1"),
        ("0.999996", "1"),
        ("0.123455", "0.12346"),
        ("1.23455", "1.2346"),
        ("99999.5", "100000"),
    ] {
        assert_eq!(formatted(price), want, "{price}");
    }
}

/// Where the Python SDK set and the hip4 set hold the same input on the same network, the
/// two references built the same action, key order included.
#[test]
fn both_references_emit_the_same_action_json() {
    let python = python_file();
    let l1 = l1_file();
    let user_signed = user_signed_file();
    for (python_vectors, hip4_vectors, expected) in [
        (array(&python, "l1"), array(&l1, "vectors"), SHARED_L1),
        (
            array(&python, "userSigned"),
            array(&user_signed, "vectors"),
            SHARED_USER_SIGNED,
        ),
    ] {
        let mut pairs = 0;
        for p in python_vectors {
            for h in hip4_vectors {
                if p["coreInput"] == h["coreInput"] && p["isMainnet"] == h["isMainnet"] {
                    pairs += 1;
                    assert_eq!(
                        serde_json::to_string(&p["action"]).unwrap(),
                        serde_json::to_string(&h["action"]).unwrap(),
                        "{} / {}",
                        label(p),
                        label(h)
                    );
                }
            }
        }
        assert_eq!(pairs, expected, "inputs both references hold");
    }
}
