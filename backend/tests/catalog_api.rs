//! HTTP catalog/image route tests: canonical single-flight keys, image content
//! type hardening, and the authenticated image route.
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::SqlitePool;
use tower::ServiceExt;

use lego_tracker::integrations::Registry;
use lego_tracker::integrations::brickset::public::BricksetPublic;
use lego_tracker::{api, images, state};

type Route = (&'static str, u16, &'static str, Vec<u8>, u64);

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

fn start_fake(routes: Vec<Route>) -> Fake {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(AtomicUsize::new(0));
    let r = requests.clone();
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
            r.fetch_add(1, Ordering::SeqCst);
            let path = request_line
                .split_whitespace()
                .nth(1)
                .unwrap_or("/")
                .to_string();
            let (status, ctype, body, delay) = match routes
                .iter()
                .find(|(p, ..)| *p == path)
                .or_else(|| routes.iter().find(|(p, ..)| *p == "*"))
            {
                Some((_, status, ctype, body, delay)) => (*status, *ctype, body.clone(), *delay),
                None => (404, "text/html", b"<html>not found</html>".to_vec(), 0),
            };
            if delay > 0 {
                std::thread::sleep(Duration::from_millis(delay));
            }
            let head = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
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
    router: Router,
    cookie: Option<String>,
    db: SqlitePool,
    _dir: tempfile::TempDir,
}

impl TestApp {
    async fn new(providers: Registry, images: images::Sources) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let url = format!("sqlite://{}", dir.path().join("test.db").display());
        let db = state::connect(&url).await.expect("connect");
        let state = state::AppState {
            db: db.clone(),
            config: Arc::new(state::Config::from_env()),
            providers,
            images,
            key_locks: state::KeyedLocks::default(),
            rescans: state::RescanGuard::default(),
            login_limiter: state::LoginLimiter::default(),
        };
        Self {
            router: api::router(state),
            cookie: None,
            db,
            _dir: dir,
        }
    }

    async fn call(
        &mut self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, HeaderMap, Vec<u8>) {
        let mut builder = Request::builder().method(method).uri(path);
        if let Some(cookie) = self.cookie.clone() {
            builder = builder.header("cookie", cookie);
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
        if let Some(set_cookie) = response.headers().get("set-cookie") {
            let raw = set_cookie.to_str().unwrap();
            let pair = raw.split(';').next().unwrap().to_string();
            if pair.ends_with('=') {
                self.cookie = None;
            } else {
                self.cookie = Some(pair);
            }
        }
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, headers, bytes.to_vec())
    }

    async fn register_and_login(&mut self) {
        let (status, _, body) = self
            .call(
                "POST",
                "/api/auth/register",
                Some(json!({
                    "email": "collector@example.com",
                    "name": "Collector",
                    "password": "bricks-bricks"
                })),
            )
            .await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "registration: {}",
            String::from_utf8_lossy(&body)
        );
    }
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

fn set_page_html() -> Vec<u8> {
    r#"<!DOCTYPE html><html><body>
    <dl>
        <dt>Number</dt><dd>10305-1</dd>
        <dt>Name</dt><dd>Lion Knights' Castle</dd>
        <dt>Theme</dt><dd><a href='/sets/theme-Icons'>Icons</a></dd>
        <dt>Theme group</dt><dd>Model making</dd>
        <dt>Subtheme</dt><dd>Castle System</dd>
        <dt>Year released</dt><dd>2022</dd>
        <dt>Pieces</dt><dd><a class='plain' href='/inventories/10305-1'>4514</a></dd>
        <dt>Minifigs</dt><dd><a class='plain' href='/minifigs/in-10305-1'>22</a>, 19 unique to this set</dd>
        <dt>RRP</dt><dd>&#163;344.99, $399.99, &euro;399.99</dd>
        <dt>Current value</dt><dd>New: <a class='plain' href='#'>~&euro;362</a><br />
            Used: <a class='plain' href='#'>~&euro;387</a></dd>
    </dl>
    <img src="https://images.brickset.com/sets/images/10305-1.jpg" />
    </body></html>"#
        .as_bytes()
        .to_vec()
}

