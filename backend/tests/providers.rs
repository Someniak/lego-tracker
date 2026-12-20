//! Provider tests: keyed Rebrickable/Brickset/BrickOwl APIs parse into the same
//! normalised types as the public scrapers, and the fallback chain keeps the
//! keyless path working when an API is missing or fails.
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use lego_tracker::integrations::bricklink::public::BrickLinkPublic;
use lego_tracker::integrations::brickowl::BrickOwlApi;
use lego_tracker::integrations::brickset::{BricksetApi, BricksetPublic};
use lego_tracker::integrations::model::ImageKind;
use lego_tracker::integrations::rebrickable::Rebrickable;
use lego_tracker::integrations::{CatalogRegistry, Provider};

type SeenRequest = (String, HashMap<String, String>);

struct Fake {
    base_url: String,
    requests: Arc<AtomicUsize>,
    seen: Arc<Mutex<Vec<SeenRequest>>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.handle.take();
    }
}

fn start_fake(routes: Vec<(&'static str, u16, &'static str, Vec<u8>)>) -> Fake {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(AtomicUsize::new(0));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let r = requests.clone();
    let s = seen.clone();
    let handle = std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut request_line = String::new();
            if reader.read_line(&mut request_line).is_err() {
                continue;
            }
            let mut headers = HashMap::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some((name, value)) = line.split_once(':') {
                    headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
                }
            }
            r.fetch_add(1, Ordering::SeqCst);
            let path = request_line
                .split_whitespace()
                .nth(1)
                .unwrap_or("/")
                .to_string();
            s.lock().unwrap().push((path.clone(), headers));

            let found = routes.iter().find(|(route, _, _, _)| {
                route.ends_with('*') && path.starts_with(route.trim_end_matches('*'))
                    || *route == path
            });
            let (status, ctype, body) = match found {
                Some((_, code, ctype, body)) => (*code, *ctype, body.clone()),
                None => (
                    404,
                    "application/json",
                    b"{\"error\":\"not found\"}".to_vec(),
                ),
            };
            let header = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(&body);
            let _ = stream.flush();
        }
    });

    Fake {
        base_url: format!("http://127.0.0.1:{port}"),
        requests,
        seen,
        handle: Some(handle),
    }
}

fn public_set_page() -> Vec<u8> {
    r#"<!DOCTYPE html><html><body><dl>
        <dt>Number</dt><dd>10305-1</dd>
        <dt>Name</dt><dd>Lion Knights' Castle</dd>
        <dt>Theme</dt><dd>Icons</dd>
        <dt>Year released</dt><dd>2022</dd>
        <dt>Pieces</dt><dd>4514</dd>
        <dt>Minifigs</dt><dd>22</dd>
        <dt>RRP</dt><dd>&euro;399.99</dd>
        </dl></body></html>"#
        .as_bytes()
        .to_vec()
}

fn brickset_json() -> Vec<u8> {
    serde_json::json!({
        "status": "success",
        "sets": [{
            "number": "10305",
            "numberVariant": 1,
            "name": "Lion Knights' Castle",
            "year": 2022,
            "theme": "Icons",
            "subtheme": "Castle System",
            "themeGroup": "Model making",
            "pieces": 4514,
            "minifigs": 22,
            "image": { "imageURL": "https://images.brickset.com/sets/images/10305-1.jpg" },
            "LEGOCom": { "DE": { "retailPrice": 399.99 } }
        }]
    })
    .to_string()
    .into_bytes()
}

