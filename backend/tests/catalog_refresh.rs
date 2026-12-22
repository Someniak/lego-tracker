//! End-to-end test of the catalog "update existing entries" action.
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use lego_tracker::integrations::brickset::public::BricksetPublic;
use lego_tracker::integrations::{Provider, Registry};
use lego_tracker::{api, state};

fn set_page_html() -> Vec<u8> {
    r#"<!DOCTYPE html><html><body><dl>
        <dt>Number</dt><dd>10305-1</dd>
        <dt>Name</dt><dd>Lion Knights' Castle</dd>
        <dt>Theme</dt><dd>Icons</dd>
        <dt>Subtheme</dt><dd>Castle System</dd>
        <dt>Year released</dt><dd>2022</dd>
        <dt>Pieces</dt><dd>4514</dd>
        <dt>Minifigs</dt><dd>22</dd>
        <dt>RRP</dt><dd>&euro;399.99</dd>
        </dl></body></html>"#
        .as_bytes()
        .to_vec()
}

struct FakeCatalog {
    base_url: String,
    requests: Arc<AtomicUsize>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for FakeCatalog {
    fn drop(&mut self) {
        self.handle.take();
    }
}

fn start_fake() -> FakeCatalog {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(AtomicUsize::new(0));
    let counter = requests.clone();
    let handle = std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut request_line = String::new();
            if reader.read_line(&mut request_line).is_err() {
                continue;
            }
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
            }
            counter.fetch_add(1, Ordering::SeqCst);
            let path = request_line
                .split_whitespace()
                .nth(1)
                .unwrap_or("/")
                .to_string();
            let (status, body) = if path == "/10305-1" {
                (200, set_page_html())
            } else {
                (404, b"<html>not found</html>".to_vec())
            };
            let header = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(&body);
            let _ = stream.flush();
        }
    });
    FakeCatalog {
        base_url: format!("http://127.0.0.1:{port}"),
        requests,
        handle: Some(handle),
    }
}

struct TestApp {
    router: axum::Router,
    db: sqlx::SqlitePool,
    cookie: Option<String>,
    _db: tempfile::TempDir,
}

impl TestApp {
    async fn new(base: &str) -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let url = format!("sqlite://{}", dir.path().join("refresh.db").display());
        let db = state::connect(&url).await.expect("connect");
        let providers: Vec<Arc<dyn Provider>> = vec![Arc::new(BricksetPublic::new(base))];
        let app_state = state::AppState {
            db: db.clone(),
            config: Arc::new(state::Config::from_env()),
            providers: Registry::new(providers),
            images: lego_tracker::images::Sources::fixed(base),
            key_locks: state::KeyedLocks::default(),
            rescans: state::RescanGuard::default(),
            login_limiter: state::LoginLimiter::default(),
        };
        Self {
            router: api::router(app_state),
            db,
            cookie: None,
            _db: dir,
        }
    }

    async fn call(&mut self, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let mut builder = Request::builder().method(method).uri(path);
        if let Some(cookie) = &self.cookie {
            builder = builder.header("cookie", cookie.clone());
        }
        let request = match body {
            Some(body) => builder
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
            None => builder.body(Body::empty()).unwrap(),
        };
        let response = self
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("response");
        if let Some(cookie) = response.headers().get("set-cookie") {
            let raw = cookie.to_str().unwrap();
            let pair = raw.split(';').next().unwrap().to_string();
            self.cookie = if pair.ends_with('=') {
                None
            } else {
                Some(pair)
            };
        }
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, value)
    }

    async fn register(&mut self) {
        let (status, _) = self
            .call(
                "POST",
                "/api/auth/register",
                Some(json!({
                    "email": "catalog@example.com",
                    "name": "Catalog",
                    "password": "bricks-bricks"
                })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED);
    }
}

