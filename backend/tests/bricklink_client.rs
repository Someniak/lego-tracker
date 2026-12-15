//! End-to-end test of the BrickLink client against a **fake upstream**.
//!
//! The unit tests in `src/bricklink.rs` pin the signature itself. This file
//! proves the rest of the path: that the signed request actually reaches a server
//! with the right URL, that the response envelope is parsed, that the subset
//! rules produce the right piece count, and that the SQLite cache prevents a
//! second request.
//!
//! The fake server also *checks the signature it receives*, using an independent
//! implementation (a second HMAC over the reconstructed base string). A client
//! that signs wrongly fails here even though it would look fine locally.
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use base64::Engine as _;
use hmac::{Hmac, Mac};
use sha1::Sha1;

use lego_tracker::integrations::bricklink_api::BrickLink;

/// One canned upstream response, plus the request it was asked for.
struct FakeBrickLink {
    base_url: String,
    requests: Arc<AtomicUsize>,
    /// The signature the client sent, for the assertions.
    seen_signature: Arc<std::sync::Mutex<Option<String>>>,
    /// Whether the fake verified the signature independently: `Some("VALID")`,
    /// or `Some("INVALID (...)")` carrying both signatures so a failure is
    /// diagnosable.
    signature_valid: Arc<std::sync::Mutex<Option<String>>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for FakeBrickLink {
    fn drop(&mut self) {
        // The listener thread blocks on accept; the test's runtime teardown
        // closes the socket. Nothing to join, but keep the handle owned.
        self.handle.take();
    }
}

/// Recompute the OAuth signature from what arrived, independently of the client.
/// Returns `None` if the header is not shaped like an OAuth header.
fn verify_signature(method: &str, url: &str, header: &str, signing_key: &str) -> Option<String> {
    let params = header.strip_prefix("OAuth ")?;
    let mut collected = BTreeMap::new();
    for pair in params.split(',') {
        let (k, v) = pair.trim().split_once('=')?;
        collected.insert(k.trim().to_string(), v.trim().trim_matches('"').to_string());
    }
    let sent = collected.remove("oauth_signature")?;
    // The client percent-encodes the signature in the header, as OAuth 1.0a
    // requires; base64 uses `/`, `+` and `=`, so decode before comparing.
    let sent = dec(&sent)?;

    let normalized = collected
        .iter()
        .map(|(k, v)| format!("{}={}", enc(k), enc(v)))
        .collect::<Vec<_>>()
        .join("&");
    let base = format!("{}&{}&{}", method, enc(url), enc(&normalized));

    let mut mac = <Hmac<Sha1> as Mac>::new_from_slice(signing_key.as_bytes()).ok()?;
    mac.update(base.as_bytes());
    let expected = base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes());

    Some(if expected == sent {
        "VALID".to_string()
    } else {
        format!("INVALID (sent {sent}, expected {expected})")
    })
}

/// RFC 3986 percent-encoding, reimplemented here so the test does not share code
/// with the thing it is checking.
fn enc(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(*byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Decode `%XX` escapes. Returns `None` on a malformed escape.
fn dec(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = value.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Start a fake BrickLink. `routes` maps a path to the JSON body to answer.
fn start_fake(routes: Vec<(&'static str, serde_json::Value)>) -> FakeBrickLink {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(AtomicUsize::new(0));
    let seen = Arc::new(std::sync::Mutex::new(None));
    let valid = Arc::new(std::sync::Mutex::new(None));

    let r = requests.clone();
    let s = seen.clone();
    let v = valid.clone();
    let handle = std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));

            // Request line + headers.
            let mut request_line = String::new();
            if reader.read_line(&mut request_line).is_err() {
                continue;
            }
            let mut headers = Vec::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                if line == "\r\n" {
                    break;
                }
                headers.push(line.trim_end().to_string());
            }

            r.fetch_add(1, Ordering::SeqCst);

            let path = request_line
                .split_whitespace()
                .nth(1)
                .unwrap_or("/")
                .to_string();
            let auth = headers
                .iter()
                .find(|h| h.to_ascii_lowercase().starts_with("authorization:"))
                .map(|h| h["authorization:".len()..].trim().to_string());

            // Verify the signature against the URL the client actually used.
            let url = format!("http://127.0.0.1:{port}{path}");
            if let Some(auth) = &auth {
                *s.lock().unwrap() = auth.clone().into();
                *v.lock().unwrap() = verify_signature("GET", &url, auth, "cs&ts");
            }

            let body = routes
                .iter()
                .find(|(p, _)| *p == path)
                .map(|(_, b)| b.to_string())
                .unwrap_or_else(|| {
                    serde_json::json!({
                        "meta": {"code": 404, "message": "INVALID_URI"},
                        "data": null
                    })
                    .to_string()
                });

            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });

    FakeBrickLink {
        base_url: format!("http://127.0.0.1:{port}"),
        requests,
        seen_signature: seen,
        signature_valid: valid,
        handle: Some(handle),
    }
}

fn item_payload() -> serde_json::Value {
    serde_json::json!({
        "meta": {"code": 200, "message": "OK"},
        "data": {
            "no": "10305",
            "name": "Lion Knights' Castle",
            "type": "SET",
            "year_released": 2022,
            "category_id": 65,
            "category_name": "Castle"
        }
    })
}