/// Fake Brickset API responding with `API limit exceeded` for keys listed in
/// `limited_keys`, and `success_body` for any other key.
fn start_brickset_key_fake(limited_keys: Vec<&'static str>, success_body: Vec<u8>) -> Fake {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(AtomicUsize::new(0));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let r = requests.clone();
    let s = seen.clone();
    let handle = std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut request_line = String::new();
            if reader.read_line(&mut request_line).is_err() {
                continue;
            }
            if request_line.contains("GET /__shutdown__") {
                break;
            }
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
            }
            r.fetch_add(1, Ordering::SeqCst);
            let path = request_line
                .split_whitespace()
                .nth(1)
                .unwrap_or("/")
                .to_string();
            s.lock().unwrap().push((path.clone(), HashMap::new()));
            let api_key = path
                .split("apiKey=")
                .nth(1)
                .and_then(|rest| rest.split('&').next())
                .unwrap_or("");
            let (status, ctype, body) = if limited_keys.contains(&api_key) {
                (
                    200,
                    "application/json",
                    b"{\"status\":\"error\",\"message\":\"API limit exceeded\"}".to_vec(),
                )
            } else {
                (200, "application/json", success_body.clone())
            };
            let header = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(&body);
            let _ = stream.flush();
        }
    });
    Fake {
        base_url: format!("http://127.0.0.1:{port}"),
        requests,
        seen,
        handle: Some(handle),
    }
}

fn api_key_of(path: &str) -> String {
    path.split("apiKey=")
        .nth(1)
        .and_then(|rest| rest.split('&').next())
        .unwrap_or("")
        .to_string()
}

#[test]
fn brickset_key_pool_rotates_after_a_quota_error() {
    let fake = start_brickset_key_fake(vec!["key1"], brickset_json());
    let api = BricksetApi::with_keys(
        vec!["key1".to_string(), "key2".to_string(), "key1".to_string()],
        format!("{}/api/v3.asmx", fake.base_url),
    )
    .with_gap(0);

    let page = api.fetch_set("10305").expect("second key answers");
    assert_eq!(page.name, "Lion Knights' Castle");
    assert_eq!(fake.requests.load(Ordering::SeqCst), 2);
    let seen = fake.seen.lock().unwrap();
    assert_eq!(api_key_of(&seen[0].0), "key1");
    assert_eq!(api_key_of(&seen[1].0), "key2");
    drop(seen);

    // The exhausted key is skipped on the next lookup.
    api.fetch_set("10305").expect("second lookup");
    assert_eq!(fake.requests.load(Ordering::SeqCst), 3);
    let seen = fake.seen.lock().unwrap();
    assert_eq!(api_key_of(&seen[2].0), "key2");
}

#[test]
fn brickset_key_pool_reports_rate_limit_when_every_key_is_exhausted() {
    let fake = start_brickset_key_fake(vec!["key1", "key2"], brickset_json());
    let api = BricksetApi::with_keys(
        vec!["key1".to_string(), "key2".to_string()],
        format!("{}/api/v3.asmx", fake.base_url),
    )
    .with_gap(0);

    let err = api.fetch_set("10305").expect_err("all keys are limited");
    assert_eq!(err.code(), "catalog_rate_limited");
    assert_eq!(fake.requests.load(Ordering::SeqCst), 2);

    let err = api.fetch_set("10305").expect_err("pool still cooling");
    assert_eq!(err.code(), "catalog_rate_limited");
    assert_eq!(
        fake.requests.load(Ordering::SeqCst),
        2,
        "cooling keys must not keep spending requests"
    );
}