#[test]
fn lock_keys_are_canonical_for_set_and_part_aliases() {
    use lego_tracker::services::{catalog, partcatalog};

    let set = catalog::lock_key("10305").expect("valid");
    assert_eq!(set, "catalog:10305-1");
    assert_eq!(set, catalog::lock_key(" 10305-1 ").expect("valid"));
    assert_eq!(
        catalog::lock_key("not a set").unwrap_err().code(),
        "invalid_set_number"
    );

    assert_eq!(partcatalog::lock_key(" 3001 ").expect("valid"), "part:3001");
    // Part cache keys preserve case for the CSV lookup, so 3062B and 3062b
    // are distinct canonical keys even though surrounding whitespace is not.
    assert_eq!(
        partcatalog::lock_key(" 3062B ").expect("valid"),
        "part:3062B"
    );
    assert_ne!(
        partcatalog::lock_key("3062B").expect("valid"),
        partcatalog::lock_key("3062b").expect("valid")
    );
    assert_eq!(
        partcatalog::lock_key("../etc").unwrap_err().code(),
        "invalid_part_number"
    );
}

#[tokio::test]
async fn the_image_route_requires_a_session_and_sets_security_headers() {
    let png = png_bytes();
    let fake = start_fake(vec![("*", 200, "image/png", png.clone(), 0)]);
    let mut app = TestApp::new(
        Registry::new(vec![]),
        images::Sources::fixed(&fake.base_url),
    )
    .await;

    // Unauthenticated callers must not be able to spend an upstream fetch or
    // write to the permanent image cache.
    let (status, _, _) = app
        .call("GET", "/api/catalog/image/set/10305-1", None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        fake.requests.load(Ordering::SeqCst),
        0,
        "an unauthenticated image request must not reach the CDN"
    );

    app.register_and_login().await;
    let (status, headers, body) = app.call("GET", "/api/catalog/image/set/10305", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers.get(header::CONTENT_TYPE).unwrap(), "image/png");
    assert_eq!(
        headers.get(header::X_CONTENT_TYPE_OPTIONS).unwrap(),
        "nosniff"
    );
    assert_eq!(body, png);
    assert_eq!(fake.requests.load(Ordering::SeqCst), 1);

    // A second request, even under an alias, is served from SQLite.
    let (status, headers, body) = app
        .call("GET", "/api/catalog/image/set/10305-1", None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers.get(header::X_CONTENT_TYPE_OPTIONS).unwrap(),
        "nosniff"
    );
    assert_eq!(body, png);
    assert_eq!(
        fake.requests.load(Ordering::SeqCst),
        1,
        "the cached image must not be refetched"
    );
}

#[tokio::test]
async fn a_missing_image_404_has_cache_control_and_is_not_refetched() {
    let fake = start_fake(vec![]); // every CDN candidate 404s
    let mut app = TestApp::new(
        Registry::new(vec![]),
        images::Sources::fixed(&fake.base_url),
    )
    .await;
    app.register_and_login().await;

    let (status, headers, _) = app
        .call("GET", "/api/catalog/image/set/10305-1", None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        headers.get(header::X_CONTENT_TYPE_OPTIONS).unwrap(),
        "nosniff"
    );
    let cache_control = headers
        .get(header::CACHE_CONTROL)
        .expect("missing image 404 must be cache-controlled")
        .to_str()
        .unwrap();
    assert!(cache_control.contains("max-age"), "{cache_control}");
    let after_first = fake.requests.load(Ordering::SeqCst);
    assert!(after_first > 0, "the miss should have been looked up once");

    // The negative result is cached in SQLite, so the next page load does not
    // ask the CDNs again and the browser's 404 cache header applies.
    let (status, headers, _) = app
        .call("GET", "/api/catalog/image/set/10305-1", None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        headers.get(header::CACHE_CONTROL).unwrap(),
        "private, max-age=86400"
    );
    assert_eq!(
        fake.requests.load(Ordering::SeqCst),
        after_first,
        "a known miss must not be refetched"
    );
}

#[tokio::test]
async fn an_svg_response_is_rejected_instead_of_served_from_our_origin() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#;
    let fake = start_fake(vec![("*", 200, "image/svg+xml", svg.to_vec(), 0)]);
    let mut app = TestApp::new(
        Registry::new(vec![]),
        images::Sources::fixed(&fake.base_url),
    )
    .await;
    app.register_and_login().await;

    let (status, headers, body) = app
        .call("GET", "/api/catalog/image/set/10305-1", None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "SVG must not be served");
    assert!(
        !body.windows(svg.len()).any(|w| w == svg),
        "SVG bytes must never be returned"
    );
    assert_ne!(
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("image/svg+xml")
    );
    let (count, _) = images::stats(&app.db).await.expect("stats");
    assert_eq!(count, 0, "SVG must not be stored as a cached image");
}

