//! Historical price retention on the individual kit page.
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use lego_tracker::integrations::Registry;
use lego_tracker::integrations::brickset::public::BricksetPublic;
use lego_tracker::{api, state};

struct FakePrices {
    base_url: String,
    _handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for FakePrices {
    fn drop(&mut self) {
        self._handle.take();
    }
}

fn start_sequence(responses: Vec<Vec<u8>>) -> FakePrices {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().unwrap().port();
    let handle = std::thread::spawn(move || {
        let mut index = 0usize;
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() {
                continue;
            }
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap_or(0) == 0 || header == "\r\n" {
                    break;
                }
            }
            let body = responses
                .get(index)
                .or_else(|| responses.last())
                .cloned()
                .unwrap_or_default();
            index += 1;
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(&body);
            let _ = stream.flush();
        }
    });
    FakePrices {
        base_url: format!("http://127.0.0.1:{port}"),
        _handle: Some(handle),
    }
}

fn set_page(new: Option<&str>, used: Option<&str>) -> Vec<u8> {
    let current = match (new, used) {
        (Some(new), Some(used)) => {
            format!("New: <a href='#'>~&euro;{new}</a><br />Used: <a href='#'>~&euro;{used}</a>")
        }
        _ => String::new(),
    };
    format!(
        r#"<!DOCTYPE html><html><body><dl>
        <dt>Number</dt><dd>10305-1</dd>
        <dt>Name</dt><dd>Lion Knights' Castle</dd>
        <dt>Theme</dt><dd>Icons</dd>
        <dt>Year released</dt><dd>2022</dd>
        <dt>Pieces</dt><dd>4514</dd>
        <dt>RRP</dt><dd>&euro;399.99</dd>
        <dt>Current value</dt><dd>{current}</dd>
        </dl></body></html>"#
    )
    .into_bytes()
}

struct TestApp {
    router: axum::Router,
    cookie: Option<String>,
    _db: tempfile::TempDir,
}

impl TestApp {
    async fn new(fake: &FakePrices) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("history.db");
        let url = format!("sqlite://{}", path.display());
        let db = state::connect(&url).await.expect("connect");
        let providers = Registry::new(vec![Arc::new(BricksetPublic::new(&fake.base_url))]);
        let app_state = state::AppState {
            db,
            config: Arc::new(state::Config::from_env()),
            providers,
            images: lego_tracker::images::Sources::fixed(&fake.base_url),
            key_locks: state::KeyedLocks::default(),
            rescans: state::RescanGuard::default(),
            login_limiter: state::LoginLimiter::default(),
        };
        Self {
            router: api::router(app_state),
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
            Some(value) => builder
                .header("content-type", "application/json")
                .body(Body::from(value.to_string()))
                .unwrap(),
            None => builder.body(Body::empty()).unwrap(),
        };
        let response = self
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("response");
        if let Some(raw) = response.headers().get("set-cookie") {
            let raw = raw.to_str().unwrap();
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
                    "email": "history@example.com",
                    "name": "History",
                    "password": "bricks-bricks"
                })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED);
    }

    async fn create_kit(&mut self) -> i64 {
        let (status, kit) = self
            .call(
                "POST",
                "/api/kits",
                Some(json!({
                    "set_number": "10305",
                    "name": "Lion Knights' Castle",
                    "theme": "Icons",
                    "release_year": 2022,
                    "piece_count": 4514,
                    "minifig_count": 22,
                    "retail_price_cents": 39_999,
                    "notes": ""
                })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{kit}");
        kit["id"].as_i64().expect("kit id")
    }
}

#[tokio::test]
async fn rescans_keep_history_and_do_not_wipe_the_last_price_when_empty() {
    let fake = start_sequence(vec![
        set_page(Some("362"), Some("387")),
        set_page(Some("370"), Some("395")),
        // A page with an RRP but no market figures: the last quote must survive.
        set_page(None, None),
    ]);
    let mut app = TestApp::new(&fake).await;
    app.register().await;
    let kit_id = app.create_kit().await;

    let (status, first) = app.call("POST", "/api/pricing/10305/refresh", None).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["unopened_cents"], 36_200);
    assert_eq!(first["opened_cents"], 38_700);

    let (status, second) = app.call("POST", "/api/pricing/10305/refresh", None).await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(second["unopened_cents"], 37_000);
    assert_eq!(second["opened_cents"], 39_500);

    let (status, history) = app
        .call("GET", &format!("/api/kits/{kit_id}/prices"), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{history}");
    assert_eq!(history["set_number"], "10305");
    let points = history["history"].as_array().expect("history array");
    assert_eq!(points.len(), 2, "both rescan snapshots are retained");
    assert_eq!(points[0]["unopened_cents"], 37_000);
    assert_eq!(points[0]["opened_cents"], 39_500);
    assert_eq!(points[1]["unopened_cents"], 36_200);
    assert_eq!(points[1]["opened_cents"], 38_700);
    assert_eq!(points[0]["sealed_sources"][0]["label"], "Brickset");
    assert_eq!(points[0]["market_sources"], json!(["brickset"]));
    assert_eq!(points[0]["is_stale"], false);

    // A later rescan with no market data keeps the last known quote and does not
    // append a blank history entry.
    let (status, third) = app.call("POST", "/api/pricing/10305/refresh", None).await;
    assert_eq!(status, StatusCode::OK, "{third}");
    assert_eq!(third["unopened_cents"], 37_000);
    assert_eq!(third["opened_cents"], 39_500);

    let (_, history) = app
        .call("GET", &format!("/api/kits/{kit_id}/prices"), None)
        .await;
    assert_eq!(history["history"].as_array().unwrap().len(), 2);

    let (_, table) = app.call("GET", "/api/pricing", None).await;
    assert_eq!(table["rows"][0]["unopened_cents"], 37_000);
    assert_eq!(table["rows"][0]["opened_cents"], 39_500);
}