#[test]
fn brickset_api_maps_json_to_the_normalised_set_page() {
    let fake = start_fake(vec![(
        "/api/v3.asmx/getSets*",
        200,
        "application/json",
        brickset_json(),
    )]);
    let api = BricksetApi::new("test-key", format!("{}/api/v3.asmx", fake.base_url)).with_gap(0);

    let page = api.fetch_set("10305").expect("Brickset API fetch");
    assert_eq!(page.set_number, "10305-1");
    assert_eq!(page.name, "Lion Knights' Castle");
    assert_eq!(page.theme, "Icons");
    assert_eq!(page.subtheme, "Castle System");
    assert_eq!(page.year_released, Some(2022));
    assert_eq!(page.piece_count, Some(4514));
    assert_eq!(page.minifig_count, Some(22));
    assert_eq!(page.retail_price_cents, Some(39_999));
    assert_eq!(
        page.image_url.as_deref(),
        Some("https://images.brickset.com/sets/images/10305-1.jpg")
    );

    let quote = api
        .fetch_quote("10305-1", "Lion Knights' Castle")
        .expect("Brickset API price quote");
    assert_eq!(quote.intro_cents, Some(39_999));
    assert!(
        !quote.has_market(),
        "Brickset API has RRP only, not market values"
    );

    assert_eq!(fake.requests.load(Ordering::SeqCst), 2);
    let seen = fake.seen.lock().unwrap();
    assert!(seen[0].0.starts_with("/api/v3.asmx/getSets?"));
    assert!(seen[0].0.contains("apiKey="));
    assert!(
        seen.iter().all(|(path, _)| {
            percent_encoding::percent_decode_str(path)
                .decode_utf8_lossy()
                .contains("10305-1")
        }),
        "the API lookup uses the variant set number: {seen:?}"
    );
}

#[test]
fn brickset_public_drops_prices_when_keyed_api_is_configured() {
    // The env-driven toggle matches BrickOwlPublic's keyed-replacement rule;
    // the setter keeps this test independent of process env.
    let public = BricksetPublic::new("http://127.0.0.1:1").with_prices(false);
    assert!(!public.supports_prices());
    assert!(public.supports_catalog());
    assert!(public.supports_images());
}

#[test]
fn catalog_retail_price_falls_back_to_the_public_page_after_rebrickable() {
    let fake = start_fake(vec![
        (
            "/api/v3.asmx/getSets*",
            500,
            "application/json",
            b"{\"status\":\"error\",\"message\":\"API limit exceeded\"}".to_vec(),
        ),
        (
            "/lego/sets/10305-1/",
            200,
            "application/json",
            serde_json::json!({
                "set_num": "10305-1",
                "name": "Lion Knights' Castle",
                "year": 2022,
                "theme_id": 721,
                "num_parts": 4514
            })
            .to_string()
            .into_bytes(),
        ),
        (
            "/lego/themes/721/",
            200,
            "application/json",
            serde_json::json!({ "name": "Icons" })
                .to_string()
                .into_bytes(),
        ),
        (
            "/lego/sets/10305-1/minifigs/",
            200,
            "application/json",
            serde_json::json!({ "results": [] })
                .to_string()
                .into_bytes(),
        ),
        ("/10305-1", 200, "text/html", public_set_page()),
    ]);
    let registry = CatalogRegistry::new(vec![
        Arc::new(
            BricksetApi::new("test-key", format!("{}/api/v3.asmx", fake.base_url)).with_gap(0),
        ),
        Arc::new(Rebrickable::new("test-key", &fake.base_url).with_gap(0)),
        Arc::new(BricksetPublic::new(&fake.base_url)),
    ]);

    let page = registry
        .fetch_set("10305-1")
        .expect("catalog with RRP fallback");
    assert_eq!(page.name, "Lion Knights' Castle");
    assert_eq!(page.theme, "Icons");
    assert_eq!(page.piece_count, Some(4514));
    assert_eq!(
        page.retail_price_cents,
        Some(39_999),
        "Rebrickable supplied facts but no RRP; public Brickset filled it"
    );
}

#[test]
fn catalog_retail_price_falls_back_when_brickset_api_has_no_rrp() {
    let fake = start_fake(vec![
        (
            "/api/v3.asmx/getSets*",
            200,
            "application/json",
            serde_json::json!({
                "status": "success",
                "sets": [{
                    "number": "10305",
                    "numberVariant": 1,
                    "name": "Lion Knights' Castle",
                    "year": 2022,
                    "theme": "Icons",
                    "pieces": 4514,
                    "minifigs": 22,
                    "LEGOCom": {}
                }]
            })
            .to_string()
            .into_bytes(),
        ),
        ("/10305-1", 200, "text/html", public_set_page()),
    ]);
    let registry = CatalogRegistry::new(vec![
        Arc::new(
            BricksetApi::new("test-key", format!("{}/api/v3.asmx", fake.base_url)).with_gap(0),
        ),
        Arc::new(BricksetPublic::new(&fake.base_url)),
    ]);

    let page = registry
        .fetch_set("10305-1")
        .expect("catalog with RRP fallback");
    assert_eq!(page.name, "Lion Knights' Castle");
    assert_eq!(page.retail_price_cents, Some(39_999));
}

