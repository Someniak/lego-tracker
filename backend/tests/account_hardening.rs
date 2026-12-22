//! Account hardening: single-account registration race, password cap, and one
//! email normalizer shared by storage, authentication and the login throttle.
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use lego_tracker::services::accounts::{self, MAX_PASSWORD_LEN};
use lego_tracker::{api, models, state};

/// A throwaway app: own database file and own cookie jar.
struct TestApp {
    router: axum::Router,
    cookie: Option<String>,
    db: sqlx::SqlitePool,
    _db: tempfile::TempDir,
}

impl TestApp {
    async fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("auth.db");
        let url = format!("sqlite://{}", path.display());
        let db = state::connect(&url).await.expect("connect");
        let state = state::AppState {
            db: db.clone(),
            config: std::sync::Arc::new(state::Config::from_env()),
            providers: lego_tracker::integrations::Registry::from_env(),
            images: lego_tracker::images::Sources::from_env(),
            key_locks: state::KeyedLocks::default(),
            rescans: state::RescanGuard::default(),
            login_limiter: state::LoginLimiter::default(),
        };
        Self {
            router: api::router(state),
            cookie: None,
            db,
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
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, value)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_registration_creates_exactly_one_account() {
    let dir = tempfile::tempdir().expect("temp dir");
    let url = format!("sqlite://{}", dir.path().join("race.db").display());
    let db = state::connect(&url).await.expect("connect");

    let registration = |email: &'static str| {
        accounts::register(
            &db,
            models::RegisterIn {
                email: email.to_string(),
                name: "Collector".into(),
                password: "bricks-bricks".into(),
            },
        )
    };

    // All four race past the pre-check and hash concurrently before inserting.
    let results = tokio::join!(
        registration("one@example.com"),
        registration("two@example.com"),
        registration("three@example.com"),
        registration("four@example.com"),
    );

    let mut created = Vec::new();
    let mut refused = 0;
    for result in [results.0, results.1, results.2, results.3] {
        match result {
            Ok(user) => created.push(user),
            Err(err) => {
                assert_eq!(err.code(), "forbidden", "unexpected error: {err}");
                assert_eq!(err.status(), StatusCode::FORBIDDEN);
                refused += 1;
            }
        }
    }

    assert_eq!(created.len(), 1, "exactly one registration may win");
    assert_eq!(refused, 3);
    assert_eq!(accounts::count_users(&db).await.unwrap(), 1);

    let emails: Vec<String> = sqlx::query_scalar("SELECT email FROM users")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(emails, vec![created[0].email.clone()]);
}

#[tokio::test]
async fn bootstrap_rejects_the_example_placeholder_password() {
    let dir = tempfile::tempdir().expect("temp dir");
    let url = format!("sqlite://{}", dir.path().join("bootstrap.db").display());
    let db = state::connect(&url).await.expect("connect");
    let credentials = accounts::BootstrapCredentials {
        email: "owner@example.com".into(),
        password: accounts::BOOTSTRAP_PLACEHOLDER_PASSWORD.into(),
        name: "Owner".into(),
    };

    let err = accounts::bootstrap(&db, Some(&credentials))
        .await
        .expect_err("the example placeholder must be rejected");
    assert_eq!(err.code(), "bootstrap_placeholder_password");
    assert!(
        err.message().contains("BOOTSTRAP_PASSWORD"),
        "clear error should name the setting: {}",
        err.message()
    );
    assert_eq!(
        accounts::count_users(&db).await.unwrap(),
        0,
        "no account may be created with the placeholder password"
    );
}

