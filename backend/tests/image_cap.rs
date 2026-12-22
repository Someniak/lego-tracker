//! Image fetches are size-capped before storage, including gzip-expanded bodies.
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use lego_tracker::images::MAX_IMAGE_BYTES;
use lego_tracker::integrations::Registry;
use lego_tracker::{api, images, state};

struct Fake {
    base_url: String,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.handle.take();
    }
}

fn start_fake(headers: Vec<(String, String)>, body: Vec<u8>) -> Fake {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().unwrap().port();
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
            let mut response_headers = String::from("HTTP/1.1 200 OK\r\n");
            for (name, value) in &headers {
                response_headers.push_str(&format!("{name}: {value}\r\n"));
            }
            response_headers.push_str(&format!(
                "Content-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            ));
            let _ = stream.write_all(response_headers.as_bytes());
            let _ = stream.write_all(&body);
            let _ = stream.flush();
        }
    });
    Fake {
        base_url: format!("http://127.0.0.1:{port}"),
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
        let url = format!("sqlite://{}", dir.path().join("images.db").display());
        let db = state::connect(&url).await.expect("connect");
        let app_state = state::AppState {
            db: db.clone(),
            config: Arc::new(state::Config::from_env()),
            providers: Registry::new(vec![]),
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
                    "email": "images@example.com",
                    "name": "Images",
                    "password": "bricks-bricks"
                })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED);
    }
}

#[tokio::test]
async fn an_oversized_image_is_rejected_and_not_stored() {
    let body = vec![0u8; MAX_IMAGE_BYTES + 1];
    let fake = start_fake(vec![("Content-Type".into(), "image/png".into())], body);
    let mut app = TestApp::new(&fake.base_url).await;
    app.register().await;

    let (status, err) = app
        .call("GET", "/api/catalog/image/set/10305-1", None)
        .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "{err}");
    assert_eq!(err["error"]["code"], "image_unavailable");

    let (count, bytes) = images::stats(&app.db).await.expect("stats");
    assert_eq!(count, 0, "oversized image must not enter the cache");
    assert_eq!(bytes, 0);

    // It is treated as a transient failure, not a permanent miss: no row at all.
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM images")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(rows, 0);
}

#[tokio::test]
async fn a_gzip_expanded_oversized_image_is_rejected_before_storing() {
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::io::Write as _;

    let expanded = vec![0u8; MAX_IMAGE_BYTES + 4096];
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(&expanded).expect("compress");
    let compressed = encoder.finish().expect("finish gzip");
    assert!(
        compressed.len() < MAX_IMAGE_BYTES,
        "the compressed body must be under the limit to exercise expansion protection"
    );

    let fake = start_fake(
        vec![
            ("Content-Type".into(), "image/png".into()),
            ("Content-Encoding".into(), "gzip".into()),
        ],
        compressed,
    );
    let mut app = TestApp::new(&fake.base_url).await;
    app.register().await;

    let (status, err) = app
        .call("GET", "/api/catalog/image/set/10305-1", None)
        .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "{err}");
    assert_eq!(err["error"]["code"], "image_unavailable");

    let (count, bytes) = images::stats(&app.db).await.expect("stats");
    assert_eq!(count, 0, "gzip-expanded image must not enter the cache");
    assert_eq!(bytes, 0);
}
