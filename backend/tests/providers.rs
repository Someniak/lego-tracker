//! Provider tests: keyed Rebrickable/Brickset APIs parse into the same
//! normalised types as the public scrapers, and the fallback chain keeps the
//! keyless path working when an API is missing or fails.
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use lego_tracker::integrations::brickset::{BricksetApi, BricksetPublic};
use lego_tracker::integrations::rebrickable::{Rebrickable, RebrickablePublic};
use lego_tracker::integrations::{CatalogRegistry, PartRegistry, Provider};
use lego_tracker::{services, state};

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

async fn temp_pool() -> (sqlx::SqlitePool, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("temp dir");
    let url = format!("sqlite://{}", dir.path().join("providers.db").display());
    let pool = state::connect(&url).await.expect("connect");
    (pool, dir)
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
    assert_eq!(fake.requests.load(Ordering::SeqCst), 1);
    let seen = fake.seen.lock().unwrap();
    assert!(seen[0].0.starts_with("/api/v3.asmx/getSets?"));
    assert!(seen[0].0.contains("apiKey="));
}

#[test]
fn rebrickable_api_maps_set_and_part_and_sends_the_key() {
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
        (
            "/lego/parts/3001/",
            200,
            "application/json",
            serde_json::json!({
                "part_num": "3001",
                "name": "Brick 2 x 4",
                "part_material": "Plastic"
            })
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

    let part = api
        .fetch_part("3001")
        .expect("Rebrickable part fetch")
        .expect("part exists");
    assert_eq!(part.part_number, "3001");
    assert_eq!(part.name, "Brick 2 x 4");
    assert_eq!(part.material, "Plastic");

    let seen = fake.seen.lock().unwrap();
    assert!(seen.iter().all(
        |(_, headers)| headers.get("authorization").map(String::as_str) == Some("key test-key")
    ));
}

#[test]
fn catalog_registry_falls_back_when_the_keyed_api_fails() {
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
fn keyed_providers_start_unconfigured_without_a_key() {
    let brickset = BricksetApi::new("", "http://127.0.0.1:1");
    assert!(brickset.requires_credentials());
    assert!(!brickset.configured());

    let rebrickable = Rebrickable::new("", "http://127.0.0.1:1");
    assert!(rebrickable.requires_credentials());
    assert!(!rebrickable.configured());
}

#[tokio::test]
async fn part_lookup_prefers_the_keyed_provider_and_caches_the_answer() {
    let fake = start_fake(vec![(
        "/lego/parts/3001/",
        200,
        "application/json",
        serde_json::json!({
            "part_num": "3001",
            "name": "Brick 2 x 4",
            "part_material": "Plastic"
        })
        .to_string()
        .into_bytes(),
    )]);
    let api = Arc::new(Rebrickable::new("test-key", &fake.base_url).with_gap(0));
    let csv = Arc::new(RebrickablePublic::new("http://127.0.0.1:1"));
    let providers = PartRegistry::new(vec![api, csv]);
    let (pool, _dir) = temp_pool().await;

    let first = services::partcatalog::lookup_with_providers(&pool, &providers, "3001")
        .await
        .expect("part lookup");
    assert!(first.found);
    assert_eq!(first.name, "Brick 2 x 4");
    assert_eq!(first.material, "Plastic");
    assert!(!first.from_cache);
    assert_eq!(fake.requests.load(Ordering::SeqCst), 1);

    let second = services::partcatalog::lookup_with_providers(&pool, &providers, "3001")
        .await
        .expect("cached part lookup");
    assert!(second.from_cache);
    assert_eq!(fake.requests.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn part_lookup_falls_back_to_the_csv_when_the_api_fails() {
    let fake = start_fake(vec![(
        "/lego/parts/3001/",
        500,
        "application/json",
        b"{\"error\":\"down\"}".to_vec(),
    )]);
    let csv = Arc::new(RebrickablePublic::new("http://127.0.0.1:1"));
    let providers = PartRegistry::new(vec![
        Arc::new(Rebrickable::new("test-key", &fake.base_url).with_gap(0)),
        csv,
    ]);
    let (pool, _dir) = temp_pool().await;
    let body = "part_num,name,part_cat_id,part_material\n3001,Brick 2 x 4,11,Plastic\n";
    sqlx::query(
        "INSERT INTO part_catalog_source (source_key, body, byte_size, fetched_at)
         VALUES ('rebrickable:parts', ?, ?, '2026-01-01T00:00:00Z')",
    )
    .bind(body)
    .bind(body.len() as i64)
    .execute(&pool)
    .await
    .expect("seed CSV cache");

    let found = services::partcatalog::lookup_with_providers(&pool, &providers, "3001")
        .await
        .expect("fallback lookup");
    assert!(found.found);
    assert_eq!(found.name, "Brick 2 x 4");
    assert!(found.from_cache);
    assert_eq!(fake.requests.load(Ordering::SeqCst), 1);
}