#[test]
fn brickset_api_falls_back_to_the_public_page_when_it_fails() {
    let fake = start_fake(vec![
        (
            "/api/v3.asmx/getSets*",
            500,
            "application/json",
            b"{\"status\":\"error\",\"message\":\"down\"}".to_vec(),
        ),
        ("/10305-1", 200, "text/html", public_set_page()),
    ]);
    let registry = CatalogRegistry::new(vec![
        Arc::new(
            BricksetApi::new("test-key", format!("{}/api/v3.asmx", fake.base_url)).with_gap(0),
        ),
        Arc::new(BricksetPublic::new(&fake.base_url)),
    ]);

    let page = registry.fetch_set("10305-1").expect("public fallback");
    assert_eq!(page.name, "Lion Knights' Castle");
    assert_eq!(page.piece_count, Some(4514));
    assert_eq!(fake.requests.load(Ordering::SeqCst), 2);
}

#[test]
fn rebrickable_api_maps_set_and_sends_the_key() {
    let fake = start_fake(vec![
        (
            "/lego/sets/10305-1/",
            200,
            "application/json",
            serde_json::json!({
                "set_num": "10305-1",
                "name": "Lion Knights' Castle",
                "year": 2022,
                "theme_id": 721,
                "num_parts": 4514,
                "set_img_url": "https://cdn.rebrickable.com/media/sets/10305-1.jpg"
            })
            .to_string()
            .into_bytes(),
        ),
        (
            "/lego/themes/721/",
            200,
            "application/json",
            serde_json::json!({ "name": "Icons" })
                .to_string()
                .into_bytes(),
        ),
        (
            "/lego/sets/10305-1/minifigs/",
            200,
            "application/json",
            serde_json::json!({ "results": [{ "quantity": 22 }] })
                .to_string()
                .into_bytes(),
        ),
    ]);
    let api = Rebrickable::new("test-key", &fake.base_url).with_gap(0);

    let page = api.fetch_set("10305-1").expect("Rebrickable set fetch");
    assert_eq!(page.set_number, "10305-1");
    assert_eq!(page.name, "Lion Knights' Castle");
    assert_eq!(page.theme, "Icons");
    assert_eq!(page.theme_group, "");
    assert_eq!(page.year_released, Some(2022));
    assert_eq!(page.piece_count, Some(4514));
    assert_eq!(page.minifig_count, Some(22));
    assert_eq!(page.retail_price_cents, None);

    let seen = fake.seen.lock().unwrap();
    assert!(seen.iter().all(
        |(_, headers)| headers.get("authorization").map(String::as_str) == Some("key test-key")
    ));
}

#[test]
fn catalog_registry_falls_back_when_the_keyed_api_fails() {
    let fake = start_fake(vec![
        (
            "/lego/sets/10305-1/",
            500,
            "application/json",
            b"{\"detail\":\"down\"}".to_vec(),
        ),
        ("/10305-1", 200, "text/html", public_set_page()),
    ]);
    let registry = CatalogRegistry::new(vec![
        Arc::new(Rebrickable::new("test-key", &fake.base_url).with_gap(0)),
        Arc::new(BricksetPublic::new(&fake.base_url)),
    ]);

    let page = registry.fetch_set("10305-1").expect("public fallback");
    assert_eq!(page.name, "Lion Knights' Castle");
    assert_eq!(page.piece_count, Some(4514));
    assert_eq!(fake.requests.load(Ordering::SeqCst), 2);
}

