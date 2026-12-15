//! BrickLink OAuth and envelope internal tests.
use std::collections::BTreeMap;

use lego_tracker::integrations::bricklink::keyed::BrickLink;
use lego_tracker::integrations::bricklink::keyed::oauth::{enc, nonce};
use lego_tracker::integrations::bricklink::keyed::parse::{
    SetItem, SetSubset, build_set_info, describe_upstream, parse_envelope, validate_set_number,
};

const BASE_URL: &str = "https://api.bricklink.com/api/store/v1";

fn client() -> BrickLink {
    BrickLink::new("ck", "cs", "tv", "ts", BASE_URL)
}

#[test]
fn percent_encoding_follows_rfc3986_unreserved() {
    assert_eq!(enc("abc-._~123"), "abc-._~123");
    assert_eq!(enc("a b"), "a%20b");
    assert_eq!(enc("a/b"), "a%2Fb");
    assert_eq!(enc("a+b"), "a%2Bb");
    assert_eq!(enc("100%"), "100%25");
    assert_eq!(enc("€"), "%E2%82%AC");
}

#[test]
fn debug_never_prints_secrets() {
    let rendered = format!("{:?}", client());
    assert!(
        !rendered.contains("cs"),
        "consumer secret leaked: {rendered}"
    );
    assert!(!rendered.contains("ts"), "token secret leaked: {rendered}");
    assert!(rendered.contains("configured"));
}

/// The publisher's own worked example for OAuth 1.0a (the "photos.example.net"
/// vector), with a signature computed independently in Python. This is the
/// check that actually proves the signer: it does not reuse `sign()`, so a
/// mistake shared between the implementation and the test cannot hide.
#[test]
fn matches_the_published_oauth_vector() {
    let c = BrickLink::new(
        "dpf43f3p2l4k3l03",
        "kd94hf93k423kf44",
        "nnch734d00sl2jdk",
        "pfkkdhi9sl3r4s00",
        "http://photos.example.net",
    );
    let params: BTreeMap<String, String> = [
        ("file", "vacation.jpg"),
        ("size", "original"),
        ("oauth_consumer_key", "dpf43f3p2l4k3l03"),
        ("oauth_token", "nnch734d00sl2jdk"),
        ("oauth_signature_method", "HMAC-SHA1"),
        ("oauth_timestamp", "137131202"),
        ("oauth_nonce", "kllo9940pd9333jh"),
        ("oauth_version", "1.0"),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();

    let signature = c.sign("GET", "http://photos.example.net/photos", &params);
    assert_eq!(
        signature, "kDZ/QyRRqthBY5Oo04eJkCmuuIk=",
        "signer disagrees with the published OAuth vector"
    );
}

#[test]
fn authorization_header_has_every_required_parameter() {
    let header = client().authorization_header(
        "GET",
        "https://api.bricklink.com/api/store/v1/items/SET/10305",
        &BTreeMap::new(),
    );
    assert!(header.starts_with("OAuth "));
    for key in [
        "oauth_consumer_key",
        "oauth_token",
        "oauth_nonce",
        "oauth_timestamp",
        "oauth_signature_method",
        "oauth_version",
        "oauth_signature",
    ] {
        assert!(header.contains(key), "missing {key} in {header}");
    }
    assert!(header.contains("oauth_signature_method=\"HMAC-SHA1\""));
}

#[test]
fn nonce_is_random_per_request() {
    assert_ne!(nonce(), nonce());
    assert_ne!(nonce(), nonce());
    assert_eq!(nonce().len(), 32, "16 random bytes as hex");
}

#[test]
fn timestamp_is_real_unix_time() {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        .to_string();
    let params = client().oauth_params(&BTreeMap::new());
    let stamp: u64 = params["oauth_timestamp"].parse().expect("numeric");
    assert!(
        stamp.abs_diff(now.parse::<u64>().unwrap()) < 5,
        "timestamp must be the real clock, not a counter"
    );
}

#[test]
fn set_number_validation_rejects_junk() {
    assert!(validate_set_number("10305").is_ok());
    assert!(validate_set_number("75192-1").is_ok());
    assert!(validate_set_number("").is_err());
    assert!(validate_set_number("../../etc").is_err());
    assert!(validate_set_number("10305/../x").is_err());
    assert!(validate_set_number(&"9".repeat(25)).is_err());
}

#[test]
fn unconfigured_client_reports_itself() {
    let c = BrickLink::new("", "", "", "", BASE_URL);
    assert!(!c.is_configured());
    assert!(client().is_configured());
}

fn subset(kind: &str, qty: i64, counterpart: bool, alternate: bool) -> SetSubset {
    SetSubset {
        item_type: kind.into(),
        item_no: "3001".into(),
        item_name: "Brick 2x4".into(),
        color_name: "Red".into(),
        quantity: qty,
        is_counterpart: counterpart,
        is_alternate: alternate,
    }
}

#[test]
fn piece_count_sums_parts_only_and_skips_spares() {
    let item = SetItem {
        no: "10305".into(),
        name: "Lion Knights' Castle".into(),
        year_released: Some(2022),
        category_id: 65,
        category_name: "Castle".into(),
    };
    let info = build_set_info(
        "10305",
        item,
        vec![
            subset("PART", 500, false, false),
            subset("PART", 200, false, false),
            // A minifig counts as a minifig, not as pieces.
            subset("MINIFIG", 22, false, false),
            // Spares/alternates must not inflate the total.
            subset("PART", 999, true, false),
            subset("PART", 888, false, true),
            // A box or instructions book is not a piece.
            subset("BOOK", 5, false, false),
        ],
    );
    assert_eq!(info.piece_count, 700, "only primary PART rows count");
    assert_eq!(info.minifig_count, 22);
    assert_eq!(info.distinct_parts, 3, "two parts + one minifig row");
}

#[test]
fn envelope_errors_are_surfaced_not_swallowed() {
    let body = serde_json::json!({
        "meta": {"code": 401, "message": "BAD_OAUTH_REQUEST"},
        "data": null
    });
    let err = parse_envelope(&body).unwrap_err();
    // Same code the HTTP-status path produces, so a client can switch on one
    // value regardless of how the rejection was framed.
    assert_eq!(err.code(), "bricklink_bad_oauth_request");
    assert_eq!(err.status(), axum::http::StatusCode::BAD_GATEWAY);
    assert!(err.message().contains("credentials"));

    let ok = serde_json::json!({"meta": {"code": 200}, "data": {"no": "10305"}});
    assert_eq!(parse_envelope(&ok).unwrap()["no"], "10305");
}

#[test]
fn rate_limit_gets_actionable_advice() {
    assert!(describe_upstream("TOO_MANY_REQUESTS_RATE_LIMIT").contains("limit"));
    assert!(describe_upstream("RESOURCE_NOT_FOUND").contains("no such set"));
}
