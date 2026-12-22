//! Phase 2 input bounds: numeric/configuration limits reject absurd values
//! before persistence, and password length is character-based.
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::SqlitePool;
use tower::ServiceExt;

use lego_tracker::integrations::Registry;
use lego_tracker::integrations::settings::MAX_BRICKSET_PUBLIC_GAP_MS;
use lego_tracker::services::limits::{
    MAX_COPY_QUANTITY, MAX_MINIFIG_COUNT, MAX_MONEY_CENTS, MAX_PIECE_COUNT,
};
use lego_tracker::services::settings::MAX_SECRET_LEN;
use lego_tracker::{api, state};

struct TestApp {
    router: Router,
    cookie: Option<String>,
    _db: SqlitePool,
    _dir: tempfile::TempDir,
}

impl TestApp {
    async fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let url = format!("sqlite://{}", dir.path().join("bounds.db").display());
        let db = state::connect(&url).await.expect("connect");
        let state = state::AppState {
            db: db.clone(),
            config: Arc::new(state::Config::from_env()),
            providers: Registry::new(Vec::new()),
            images: lego_tracker::images::Sources::from_env(),
            key_locks: state::KeyedLocks::default(),
            rescans: state::RescanGuard::default(),
            login_limiter: state::LoginLimiter::default(),
        };
        Self {
            router: api::router(state),
            cookie: None,
            _db: db,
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

    async fn register(&mut self, password: &str) -> (StatusCode, Value) {
        self.call(
            "POST",
            "/api/auth/register",
            Some(json!({
                "email": "bounds@example.com",
                "name": "Bounds",
                "password": password
            })),
        )
        .await
    }

    async fn register_and_login(&mut self) {
        let (status, user) = self.register("bricks-bricks").await;
        assert_eq!(status, StatusCode::CREATED, "{user}");
    }
}

#[tokio::test]
async fn copy_and_kit_numeric_bounds_are_enforced() {
    let mut app = TestApp::new().await;
    app.register_and_login().await;

    let (status, err) = app
        .call(
            "POST",
            "/api/kits",
            Some(json!({
                "set_number": "10305",
                "name": "Lion Knights' Castle",
                "piece_count": MAX_PIECE_COUNT + 1,
                "retail_price_cents": 1000
            })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert_eq!(err["error"]["code"], "invalid_numbers");

    let (status, err) = app
        .call(
            "POST",
            "/api/kits",
            Some(json!({
                "set_number": "10305",
                "name": "Lion Knights' Castle",
                "minifig_count": MAX_MINIFIG_COUNT + 1
            })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert_eq!(err["error"]["code"], "invalid_numbers");

    let (status, err) = app
        .call(
            "POST",
            "/api/kits",
            Some(json!({
                "set_number": "10305",
                "name": "Lion Knights' Castle",
                "retail_price_cents": MAX_MONEY_CENTS + 1
            })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert_eq!(err["error"]["code"], "invalid_numbers");

    let (status, kit) = app
        .call(
            "POST",
            "/api/kits",
            Some(json!({
                "set_number": "10305",
                "name": "Lion Knights' Castle",
                "piece_count": 4514,
                "retail_price_cents": 39999
            })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{kit}");
    let kit_id = kit["id"].as_i64().expect("kit id");

    let (status, err) = app
        .call(
            "POST",
            &format!("/api/kits/{kit_id}/copies"),
            Some(json!({"condition": "sealed", "quantity": MAX_COPY_QUANTITY + 1})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert_eq!(err["error"]["code"], "invalid_quantity");

    let (status, err) = app
        .call(
            "POST",
            &format!("/api/kits/{kit_id}/copies"),
            Some(json!({
                "condition": "sealed",
                "quantity": 1,
                "purchase_price_cents": MAX_MONEY_CENTS + 1
            })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert_eq!(err["error"]["code"], "invalid_numbers");

    let (status, copy) = app
        .call(
            "POST",
            &format!("/api/kits/{kit_id}/copies"),
            Some(json!({"condition": "sealed", "quantity": MAX_COPY_QUANTITY})),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{copy}");
    let copy_id = copy["id"].as_i64().expect("copy id");

    let (status, err) = app
        .call(
            "POST",
            &format!("/api/copies/{copy_id}/sell"),
            Some(json!({"sold_price_cents": MAX_MONEY_CENTS + 1})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert_eq!(err["error"]["code"], "invalid_numbers");
}

#[tokio::test]
async fn settings_gap_and_secret_bounds_are_enforced_before_writing() {
    let mut app = TestApp::new().await;
    app.register_and_login().await;

    for gap in [0, MAX_BRICKSET_PUBLIC_GAP_MS + 1] {
        let (status, err) = app
            .call(
                "PUT",
                "/api/settings",
                Some(json!({"brickset_public_gap_ms": gap})),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "gap {gap}: {err}");
        assert_eq!(err["error"]["code"], "invalid_setting");
    }

    let (status, err) = app
        .call(
            "PUT",
            "/api/settings",
            Some(json!({"rebrickable_api_key": "secret\nwith-control"})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert_eq!(err["error"]["code"], "invalid_setting");

    let (status, err) = app
        .call(
            "PUT",
            "/api/settings",
            Some(json!({"brickowl_api_key": "x".repeat(MAX_SECRET_LEN + 1)})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert_eq!(err["error"]["code"], "invalid_setting");

    // The Brickset key pool allows newline/comma/semicolon separators.
    let (status, body) = app
        .call(
            "PUT",
            "/api/settings",
            Some(json!({
                "brickset_public_gap_ms": MAX_BRICKSET_PUBLIC_GAP_MS,
                "brickset_api_keys": "key-one\nkey-two; key-three"
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["brickset_api_keys"]["count"], 3);
}

#[tokio::test]
async fn password_minimum_counts_characters_not_bytes() {
    let mut app = TestApp::new().await;

    let seven_multibyte = "é".repeat(7);
    let (status, err) = app.register(&seven_multibyte).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert_eq!(err["error"]["code"], "weak_password");

    let eight_multibyte = "é".repeat(8);
    let (status, user) = app.register(&eight_multibyte).await;
    assert_eq!(status, StatusCode::CREATED, "{user}");
}