#[test]
fn keyed_providers_start_unconfigured_without_a_key() {
    let brickset = BricksetApi::new("", "http://127.0.0.1:1");
    assert!(brickset.requires_credentials());
    assert!(!brickset.configured());

    let rebrickable = Rebrickable::new("", "http://127.0.0.1:1");
    assert!(rebrickable.requires_credentials());
    assert!(!rebrickable.configured());

    let brickowl = BrickOwlApi::new("", "http://127.0.0.1:1");
    assert!(brickowl.requires_credentials());
    assert!(!brickowl.configured());
}

#[test]
fn bricklink_is_image_only() {
    let provider = BrickLinkPublic;
    assert!(!provider.supports_prices());
    assert!(provider.supports_images());
    assert_eq!(
        provider.image_urls(ImageKind::Set, "10305-1"),
        vec!["https://img.bricklink.com/ItemImage/SN/0/10305-1.png".to_string()]
    );
    let err = provider
        .fetch_quote("10305-1", "Lion Knights' Castle")
        .expect_err("BrickLink must not be asked for a price");
    assert_eq!(err.code(), "provider_unsupported");
}

#[test]
fn brickset_cools_down_after_a_rate_limit() {
    let fake = start_fake(vec![("/10305-1", 429, "text/html", Vec::new())]);
    let brickset = BricksetPublic::new(&fake.base_url).with_gap(0);

    let first = brickset
        .fetch_quote("10305-1", "Lion Knights' Castle")
        .expect_err("a 429 is a refusal");
    assert_eq!(first.code(), "price_rate_limited");
    assert_eq!(fake.requests.load(Ordering::SeqCst), 1);

    let second = brickset
        .fetch_quote("10305-1", "Lion Knights' Castle")
        .expect_err("the cooldown must keep refusing");
    assert_eq!(second.code(), "price_rate_limited");
    assert_eq!(
        fake.requests.load(Ordering::SeqCst),
        1,
        "a cooling provider must not spend another request"
    );

    let catalog = brickset
        .fetch_set("10305-1")
        .expect_err("the shared cooldown covers catalog lookups too");
    assert_eq!(catalog.code(), "catalog_rate_limited");
    assert_eq!(fake.requests.load(Ordering::SeqCst), 1);
}

#[test]
fn brickowl_api_prices_from_eur_availability_lots() {
    let fake = start_fake(vec![
        (
            "/catalog/id_lookup*",
            200,
            "application/json",
            serde_json::json!({ "boids": ["BOID-10305"] })
                .to_string()
                .into_bytes(),
        ),
        (
            "/catalog/availability*",
            200,
            "application/json",
            serde_json::json!({
                "1": {
                    "con": "new",
                    "lot_condition": "news",
                    "price": "451.830",
                    "base_currency": "EUR",
                    "qty": "1",
                    "open": true
                },
                "2": {
                    "con": "new",
                    "lot_condition": "newc",
                    "price": "391.59",
                    "base_currency": "EUR",
                    "qty": "1",
                    "open": true
                },
                "3": {
                    "con": "new",
                    "lot_condition": "news",
                    "price": "300.00",
                    "base_currency": "USD",
                    "qty": "1",
                    "open": true
                },
                "4": {
                    "con": "used",
                    "lot_condition": "usedc",
                    "price": "100.00",
                    "base_currency": "EUR",
                    "qty": "1",
                    "open": true
                },
                "5": {
                    "con": "new",
                    "lot_condition": "news",
                    "price": "465.000",
                    "base_currency": "EUR",
                    "qty": "1",
                    "open": true
                }
            })
            .to_string()
            .into_bytes(),
        ),
    ]);
    let api = BrickOwlApi::new("test-key", &fake.base_url).with_gap(0);
    let quote = api
        .fetch_quote("10305-1", "Lion Knights' Castle")
        .expect("BrickOwl quote");

    assert_eq!(quote.sealed_cents, Some(45_183), "cheapest EUR sealed lot");
    assert_eq!(
        quote.opened_cents,
        Some(39_159),
        "cheapest EUR complete lot"
    );
    assert_eq!(quote.listings, Some(4));
    assert_eq!(quote.sealed_values[0].source.as_str(), "brickowl-api");
    assert_eq!(quote.sealed_values[0].label_text(), "BrickOwl");
    assert_eq!(quote.intro_cents, None);

    let seen = fake.seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    assert!(seen[0].0.starts_with("/catalog/id_lookup?"));
    assert!(seen[0].0.contains("id=10305-1"));
    assert!(seen[0].0.contains("type=Set"));
    assert!(seen[0].0.contains("id_type=set_number"));
    assert!(seen[0].0.contains("key=test-key"));
    assert!(seen[1].0.starts_with("/catalog/availability?"));
    assert!(seen[1].0.contains("boid=BOID-10305"));
    assert!(seen[1].0.contains("limit=300"));
}

