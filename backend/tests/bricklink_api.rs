//! BrickLink's keyed price-guide client: signed requests and price parsing.
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use hmac::{Hmac, Mac};
use sha1::Sha1;

use lego_tracker::integrations::Provider;
use lego_tracker::integrations::bricklink::BrickLinkApi;

struct FakeBrickLink {
    base_url: String,
    requests: Arc<AtomicUsize>,
    signatures: Arc<Mutex<Vec<String>>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for FakeBrickLink {
    fn drop(&mut self) {
        self.handle.take();
    }
}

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

/// Recompute the OAuth 1.0a signature from the actual request URL and header.
fn verify_signature(url: &str, header: &str, signing_key: &str) -> String {
    let Some(params) = header.strip_prefix("OAuth ") else {
        return "MISSING".to_string();
    };
    let mut collected = BTreeMap::new();
    for pair in params.split(',') {
        let Some((key, value)) = pair.trim().split_once('=') else {
            return "MALFORMED".to_string();
        };
        let value = value.trim().trim_matches('"');
        let Some(decoded) = dec(value) else {
            return "BAD_ENCODING".to_string();
        };
        collected.insert(key.trim().to_string(), decoded);
    }
    let Some(sent) = collected.remove("oauth_signature") else {
        return "NO_SIGNATURE".to_string();
    };
    let (bare_url, query) = url.split_once('?').unwrap_or((url, ""));
    for pair in query.split('&').filter(|part| !part.is_empty()) {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        collected.insert(dec(key).unwrap_or_default(), dec(value).unwrap_or_default());
    }
    let normalized = collected
        .iter()
        .map(|(key, value)| format!("{}={}", enc(key), enc(value)))
        .collect::<Vec<_>>()
        .join("&");
    let base = format!("GET&{}&{}", enc(bare_url), enc(&normalized));
    let mut mac = <Hmac<Sha1> as Mac>::new_from_slice(signing_key.as_bytes()).unwrap();
    mac.update(base.as_bytes());
    let expected = base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes());
    if expected == sent {
        "VALID".to_string()
    } else {
        format!("INVALID sent={sent} expected={expected}")
    }
}

fn start_fake() -> FakeBrickLink {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(AtomicUsize::new(0));
    let signatures = Arc::new(Mutex::new(Vec::new()));
    let r = requests.clone();
    let s = signatures.clone();
    let handle = std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut request_line = String::new();
            if reader.read_line(&mut request_line).is_err() {
                continue;
            }
            let mut auth = None;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some(value) = line
                    .to_ascii_lowercase()
                    .strip_prefix("authorization:")
                    .map(str::trim)
                {
                    // Use the original line's value to preserve header casing.
                    let at = line.find(':').map(|i| i + 1).unwrap_or(0);
                    auth = Some(line[at..].trim().to_string());
                    let _ = value;
                }
            }
            let path = request_line
                .split_whitespace()
                .nth(1)
                .unwrap_or("/")
                .to_string();
            let url = format!("http://127.0.0.1:{port}{path}");
            if let Some(header) = &auth {
                let verdict = verify_signature(&url, header, "cs&ts");
                s.lock().unwrap().push(verdict);
            }
            r.fetch_add(1, Ordering::SeqCst);

            let body = if path.contains("new_or_used=N") {
                serde_json::json!({
                    "meta": {"code": 200, "message": "OK"},
                    "data": {
                        "avg_price": "451.8300",
                        "qty_avg_price": "455.0000",
                        "min_price": "400.0000",
                        "max_price": "600.0000"
                    }
                })
            } else if path.contains("new_or_used=U") {
                serde_json::json!({
                    "meta": {"code": 200, "message": "OK"},
                    "data": {
                        "avg_price": "391.5900",
                        "qty_avg_price": "395.0000",
                        "min_price": "350.0000",
                        "max_price": "450.0000"
                    }
                })
            } else {
                serde_json::json!({
                    "meta": {"code": 404, "message": "RESOURCE_NOT_FOUND"},
                    "data": null
                })
            }
            .to_string();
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
        signatures,
        handle: Some(handle),
    }
}

#[test]
fn bricklink_api_quotes_both_conditions_with_a_valid_oauth_signature() {
    let fake = start_fake();
    let api = BrickLinkApi::new("ck", "cs", "tv", "ts", &fake.base_url).with_gap(0);
    assert!(api.configured());
    assert!(api.requires_credentials());
    assert!(api.supports_prices());

    let quote = api
        .fetch_quote("10305", "Lion Knights' Castle")
        .expect("BrickLink price quote");
    assert_eq!(quote.sealed_cents, Some(45_183));
    assert_eq!(quote.opened_cents, Some(39_159));
    assert_eq!(quote.listings, None);
    assert_eq!(quote.intro_cents, None);
    let sources: Vec<String> = quote
        .contributing_sources()
        .into_iter()
        .map(|source| source.as_str().to_string())
        .collect();
    assert_eq!(sources, vec!["bricklink-api"]);
    assert_eq!(quote.sealed_values[0].label_text(), "BrickLink");

    assert_eq!(fake.requests.load(Ordering::SeqCst), 2);
    let signatures = fake.signatures.lock().unwrap();
    assert_eq!(
        signatures.as_slice(),
        ["VALID", "VALID"],
        "both BrickLink requests must carry a valid OAuth 1.0a signature: {signatures:?}"
    );
}

#[test]
fn bricklink_api_without_full_credentials_is_unconfigured() {
    let api = BrickLinkApi::new("", "cs", "tv", "ts", "http://127.0.0.1:1");
    assert!(!api.configured());
    assert!(api.fetch_quote("10305", "Lion").is_err());
}