#[tokio::test]
async fn update_existing_entries_refreshes_missing_retail_and_cached_page() {
    let fake = start_fake();
    let mut app = TestApp::new(&fake.base_url).await;

    // The action is session-scoped like every other collection write.
    let (status, _) = app
        .call("POST", "/api/catalog/refresh-existing", None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    app.register().await;
    let (status, kit) = app
        .call(
            "POST",
            "/api/kits",
            Some(json!({
                "set_number": "10305",
                "name": "Old hand-typed name",
                "theme": "Old theme",
                "release_year": null,
                "piece_count": 0,
                "minifig_count": 0,
                "retail_price_cents": 0,
                "notes": "Keep these notes"
            })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{kit}");

    // An older cached page has no RRP; the action must re-read it rather than
    // trusting the stale cache, then fill the kit from the public fallback.
    let stale = json!({
        "set_number": "10305-1",
        "name": "Old cached name",
        "theme": "Old cached theme",
        "theme_group": "",
        "subtheme": "",
        "year_released": null,
        "piece_count": null,
        "minifig_count": null,
        "retail_price_cents": null,
        "retail_currency": "EUR",
        "value_new_cents": null,
        "value_used_cents": null,
        "retail_is_estimate": false,
        "image_url": null
    })
    .to_string();
    sqlx::query(
        "INSERT INTO catalog_cache (cache_key, payload, fetched_at) VALUES (?, ?, ?)
         ON CONFLICT (cache_key) DO UPDATE SET payload = excluded.payload,
                                               fetched_at = excluded.fetched_at",
    )
    .bind("catalog:10305-1")
    .bind(&stale)
    .bind("2025-01-01T00:00:00Z")
    .execute(&app.db)
    .await
    .expect("seed stale cache");

    let (status, report) = app
        .call("POST", "/api/catalog/refresh-existing", None)
        .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report["total"], 1);
    assert_eq!(report["updated"], 1);
    assert_eq!(report["unchanged"], 0);
    assert_eq!(report["failed"], json!([]));
    assert_eq!(fake.requests.load(Ordering::SeqCst), 1);

    let (status, kits) = app.call("GET", "/api/kits", None).await;
    assert_eq!(status, StatusCode::OK, "{kits}");
    let kit = &kits[0];
    assert_eq!(kit["name"], "Lion Knights' Castle");
    assert_eq!(kit["theme"], "Icons · Castle System");
    assert_eq!(kit["release_year"], 2022);
    assert_eq!(kit["piece_count"], 4514);
    assert_eq!(kit["minifig_count"], 22);
    assert_eq!(kit["retail_price_cents"], 39_999);
    assert_eq!(kit["notes"], "Keep these notes");

    // Running it again with a complete cache spends no requests and reports
    // the kit as already up to date.
    let (_, again) = app
        .call("POST", "/api/catalog/refresh-existing", None)
        .await;
    assert_eq!(again["total"], 1);
    assert_eq!(again["updated"], 0);
    assert_eq!(again["unchanged"], 1);
    assert_eq!(again["failed"], json!([]));
    assert_eq!(fake.requests.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn refresh_kit_details_refreshes_one_kit_from_the_catalog() {
    let fake = start_fake();
    let mut app = TestApp::new(&fake.base_url).await;
    app.register().await;

    let (status, kit) = app
        .call(
            "POST",
            "/api/kits",
            Some(json!({
                "set_number": "10305",
                "name": "Old name",
                "theme": "Old theme",
                "release_year": null,
                "piece_count": 0,
                "minifig_count": 0,
                "retail_price_cents": 0,
                "notes": "Keep these notes"
            })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{kit}");
    let kit_id = kit["id"].as_i64().unwrap();

    // Another unauthenticated call cannot refresh an owned kit.
    let cookie = app.cookie.take();
    let (status, _) = app
        .call("POST", &format!("/api/kits/{kit_id}/refresh-details"), None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    app.cookie = cookie;

    let (status, result) = app
        .call("POST", &format!("/api/kits/{kit_id}/refresh-details"), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["changed"], true);
    assert_eq!(result["kit"]["name"], "Lion Knights' Castle");
    assert_eq!(result["kit"]["theme"], "Icons · Castle System");
    assert_eq!(result["kit"]["retail_price_cents"], 39_999);
    assert_eq!(result["kit"]["notes"], "Keep these notes");
    assert_eq!(fake.requests.load(Ordering::SeqCst), 1);

    // The kit page action always re-reads the catalog; a second call spends a
    // request but reports no field change.
    let (status, again) = app
        .call("POST", &format!("/api/kits/{kit_id}/refresh-details"), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["changed"], false);
    assert_eq!(fake.requests.load(Ordering::SeqCst), 2);
}