#[test]
fn brickowl_api_falls_back_to_gbp_price_history_converted_to_eur() {
    let fake = start_fake(vec![
        (
            "/catalog/id_lookup*",
            200,
            "application/json",
            serde_json::json!({ "boids": ["BOID-10305"] })
                .to_string()
                .into_bytes(),
        ),
        (
            "/catalog/availability*",
            200,
            "application/json",
            b"{}".to_vec(),
        ),
        (
            "/catalog/price_history*",
            200,
            "application/json",
            serde_json::json!({
                "current_average_new": "80.00",
                "current_average_used": "40.00"
            })
            .to_string()
            .into_bytes(),
        ),
        (
            "/fx.xml",
            200,
            "application/xml",
            b"<Cube currency='GBP' rate='0.80'/>".to_vec(),
        ),
    ]);
    let api = BrickOwlApi::new("test-key", &fake.base_url)
        .with_gap(0)
        .with_fx_url(format!("{}/fx.xml", fake.base_url));

    let quote = api
        .fetch_quote("10305-1", "Lion Knights' Castle")
        .expect("BrickOwl history fallback");
    // 80 GBP / 0.80 GBP per EUR = €100.00; 40 GBP = €50.00.
    assert_eq!(quote.sealed_cents, Some(10_000));
    assert_eq!(quote.opened_cents, Some(5_000));
    assert_eq!(quote.sealed_values[0].label_text(), "BrickOwl");

    let seen = fake.seen.lock().unwrap();
    assert!(
        seen.iter()
            .any(|(path, _)| path.starts_with("/catalog/price_history?"))
    );
    assert!(seen.iter().any(|(path, _)| path == "/fx.xml"));
}

#[test]
fn brickowl_api_maps_a_status_error_body_to_a_readable_failure() {
    let fake = start_fake(vec![(
        "/catalog/id_lookup*",
        200,
        "application/json",
        serde_json::json!({ "status": "error", "message": "Invalid key" })
            .to_string()
            .into_bytes(),
    )]);
    let api = BrickOwlApi::new("bad-key", &fake.base_url).with_gap(0);
    let err = api
        .fetch_quote("10305-1", "Lion Knights' Castle")
        .expect_err("an API error body must not look like an empty catalog");
    assert_eq!(err.code(), "price_unavailable");
    assert!(err.message().contains("BRICKOWL_API_KEY"));
}

#[test]
fn brickowl_api_reports_a_missing_set_as_not_found() {
    let fake = start_fake(vec![(
        "/catalog/id_lookup*",
        200,
        "application/json",
        serde_json::json!({ "boids": [] }).to_string().into_bytes(),
    )]);
    let api = BrickOwlApi::new("test-key", &fake.base_url).with_gap(0);
    let err = api
        .fetch_quote("99999-1", "Missing")
        .expect_err("no BOID is not a quote");
    assert_eq!(err.code(), "price_not_found");
}