fn subsets_payload() -> serde_json::Value {
    serde_json::json!({
        "meta": {"code": 200, "message": "OK"},
        "data": [
            {"item_type": "PART",   "item_no": "3001", "item_name": "Brick 2x4", "color_name": "Red",  "quantity": 100, "is_counterpart": false, "is_alternate": false},
            {"item_type": "PART",   "item_no": "3003", "item_name": "Brick 2x2", "color_name": "Blue", "quantity": 250, "is_counterpart": false, "is_alternate": false},
            {"item_type": "MINIFIG","item_no": "cas001","item_name": "Knight",   "color_name": "",     "quantity": 22,  "is_counterpart": false, "is_alternate": false},
            {"item_type": "PART",   "item_no": "3001", "item_name": "Brick 2x4", "color_name": "Red",  "quantity": 40,  "is_counterpart": true,  "is_alternate": false},
            {"item_type": "PART",   "item_no": "3003", "item_name": "Brick 2x2", "color_name": "Blue", "quantity": 15,  "is_counterpart": false, "is_alternate": true}
        ]
    })
}

/// A client aimed at `base_url`, with throwaway credentials.
///
/// Credentials are passed in rather than read from the environment: `cargo test`
/// runs these tests in parallel threads in one process, so `set_var` is a data
/// race that would let one test's host leak into another's client.
fn client_for(base_url: &str) -> BrickLink {
    BrickLink::new("ck", "cs", "tv", "ts", base_url)
}

async fn temp_pool() -> (sqlx::SqlitePool, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("tempdir");
    let url = format!("sqlite://{}", dir.path().join("bl.db").display());
    let opts: sqlx::sqlite::SqliteConnectOptions = url.parse().expect("opts");
    let pool = sqlx::SqlitePool::connect_with(opts.create_if_missing(true))
        .await
        .expect("pool");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrate");
    (pool, dir)
}

#[tokio::test]
async fn fetches_a_set_through_a_signed_request_and_parses_the_subset_rules() {
    let fake = start_fake(vec![
        ("/items/SET/10305", item_payload()),
        ("/items/SET/10305/subsets", subsets_payload()),
    ]);
    let client = client_for(&fake.base_url);
    let (pool, _dir) = temp_pool().await;

    let info = client
        .fetch_set(&pool, "10305", true)
        .await
        .expect("lookup should succeed against the fake");

    assert_eq!(info.name, "Lion Knights' Castle");
    assert_eq!(info.category_name, "Castle");
    assert_eq!(info.year_released, Some(2022));
    // 100 + 250 primary parts; the counterpart (40) and alternate (15) are spares.
    assert_eq!(info.piece_count, 350);
    assert_eq!(info.minifig_count, 22);
    assert_eq!(info.distinct_parts, 3, "two part lines + one minifig line");

    assert_eq!(
        fake.requests.load(Ordering::SeqCst),
        2,
        "one call per resource"
    );
    assert_eq!(
        fake.signature_valid.lock().unwrap().as_deref(),
        Some("VALID"),
        "upstream must accept the signature we sent"
    );
    let header = fake
        .seen_signature
        .lock()
        .unwrap()
        .clone()
        .unwrap_or_default();
    assert!(header.contains("oauth_signature_method=\"HMAC-SHA1\""));
}

#[tokio::test]
async fn a_second_lookup_is_served_from_the_cache_without_a_request() {
    let fake = start_fake(vec![
        ("/items/SET/10305", item_payload()),
        ("/items/SET/10305/subsets", subsets_payload()),
    ]);
    let client = client_for(&fake.base_url);
    let (pool, _dir) = temp_pool().await;

    client.fetch_set(&pool, "10305", true).await.expect("first");
    assert_eq!(fake.requests.load(Ordering::SeqCst), 2);

    // Same lookup again, cache allowed: no further upstream traffic. This is the
    // whole point of caching — BrickLink rate-limits per day.
    let info = client
        .fetch_set(&pool, "10305", false)
        .await
        .expect("second");
    assert_eq!(info.piece_count, 350);
    assert!(
        info.from_cache,
        "a cache-served answer must say so, or the UI cannot badge it"
    );
    assert_eq!(
        fake.requests.load(Ordering::SeqCst),
        2,
        "the cache must prevent a second pair of requests"
    );

    // `force` is the "refresh" button: it does go back to the source.
    let refreshed = client
        .fetch_set(&pool, "10305", true)
        .await
        .expect("refresh");
    assert!(!refreshed.from_cache, "a forced lookup is not from cache");
    assert_eq!(fake.requests.load(Ordering::SeqCst), 4);
}

#[tokio::test]
async fn an_upstream_error_is_reported_with_its_own_code() {
    let fake = start_fake(vec![]); // every path answers INVALID_URI
    let client = client_for(&fake.base_url);
    let (pool, _dir) = temp_pool().await;

    let err = client.fetch_set(&pool, "10305", true).await.unwrap_err();
    assert_eq!(err.code(), "bricklink_invalid_uri");
    // The message must be advice, not the raw upstream token.
    assert!(err.message().contains("does not know that lookup"));
}

#[tokio::test]
async fn an_unreadable_payload_is_an_error_not_a_partial_set() {
    // `data` is a string where the client expects an object: a shape change.
    let fake = start_fake(vec![(
        "/items/SET/10305",
        serde_json::json!({"meta": {"code": 200}, "data": "not-an-object"}),
    )]);
    let client = client_for(&fake.base_url);
    let (pool, _dir) = temp_pool().await;

    let err = client.fetch_set(&pool, "10305", true).await.unwrap_err();
    // Whatever the exact code, it must not be a silent success.
    assert!(
        err.code().starts_with("bricklink") || err.code() == "internal",
        "unexpected code: {}",
        err.code()
    );
}
