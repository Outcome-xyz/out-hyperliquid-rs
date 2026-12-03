//! The trading actions in wire form: JSON key order, the builder rules and the `MessagePack`
//! bytes the exchange hashes.

use alloy_primitives::{Address, address};
use outcome_hip4_signing::encode;
use outcome_hip4_trading::{
    Abstraction, AgentSetAbstraction, AssetId, Builder, Cancel, CancelAction, Cloid, Error,
    MAX_SUB_BUILDERS, ModifyAction, Order, OrderAction, SUB_BUILDER_SHARE_TOTAL, SetReferrer,
    SubBuilder, Tif, WirePrice, WireSize, asset_id,
};
use serde::Serialize;

/// Checksummed on purpose: the wire must carry it lowercase.
const BUILDER: Address = address!("AB5DBC057628bc18523c4CdFc0e1E2eBDbEcB704");
const SUB_ONE: Address = address!("1563915e194D8CfBA1943570603F7606A3115508");
const SUB_TWO: Address = address!("00000000000000000000000000000000000000aA");
const CLOID: &str = "0x0123456789abcdef0123456789abcdef";
/// Above 2^32, as real order ids are.
const BIG_OID: u64 = 5_000_000_123;

fn json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap()
}

fn price(s: &str) -> WirePrice {
    WirePrice::parse(s).unwrap()
}

fn size(s: &str) -> WireSize {
    WireSize::parse(s).unwrap()
}

fn ioc_buy() -> Order {
    Order::limit(
        asset_id(1480, 0).unwrap(),
        true,
        price("0.2484"),
        size("25"),
        false,
        Tif::Ioc,
        None,
    )
    .unwrap()
}

#[test]
fn order_json_is_wire_order() {
    let a = OrderAction::new(
        vec![ioc_buy()],
        Some(Builder::new(BUILDER, 0, vec![]).unwrap()),
    )
    .unwrap();
    assert_eq!(
        json(&a),
        r#"{"type":"order","orders":[{"a":100014800,"b":true,"p":"0.2484","s":"25","r":false,"t":{"limit":{"tif":"Ioc"}}}],"grouping":"na","builder":{"b":"0xab5dbc057628bc18523c4cdfc0e1e2ebdbecb704","f":0}}"#
    );

    let no_builder = OrderAction::new(vec![ioc_buy()], None).unwrap();
    assert_eq!(
        json(&no_builder),
        r#"{"type":"order","orders":[{"a":100014800,"b":true,"p":"0.2484","s":"25","r":false,"t":{"limit":{"tif":"Ioc"}}}],"grouping":"na"}"#
    );
}

#[test]
fn sub_builders_follow_b_f_s() {
    let builder = Builder::new(
        BUILDER,
        10,
        vec![
            SubBuilder::new(SUB_ONE, 25_000).unwrap(),
            SubBuilder::new(SUB_TWO, 75_000).unwrap(),
        ],
    )
    .unwrap();
    let a = OrderAction::new(vec![ioc_buy()], Some(builder)).unwrap();
    assert!(
        json(&a).ends_with(
            r#""grouping":"na","builder":{"b":"0xab5dbc057628bc18523c4cdfc0e1e2ebdbecb704","f":10,"s":[{"b":"0x1563915e194d8cfba1943570603f7606a3115508","s":25000},{"b":"0x00000000000000000000000000000000000000aa","s":75000}]}}"#
        ),
        "{}",
        json(&a)
    );
}