#[tokio::test]
async fn registration_rejects_an_overlong_password_before_creating_an_account() {
    let mut app = TestApp::new().await;
    let password = "x".repeat(MAX_PASSWORD_LEN + 1);

    let (status, err) = app
        .call(
            "POST",
            "/api/auth/register",
            Some(json!({
                "email": "collector@example.com",
                "name": "Collector",
                "password": password
            })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert_eq!(err["error"]["code"], "password_too_long");

    // Nothing was hashed or inserted, so registration is still open.
    assert_eq!(accounts::count_users(&app.db).await.unwrap(), 0);
    let (_, open) = app.call("GET", "/api/auth/registration-open", None).await;
    assert_eq!(open["open"], true);
}

#[tokio::test]
async fn login_rejects_an_overlong_email_and_an_oversized_body_before_throttling() {
    let mut app = TestApp::new().await;

    let overlong = format!("{}@example.com", "z".repeat(300));
    let (status, err) = app
        .call(
            "POST",
            "/api/auth/login",
            Some(json!({"email": overlong, "password": "wrong-password"})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert_eq!(err["error"]["code"], "invalid_email");

    let huge = format!("{}@example.com", "z".repeat(1_500_000));
    let (status, _) = app
        .call(
            "POST",
            "/api/auth/login",
            Some(json!({"email": huge, "password": "wrong-password"})),
        )
        .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_failed_logins_cannot_bypass_the_throttle() {
    let mut app = TestApp::new().await;
    let (status, user) = app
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
    assert_eq!(status, StatusCode::CREATED, "{user}");
    let router = app.router.clone();

    let request = || {
        Request::builder()
            .method("POST")
            .uri("/api/auth/login")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({"email": "collector@example.com", "password": "wrong-password"}).to_string(),
            ))
            .unwrap()
    };

    let mut handles = Vec::new();
    for _ in 0..10 {
        let router = router.clone();
        let request = request();
        handles.push(tokio::spawn(async move {
            router.oneshot(request).await.expect("response").status()
        }));
    }

    let mut unauthorized = 0;
    let mut throttled = 0;
    for handle in handles {
        match handle.await.expect("login task") {
            StatusCode::UNAUTHORIZED => unauthorized += 1,
            StatusCode::TOO_MANY_REQUESTS => throttled += 1,
            other => panic!("unexpected login status: {other}"),
        }
    }
    assert_eq!(unauthorized, 5, "only five credential checks may run");
    assert_eq!(
        throttled, 5,
        "the rest of the burst must be rejected up front"
    );
}

#[tokio::test]
async fn login_rejects_an_overlong_password_for_known_and_unknown_emails() {
    let mut app = TestApp::new().await;
    sqlx::query("INSERT INTO users (email, name, password_hash, created_at) VALUES (?, ?, ?, ?)")
        .bind("owner@example.com")
        .bind("Owner")
        .bind("unused-hash")
        .bind(chrono::Utc::now().to_rfc3339())
        .execute(&app.db)
        .await
        .unwrap();

    let password = "x".repeat(MAX_PASSWORD_LEN + 1);
    for email in ["owner@example.com", "nobody@example.com"] {
        let (status, err) = app
            .call(
                "POST",
                "/api/auth/login",
                Some(json!({"email": email, "password": password})),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{email}: {err}");
        assert_eq!(err["error"]["code"], "password_too_long");
    }
}

#[tokio::test]
async fn email_normalization_is_shared_by_auth_and_the_login_throttle() {
    let mut app = TestApp::new().await;

    // Register with non-ASCII case; the canonical stored form is Unicode-lowercased.
    let (status, user) = app
        .call(
            "POST",
            "/api/auth/register",
            Some(json!({
                "email": "ÜSER@Example.COM",
                "name": "Owner",
                "password": "bricks-bricks"
            })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{user}");
    assert_eq!(user["email"], "üser@example.com");

    // Logout, then log in with a different case spelling of the stored address.
    let (status, _) = app.call("POST", "/api/auth/logout", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, user) = app
        .call(
            "POST",
            "/api/auth/login",
            Some(json!({"email": "ÜSER@EXAMPLE.COM", "password": "bricks-bricks"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{user}");
    assert_eq!(user["email"], "üser@example.com");

    let (status, _) = app.call("POST", "/api/auth/logout", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // Failures spread across case variants must share one throttle key: if the
    // limiter used ASCII lowercasing, the two non-ASCII spellings would split.
    for email in [
        "ÜSER@example.com",
        "üSER@Example.com",
        "üser@EXAMPLE.COM",
        "ÜSER@Example.COM",
        "üSER@example.com",
    ] {
        let (status, err) = app
            .call(
                "POST",
                "/api/auth/login",
                Some(json!({"email": email, "password": "wrong-password"})),
            )
            .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{email}: {err}");
    }

    let (status, err) = app
        .call(
            "POST",
            "/api/auth/login",
            Some(json!({"email": "üser@EXAMPLE.com", "password": "bricks-bricks"})),
        )
        .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{err}");
    assert_eq!(err["error"]["code"], "too_many_attempts");
}