#[tokio::test]
async fn a_legacy_stored_svg_row_is_not_served() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#;
    let mut app = TestApp::new(
        Registry::new(vec![]),
        images::Sources::fixed("http://127.0.0.1:1"),
    )
    .await;
    app.register_and_login().await;
    sqlx::query(
        "INSERT INTO images (image_key, kind, source_url, content_type, bytes, byte_size, fetched_at, missing)
         VALUES ('set:10305-1', 'set', 'legacy', 'image/svg+xml', ?, ?, '2026-01-01T00:00:00Z', 0)",
    )
    .bind(svg.as_slice())
    .bind(svg.len() as i64)
    .execute(&app.db)
    .await
    .expect("seed legacy SVG row");

    let (status, headers, body) = app
        .call("GET", "/api/catalog/image/set/10305-1", None)
        .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "legacy SVG rows must be treated as missing"
    );
    assert!(
        !body.windows(svg.len()).any(|w| w == svg),
        "SVG bytes must never be returned"
    );
    assert_ne!(
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("image/svg+xml")
    );
}

#[tokio::test]
async fn concurrent_set_aliases_share_one_fetch_lock() {
    let fake = start_fake(vec![("/10305-1", 200, "text/html", set_page_html(), 150)]);
    let providers = Registry::new(vec![Arc::new(BricksetPublic::new(&fake.base_url))]);
    let mut app = TestApp::new(providers, images::Sources::fixed(&fake.base_url)).await;
    app.register_and_login().await;

    let cookie = app.cookie.clone().expect("session cookie");
    let router = app.router.clone();
    let make = |path: &'static str| {
        Request::builder()
            .method("GET")
            .uri(path)
            .header("cookie", cookie.clone())
            .body(Body::empty())
            .unwrap()
    };
    let (a, b) = tokio::join!(
        router.clone().oneshot(make("/api/catalog/set/10305")),
        router.clone().oneshot(make("/api/catalog/set/10305-1"))
    );
    let a = a.expect("response a");
    let b = b.expect("response b");
    assert_eq!(a.status(), StatusCode::OK);
    assert_eq!(b.status(), StatusCode::OK);
    let a_body: Value =
        serde_json::from_slice(&a.into_body().collect().await.unwrap().to_bytes()).expect("json a");
    let b_body: Value =
        serde_json::from_slice(&b.into_body().collect().await.unwrap().to_bytes()).expect("json b");
    assert_eq!(
        fake.requests.load(Ordering::SeqCst),
        1,
        "aliases of one set must share a single-flight lock"
    );
    let a_cached = a_body["from_cache"].as_bool().unwrap();
    let b_cached = b_body["from_cache"].as_bool().unwrap();
    assert_ne!(a_cached, b_cached, "one is live and one reads the cache");
    assert_eq!(
        a_body["fetched_at"], b_body["fetched_at"],
        "the cache hit reports the live fetch timestamp"
    );
}

#[tokio::test]
async fn concurrent_image_aliases_share_one_fetch_lock() {
    let png = png_bytes();
    let fake = start_fake(vec![("*", 200, "image/png", png.clone(), 150)]);
    let mut app = TestApp::new(
        Registry::new(vec![]),
        images::Sources::fixed(&fake.base_url),
    )
    .await;
    app.register_and_login().await;

    let cookie = app.cookie.clone().expect("session cookie");
    let router = app.router.clone();
    let make = |path: &'static str| {
        Request::builder()
            .method("GET")
            .uri(path)
            .header("cookie", cookie.clone())
            .body(Body::empty())
            .unwrap()
    };
    let (a, b) = tokio::join!(
        router.clone().oneshot(make("/api/catalog/image/set/10305")),
        router
            .clone()
            .oneshot(make("/api/catalog/image/set/10305-1"))
    );
    let a = a.expect("response a");
    let b = b.expect("response b");
    assert_eq!(a.status(), StatusCode::OK);
    assert_eq!(b.status(), StatusCode::OK);
    assert_eq!(
        fake.requests.load(Ordering::SeqCst),
        1,
        "aliases of one image must share a single-flight lock"
    );
}