#[test]
fn frontend_market_and_cloid() {
    let order = Order::limit(
        asset_id(1480, 1).unwrap(),
        false,
        price("0.00001"),
        size("0.5"),
        true,
        Tif::FrontendMarket,
        Some(Cloid::parse(CLOID).unwrap()),
    )
    .unwrap();
    assert_eq!(
        json(&order),
        r#"{"a":100014801,"b":false,"p":"0.00001","s":"0.5","r":true,"t":{"limit":{"tif":"FrontendMarket"}},"c":"0x0123456789abcdef0123456789abcdef"}"#
    );
    for (tif, text) in [
        (Tif::Gtc, "Gtc"),
        (Tif::Alo, "Alo"),
        (Tif::Ioc, "Ioc"),
        (Tif::FrontendMarket, "FrontendMarket"),
    ] {
        let order = Order::limit(
            asset_id(1, 0).unwrap(),
            true,
            price("0.99999"),
            size("1"),
            false,
            tif,
            None,
        )
        .unwrap();
        assert!(
            json(&order).ends_with(&format!(r#""t":{{"limit":{{"tif":"{text}"}}}}}}"#)),
            "{}",
            json(&order)
        );
    }
}

#[test]
fn cloid_rules() {
    assert_eq!(Cloid::parse(CLOID).unwrap().as_str(), CLOID);
    for bad in [
        "0x0123456789ABCDEF0123456789abcdef",
        "0x1234",
        "0123456789abcdef0123456789abcdef00",
        "0x0123456789abcdef0123456789abcdef0",
        "0x0123456789abcdef0123456789abcdeg",
        "0X0123456789abcdef0123456789abcdef",
        "",
    ] {
        assert!(matches!(Cloid::parse(bad), Err(Error::Cloid(_))), "{bad}");
    }
}

#[test]
fn cancel_modify_referrer_abstraction_json() {
    let asset = asset_id(1480, 0).unwrap();
    let cancel = CancelAction::new(vec![Cancel {
        a: asset,
        o: 123_456_789,
    }])
    .unwrap();
    assert_eq!(
        json(&cancel),
        r#"{"type":"cancel","cancels":[{"a":100014800,"o":123456789}]}"#
    );

    let modify = ModifyAction::new(123_456_789, ioc_buy()).unwrap();
    assert_eq!(
        json(&modify),
        r#"{"type":"modify","oid":123456789,"order":{"a":100014800,"b":true,"p":"0.2484","s":"25","r":false,"t":{"limit":{"tif":"Ioc"}}}}"#
    );

    assert_eq!(
        json(&SetReferrer::new("OUTCOME").unwrap()),
        r#"{"type":"setReferrer","code":"OUTCOME"}"#
    );
    assert!(matches!(
        SetReferrer::new(""),
        Err(Error::EmptyReferrerCode)
    ));

    for (mode, text) in [
        (Abstraction::Disabled, "i"),
        (Abstraction::UnifiedAccount, "u"),
        (Abstraction::PortfolioMargin, "p"),
    ] {
        assert_eq!(
            json(&AgentSetAbstraction::new(mode)),
            format!(r#"{{"type":"agentSetAbstraction","abstraction":"{text}"}}"#)
        );
    }

    assert!(matches!(
        CancelAction::new(vec![]),
        Err(Error::EmptyList(_))
    ));
    assert!(matches!(
        OrderAction::new(vec![], None),
        Err(Error::EmptyList(_))
    ));
}

#[test]
fn asset_id_rule() {
    assert_eq!(asset_id(1480, 1).unwrap().get(), 100_014_801);
    assert_eq!(asset_id(0, 0).unwrap().get(), 100_000_000);
    assert_eq!(
        asset_id(u32::MAX, 1).unwrap().get(),
        100_000_000 + u64::from(u32::MAX) * 10 + 1
    );
    assert!(matches!(asset_id(1480, 2), Err(Error::SideIndex(2))));
    assert!(matches!(
        AssetId::try_from(99_999_999),
        Err(Error::AssetId(99_999_999))
    ));
    assert!(matches!(
        AssetId::try_from(100_000_002),
        Err(Error::AssetId(100_000_002))
    ));
    assert!(matches!(AssetId::try_from(14_800), Err(Error::AssetId(_))));
    assert_eq!(AssetId::try_from(100_014_801).unwrap().get(), 100_014_801);

    // The highest id `asset_id` can make is the highest `TryFrom` takes.
    let max = 100_000_000 + u64::from(u32::MAX) * 10 + 1;
    assert_eq!(
        AssetId::try_from(max).unwrap(),
        asset_id(u32::MAX, 1).unwrap()
    );
    assert!(matches!(AssetId::try_from(max + 9), Err(Error::AssetId(_))));
    assert!(matches!(
        AssetId::try_from(u64::MAX - 4),
        Err(Error::AssetId(_))
    ));
}

#[test]
fn builder_rules() {
    // Checksummed input, lowercase output, for the builder and each sub-builder.
    let b = Builder::new(BUILDER, 3, vec![SubBuilder::new(SUB_ONE, 1).unwrap()]).unwrap();
    let text = json(&b);
    assert_eq!(text, text.to_lowercase());

    assert_eq!(
        json(&Builder::new(BUILDER, 7, vec![]).unwrap()),
        r#"{"b":"0xab5dbc057628bc18523c4cdfc0e1e2ebdbecb704","f":7}"#
    );

    let subs = |shares: &[u32]| -> Vec<SubBuilder> {
        shares
            .iter()
            .map(|&s| SubBuilder::new(SUB_ONE, s).unwrap())
            .collect()
    };
    assert_eq!(MAX_SUB_BUILDERS, 5);
    assert_eq!(SUB_BUILDER_SHARE_TOTAL, 100_000);
    assert!(matches!(
        Builder::new(BUILDER, 0, subs(&[1; 6])),
        Err(Error::SubBuilders(_))
    ));
    assert!(Builder::new(BUILDER, 0, subs(&[1; 5])).is_ok());
    assert!(matches!(
        SubBuilder::new(SUB_ONE, 0),
        Err(Error::SubBuilders(_))
    ));
    assert!(matches!(
        Builder::new(BUILDER, 0, subs(&[50_000, 50_001])),
        Err(Error::SubBuilders(_))
    ));
    assert!(Builder::new(BUILDER, 0, subs(&[50_000, 50_000])).is_ok());
    assert!(Builder::new(BUILDER, 0, subs(&[20_000; 5])).is_ok());
    // Shares that would overflow a u32 sum are refused, not a panic.
    assert!(matches!(
        Builder::new(BUILDER, 0, subs(&[u32::MAX; 5])),
        Err(Error::SubBuilders(_))
    ));
    assert!(matches!(
        Builder::new(BUILDER, 0, subs(&[u32::MAX, 1])),
        Err(Error::SubBuilders(_))
    ));
}

#[test]
fn order_refuses_zero_price() {
    assert!(matches!(WirePrice::parse("0"), Err(Error::Price { .. })));
}

#[test]
fn order_refuses_price_not_in_outcome_form() {
    // Valid wire decimals that `format_outcome_price` would print differently: more than
    // five significant digits at 1 or above.
    for p in ["1.23456", "123456", "10.00001"] {
        let refused = Order::limit(
            asset_id(1480, 0).unwrap(),
            true,
            price(p),
            size("1"),
            false,
            Tif::Gtc,
            None,
        );
        assert!(matches!(refused, Err(Error::Price { .. })), "{p}");
    }
    for p in ["0.5", "0.00001", "0.99999", "1", "1.2346", "12345"] {
        assert!(
            Order::limit(
                asset_id(1480, 0).unwrap(),
                true,
                price(p),
                size("1"),
                false,
                Tif::Gtc,
                None,
            )
            .is_ok(),
            "{p}"
        );
    }

    // An order put together field by field is checked when it goes into an action.
    let mut order = ioc_buy();
    order.p = price("1.23456");
    assert!(matches!(
        OrderAction::new(vec![order.clone()], None),
        Err(Error::Price { .. })
    ));
    assert!(matches!(
        ModifyAction::new(1, order),
        Err(Error::Price { .. })
    ));
}

/// `MessagePack` decoded back to JSON must be the JSON text: same keys, same order, no
/// `nil` for an absent optional field.
fn assert_msgpack_is_json<T: Serialize>(action: &T) {
    let bytes = encode(action).unwrap();
    let decoded: serde_json::Value = rmp_serde::from_slice(&bytes).unwrap();
    assert_eq!(serde_json::to_string(&decoded).unwrap(), json(action));
}

#[test]
fn msgpack_matches_json_order() {
    let order = Order::limit(
        asset_id(1480, 1).unwrap(),
        false,
        price("0.2484"),
        size("25"),
        true,
        Tif::Alo,
        Some(Cloid::parse(CLOID).unwrap()),
    )
    .unwrap();
    let builder = Builder::new(
        BUILDER,
        10,
        vec![
            SubBuilder::new(SUB_ONE, 25_000).unwrap(),
            SubBuilder::new(SUB_TWO, 75_000).unwrap(),
        ],
    )
    .unwrap();
    assert_msgpack_is_json(&OrderAction::new(vec![order.clone()], Some(builder)).unwrap());
    assert_msgpack_is_json(
        &OrderAction::new(
            vec![ioc_buy()],
            Some(Builder::new(BUILDER, 0, vec![]).unwrap()),
        )
        .unwrap(),
    );
    assert_msgpack_is_json(&OrderAction::new(vec![ioc_buy()], None).unwrap());
    assert_msgpack_is_json(
        &CancelAction::new(vec![Cancel {
            a: asset_id(1480, 0).unwrap(),
            o: BIG_OID,
        }])
        .unwrap(),
    );
    assert_msgpack_is_json(&ModifyAction::new(BIG_OID, order).unwrap());
    assert_msgpack_is_json(&SetReferrer::new("OUTCOME").unwrap());
    assert_msgpack_is_json(&AgentSetAbstraction::new(Abstraction::UnifiedAccount));

    // The enum-like values are plain msgpack strings: fixstr header then the text.
    let bytes = encode(&AgentSetAbstraction::new(Abstraction::UnifiedAccount)).unwrap();
    assert!(bytes.ends_with(&[
        0xab, b'a', b'b', b's', b't', b'r', b'a', b'c', b't', b'i', b'o', b'n', 0xa1, b'u'
    ]));
    let bytes = encode(&ioc_buy()).unwrap();
    assert!(bytes.ends_with(&[0xa3, b't', b'i', b'f', 0xa3, b'I', b'o', b'c']));
}

#[test]
fn integers_take_the_smallest_msgpack_width() {
    // An order id above 2^32 is a uint64 (0xcf); one below is a uint32 (0xce).
    let big = encode(
        &CancelAction::new(vec![Cancel {
            a: asset_id(1480, 0).unwrap(),
            o: BIG_OID,
        }])
        .unwrap(),
    )
    .unwrap();
    let mut tail = vec![0xa1, b'o', 0xcf];
    tail.extend_from_slice(&BIG_OID.to_be_bytes());
    assert!(big.ends_with(&tail), "{big:02x?}");

    let small = encode(
        &CancelAction::new(vec![Cancel {
            a: asset_id(1480, 0).unwrap(),
            o: 123_456_789,
        }])
        .unwrap(),
    )
    .unwrap();
    let mut tail = vec![0xa1, b'o', 0xce];
    tail.extend_from_slice(&123_456_789_u32.to_be_bytes());
    assert!(small.ends_with(&tail), "{small:02x?}");

    // Builder fee 10 is a positive fixint.
    let fee = encode(&Builder::new(BUILDER, 10, vec![]).unwrap()).unwrap();
    assert!(fee.ends_with(&[0xa1, b'f', 0x0a]), "{fee:02x?}");
}
