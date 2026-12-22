//! Password change: authenticated re-verification, shared policy, reuse
//! rejection, and session rotation/revocation.
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::SqlitePool;
use tower::ServiceExt;

use lego_tracker::{api, state};

const EMAIL: &str = "collector@example.com";
const OLD_PASSWORD: &str = "bricks-bricks";
const NEW_PASSWORD: &str = "fresh-bricks-456";

struct TestApp {
    router: Router,
    db: SqlitePool,
    _dir: tempfile::TempDir,
}

struct Reply {
    status: StatusCode,
    body: Value,
    set_cookie: Option<String>,
}

impl TestApp {
    async fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let url = format!("sqlite://{}", dir.path().join("password.db").display());
        let db = state::connect(&url).await.expect("connect");
        let state = state::AppState {
            db: db.clone(),
            config: Arc::new(state::Config::from_env()),
            providers: lego_tracker::integrations::Registry::from_env(),
            images: lego_tracker::images::Sources::from_env(),
            key_locks: state::KeyedLocks::default(),
            rescans: state::RescanGuard::default(),
            login_limiter: state::LoginLimiter::default(),
        };
        Self {
            router: api::router(state),
            db,
            _dir: dir,
        }
    }

    async fn call(
        &self,
        method: &str,
        path: &str,
        cookie: Option<&str>,
        body: Option<Value>,
    ) -> Reply {
        let mut builder = Request::builder().method(method).uri(path);
        if let Some(cookie) = cookie {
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
        let set_cookie = response
            .headers()
            .get("set-cookie")
            .and_then(|value| value.to_str().ok())
            .map(|raw| raw.split(';').next().unwrap_or("").to_string());
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply {
            status,
            body,
            set_cookie,
        }
    }

    async fn register(&self, password: &str) -> Reply {
        self.call(
            "POST",
            "/api/auth/register",
            None,
            Some(json!({
                "email": EMAIL,
                "name": "Collector",
                "password": password
            })),
        )
        .await
    }

    async fn login(&self, password: &str) -> Reply {
        self.call(
            "POST",
            "/api/auth/login",
            None,
            Some(json!({ "email": EMAIL, "password": password })),
        )
        .await
    }

    async fn change(&self, cookie: Option<&str>, current: &str, new: &str) -> Reply {
        self.call(
            "POST",
            "/api/auth/password",
            cookie,
            Some(json!({ "current_password": current, "new_password": new })),
        )
        .await
    }

    async fn me(&self, cookie: &str) -> Reply {
        self.call("GET", "/api/me", Some(cookie), None).await
    }
}

fn cookie(reply: &Reply) -> String {
    reply.set_cookie.clone().expect("expected Set-Cookie")
}

#[tokio::test]
async fn password_change_requires_an_authenticated_session() {
    let app = TestApp::new().await;
    let reply = app.change(None, OLD_PASSWORD, NEW_PASSWORD).await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{:?}", reply.body);
    assert_eq!(reply.body["error"]["code"], "not_authenticated");
}

#[tokio::test]
async fn wrong_current_password_is_rejected_without_changing_anything() {
    let app = TestApp::new().await;
    let registered = app.register(OLD_PASSWORD).await;
    assert_eq!(registered.status, StatusCode::CREATED);
    let session = cookie(&registered);

    let reply = app
        .change(Some(&session), "wrong-password", NEW_PASSWORD)
        .await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{:?}", reply.body);
    assert_eq!(reply.body["error"]["code"], "invalid_current_password");

    // The failed attempt neither revokes the session nor changes the password.
    assert_eq!(app.me(&session).await.status, StatusCode::OK);
    assert_eq!(
        app.login(NEW_PASSWORD).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(app.login(OLD_PASSWORD).await.status, StatusCode::OK);
}

#[tokio::test]
async fn weak_and_reused_passwords_are_rejected() {
    let app = TestApp::new().await;
    let registered = app.register(OLD_PASSWORD).await;
    assert_eq!(registered.status, StatusCode::CREATED);
    let session = cookie(&registered);

    let short = app.change(Some(&session), OLD_PASSWORD, "short").await;
    assert_eq!(short.status, StatusCode::BAD_REQUEST, "{:?}", short.body);
    assert_eq!(short.body["error"]["code"], "weak_password");

    // Seven Unicode characters are 14 bytes: the minimum is character-based.
    let multibyte_short = "é".repeat(7);
    let short = app
        .change(Some(&session), OLD_PASSWORD, &multibyte_short)
        .await;
    assert_eq!(short.status, StatusCode::BAD_REQUEST, "{:?}", short.body);
    assert_eq!(short.body["error"]["code"], "weak_password");

    let long = app
        .change(Some(&session), OLD_PASSWORD, &"x".repeat(129))
        .await;
    assert_eq!(long.status, StatusCode::BAD_REQUEST, "{:?}", long.body);
    assert_eq!(long.body["error"]["code"], "password_too_long");

    let reused = app.change(Some(&session), OLD_PASSWORD, OLD_PASSWORD).await;
    assert_eq!(reused.status, StatusCode::BAD_REQUEST, "{:?}", reused.body);
    assert_eq!(reused.body["error"]["code"], "password_reused");

    assert_eq!(app.me(&session).await.status, StatusCode::OK);
    assert_eq!(app.login(OLD_PASSWORD).await.status, StatusCode::OK);
}

#[tokio::test]
async fn successful_password_change_rotates_sessions_and_updates_login() {
    let app = TestApp::new().await;
    let registered = app.register(OLD_PASSWORD).await;
    assert_eq!(registered.status, StatusCode::CREATED);
    let first_session = cookie(&registered);

    let second_login = app.login(OLD_PASSWORD).await;
    assert_eq!(second_login.status, StatusCode::OK);
    let second_session = cookie(&second_login);
    assert_ne!(first_session, second_session);

    let changed = app
        .change(Some(&first_session), OLD_PASSWORD, NEW_PASSWORD)
        .await;
    assert_eq!(changed.status, StatusCode::NO_CONTENT, "{:?}", changed.body);
    let rotated = cookie(&changed);
    assert_ne!(
        rotated, first_session,
        "the current session must be rotated"
    );

    // Both the old cookie and the other session are revoked; the rotated one
    // works.
    for stale in [&first_session, &second_session] {
        let reply = app.me(stale).await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{:?}", reply.body);
    }
    assert_eq!(app.me(&rotated).await.status, StatusCode::OK);

    // Old credentials no longer work; the new password does.
    assert_eq!(
        app.login(OLD_PASSWORD).await.status,
        StatusCode::UNAUTHORIZED
    );
    let new_login = app.login(NEW_PASSWORD).await;
    assert_eq!(new_login.status, StatusCode::OK, "{:?}", new_login.body);
    assert_eq!(app.me(&cookie(&new_login)).await.status, StatusCode::OK);

    // The stored hash is the new password, not a plaintext copy.
    let hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE email = ?")
        .bind(EMAIL)
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_ne!(hash, NEW_PASSWORD);
    assert!(hash.starts_with("$argon2id$"));
}

#[tokio::test]
async fn password_change_rejects_an_oversized_body() {
    let app = TestApp::new().await;
    let registered = app.register(OLD_PASSWORD).await;
    assert_eq!(registered.status, StatusCode::CREATED);
    let session = cookie(&registered);

    let reply = app
        .change(Some(&session), OLD_PASSWORD, &"x".repeat(20_000))
        .await;
    assert_eq!(reply.status, StatusCode::PAYLOAD_TOO_LARGE);
}
