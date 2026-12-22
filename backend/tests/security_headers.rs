//! Baseline HTTP security headers apply to the SPA, API and cached image
//! responses, including error responses.
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use tower::ServiceExt;

use lego_tracker::{api, images, state};

struct FakeImage {
    base_url: String,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for FakeImage {
    fn drop(&mut self) {
        self.handle.take();
    }
}

fn start_fake_image() -> FakeImage {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().unwrap().port();
    let png: Vec<u8> = vec![
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f,
        0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    let handle = std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut line = String::new();
            let _ = reader.read_line(&mut line);
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap_or(0) == 0 || header == "\r\n" {
                    break;
                }
            }
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                png.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&png);
            let _ = stream.flush();
        }
    });
    FakeImage {
        base_url: format!("http://127.0.0.1:{port}"),
        handle: Some(handle),
    }
}

struct TestApp {
    router: axum::Router,
    cookie: Option<String>,
    _dir: tempfile::TempDir,
}

impl TestApp {
    async fn new(base_url: &str) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let dist = dir.path().join("dist");
        std::fs::create_dir_all(dist.join("assets")).expect("dist dirs");
        std::fs::write(
            dist.join("index.html"),
            "<!doctype html><html><body></body></html>",
        )
        .expect("index");
        std::fs::write(dist.join("assets/app.js"), "console.log('app');").expect("asset");

        let url = format!("sqlite://{}", dir.path().join("headers.db").display());
        let db = state::connect(&url).await.expect("connect");
        let mut config = state::Config::from_env();
        config.static_dir = dist.to_string_lossy().into_owned();
        let app_state = state::AppState {
            db,
            config: Arc::new(config),
            providers: lego_tracker::integrations::Registry::new(vec![]),
            images: images::Sources::fixed(base_url),
            key_locks: state::KeyedLocks::default(),
            rescans: state::RescanGuard::default(),
            login_limiter: state::LoginLimiter::default(),
        };
        Self {
            router: api::router(app_state),
            cookie: None,
            _dir: dir,
        }
    }

    async fn call(
        &mut self,
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> (StatusCode, HeaderMap, Vec<u8>) {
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
        let headers = response.headers().clone();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, headers, bytes.to_vec())
    }

    async fn register(&mut self) {
        let (status, _, _) = self
            .call(
                "POST",
                "/api/auth/register",
                Some(serde_json::json!({
                    "email": "headers@example.com",
                    "name": "Headers",
                    "password": "bricks-bricks"
                })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED);
    }
}

fn assert_security_headers(headers: &HeaderMap) {
    let csp = headers
        .get("content-security-policy")
        .expect("CSP header")
        .to_str()
        .unwrap();
    assert!(csp.contains("default-src 'self'"), "{csp}");
    assert!(csp.contains("frame-ancestors 'none'"), "{csp}");
    assert!(csp.contains("script-src 'self'"), "{csp}");
    assert!(
        !csp.contains("unsafe-eval") && !csp.contains("script-src 'self' 'unsafe-inline'"),
        "script execution must stay locked down: {csp}"
    );
    assert_eq!(
        headers.get(header::X_CONTENT_TYPE_OPTIONS).unwrap(),
        "nosniff"
    );
    assert_eq!(headers.get(header::REFERRER_POLICY).unwrap(), "same-origin");
    assert_eq!(
        headers.get("cross-origin-opener-policy").unwrap(),
        "same-origin"
    );
    assert_eq!(headers.get(header::X_FRAME_OPTIONS).unwrap(), "DENY");
    assert!(
        headers.get("strict-transport-security").is_none(),
        "HSTS belongs at the TLS proxy, not the app"
    );
}

#[tokio::test]
async fn spa_api_and_image_responses_carry_security_headers() {
    let fake = start_fake_image();
    let mut app = TestApp::new(&fake.base_url).await;

    let (status, headers, _) = app.call("GET", "/", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_security_headers(&headers);
    assert!(
        headers
            .get(header::CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );

    let (status, headers, _) = app.call("GET", "/assets/app.js", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_security_headers(&headers);

    let (status, headers, _) = app.call("GET", "/api/healthz", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_security_headers(&headers);

    // Error responses share the same middleware.
    let (status, headers, _) = app.call("GET", "/api/kits", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_security_headers(&headers);

    app.register().await;
    let (status, headers, body) = app
        .call("GET", "/api/catalog/image/set/10305-1", None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body.is_empty());
    assert_security_headers(&headers);
}
