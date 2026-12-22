//! Cross-site requests to the side-effecting catalog GET routes are rejected
//! before they can trigger an outbound fetch or write a permanent cache row.
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use lego_tracker::integrations::Registry;
use lego_tracker::integrations::brickset::public::BricksetPublic;
use lego_tracker::{api, images, state};

fn set_page_html() -> Vec<u8> {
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

fn png_bytes() -> Vec<u8> {
    vec![
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f,
        0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ]
}

struct Fake {
    base_url: String,
    requests: Arc<AtomicUsize>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.handle.take();
    }
}

fn start_fake() -> Fake {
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
            let (ctype, body) = if path == "/10305-1" {
                ("text/html", set_page_html())
            } else {
                ("image/png", png_bytes())
            };
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
            let _ = stream.flush();
        }
    });
    Fake {
        base_url: format!("http://127.0.0.1:{port}"),
        requests,
        handle: Some(handle),
    }
}

struct TestApp {
    router: axum::Router,
    cookie: Option<String>,
    db: sqlx::SqlitePool,
    _dir: tempfile::TempDir,
}

impl TestApp {
    async fn new(base: &str) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let url = format!("sqlite://{}", dir.path().join("guards.db").display());
        let db = state::connect(&url).await.expect("connect");
        let providers = Registry::new(vec![Arc::new(BricksetPublic::new(base))]);
        let app_state = state::AppState {
            db: db.clone(),
            config: Arc::new(state::Config::from_env()),
            providers,
            images: images::Sources::fixed(base),
            key_locks: state::KeyedLocks::default(),
            rescans: state::RescanGuard::default(),
            login_limiter: state::LoginLimiter::default(),
        };
        Self {
            router: api::router(app_state),
            cookie: None,
            db,
            _dir: dir,
        }
    }

    async fn call(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
    ) -> (StatusCode, Value) {
        let mut builder = Request::builder().method(method).uri(path);
        if let Some(cookie) = &self.cookie {
            builder = builder.header("cookie", cookie.clone());
        }
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let response = self
            .router
            .clone()
            .oneshot(builder.body(Body::empty()).unwrap())
            .await
            .expect("response");
        if let Some(set_cookie) = response.headers().get("set-cookie") {
            let raw = set_cookie.to_str().unwrap();
            let pair = raw.split(';').next().unwrap().to_string();
            self.cookie = if pair.ends_with('=') {
                None
            } else {
                Some(pair)
            };
        }
        let status = response.status();
        let headers: HeaderMap = response.headers().clone();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let value = if headers
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("application/json"))
        {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        } else {
            Value::Null
        };
        (status, value)
    }

    async fn register(&mut self) {
        let request = Request::builder()
            .method("POST")
            .uri("/api/auth/register")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "email": "guards@example.com",
                    "name": "Guards",
                    "password": "bricks-bricks"
                })
                .to_string(),
            ))
            .unwrap();
        let response = self
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::CREATED);
        let set_cookie = response.headers().get("set-cookie").unwrap();
        let raw = set_cookie.to_str().unwrap();
        self.cookie = Some(raw.split(';').next().unwrap().to_string());
    }
}

#[tokio::test]
async fn cross_site_refresh_and_image_requests_are_blocked_before_fetching_or_caching() {
    let fake = start_fake();
    let mut app = TestApp::new(&fake.base_url).await;
    app.register().await;

    for headers in [
        vec![("sec-fetch-site", "cross-site")],
        vec![("sec-fetch-site", "same-site")],
        vec![("origin", "https://evil.example")],
        vec![("referer", "https://evil.example/page")],
    ] {
        let (status, body) = app
            .call("GET", "/api/catalog/set/10305?refresh=true", &headers)
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{headers:?}: {body}");
        assert_eq!(body["error"]["code"], "cross_site_request");

        let (status, body) = app
            .call("GET", "/api/catalog/image/set/10305-1", &headers)
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{headers:?}: {body}");
        assert_eq!(body["error"]["code"], "cross_site_request");
    }
    assert_eq!(fake.requests.load(Ordering::SeqCst), 0);
    let (cached, _) = images::stats(&app.db).await.expect("stats");
    assert_eq!(cached, 0);
    let pages: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM catalog_cache")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(pages, 0);
}

#[tokio::test]
async fn same_origin_refresh_image_and_post_still_reach_the_cache() {
    let fake = start_fake();
    let mut app = TestApp::new(&fake.base_url).await;
    app.register().await;

    let same = [
        ("host", "collector.local"),
        ("sec-fetch-site", "same-origin"),
        ("origin", "http://collector.local"),
    ];

    let (status, _) = app
        .call("GET", "/api/catalog/image/set/10305-1", &same)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(fake.requests.load(Ordering::SeqCst), 1);

    // Same-origin legacy GET refresh remains compatible.
    let (status, body) = app
        .call("GET", "/api/catalog/set/10305?refresh=true", &same)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["from_cache"], false);
    assert_eq!(fake.requests.load(Ordering::SeqCst), 2);

    // The preferred POST refresh works same-origin and is also guarded.
    let (status, body) = app
        .call("POST", "/api/catalog/set/10305/refresh", &same)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["from_cache"], false);
    assert_eq!(fake.requests.load(Ordering::SeqCst), 3);

    let (status, body) = app
        .call(
            "POST",
            "/api/catalog/set/10305/refresh",
            &[
                ("host", "collector.local"),
                ("sec-fetch-site", "cross-site"),
            ],
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "cross_site_request");
    assert_eq!(fake.requests.load(Ordering::SeqCst), 3);
}
