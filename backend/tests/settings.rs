//! In-app settings HTTP contract: session required, secrets are write-only,
//! empty secret fields clear the app override, and saved credentials reload the
//! live provider registry without a restart.
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::SqlitePool;
use tower::ServiceExt;

use lego_tracker::integrations::Registry;
use lego_tracker::{api, services, state};

struct TestApp {
    router: Router,
    cookie: Option<String>,
    db: SqlitePool,
    _dir: tempfile::TempDir,
}

impl TestApp {
    async fn new(providers: Registry) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let url = format!("sqlite://{}", dir.path().join("test.db").display());
        let db = state::connect(&url).await.expect("connect");
        let state = state::AppState {
            db: db.clone(),
            config: Arc::new(state::Config::from_env()),
            providers: providers.clone(),
            images: lego_tracker::images::Sources::from_env(),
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
    ) -> (StatusCode, Value, String) {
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
        let raw = String::from_utf8_lossy(&bytes).to_string();
        let value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, value, raw)
    }

    async fn register_and_login(&mut self) {
        let (status, _, _) = self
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
        assert_eq!(status, StatusCode::CREATED);
    }
}

#[tokio::test]
async fn settings_require_a_session() {
    let mut app = TestApp::new(Registry::new(Vec::new())).await;

    let (status, body, _) = app.call("GET", "/api/settings", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "not_authenticated");

    let (status, _, _) = app
        .call(
            "PUT",
            "/api/settings",
            Some(json!({ "brickowl_country": "BE" })),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn get_reports_statuses_without_exposing_secret_values() {
    let mut app = TestApp::new(Registry::new(Vec::new())).await;
    app.register_and_login().await;

    let (status, body, raw) = app.call("GET", "/api/settings", None).await;
    assert_eq!(status, StatusCode::OK);

    // Only status booleans/sources, never a value field for any credential.
    for key in [
        "brickset_api_keys",
        "rebrickable_api_key",
        "brickowl_api_key",
        "bricklink_consumer_key",
        "bricklink_consumer_secret",
        "bricklink_token_value",
        "bricklink_token_secret",
    ] {
        let status = &body[key];
        assert!(
            status.get("configured").is_some(),
            "{key} must expose configured"
        );
        assert!(status.get("source").is_some(), "{key} must expose source");
        assert!(
            status.get("value").is_none(),
            "{key} must never expose a value"
        );
    }
    assert!(body["brickset_api_keys"]["count"].is_u64());
    assert!(body["brickset_public_prices"].is_boolean());
    assert!(body["brickset_public_gap_ms"].is_u64());
    assert!(body["brickowl_country"].is_string());
    assert!(!raw.contains("secret-sentinel"));
}

#[tokio::test]
async fn put_stores_secrets_write_only_and_clears_them_on_blank() {
    let mut app = TestApp::new(Registry::new(Vec::new())).await;
    app.register_and_login().await;

    let (status, updated, raw) = app
        .call(
            "PUT",
            "/api/settings",
            Some(json!({
                "rebrickable_api_key": "  rebrick-secret  ",
                "brickowl_api_key": "brickowl-secret",
                "bricklink_consumer_key": "consumer-key-secret",
                "bricklink_consumer_secret": "consumer-secret-sentinel",
                "bricklink_token_value": "token-value-secret",
                "bricklink_token_secret": "token-secret-sentinel",
                "brickset_api_keys": "key-one, key-two\nkey-one; key-three"
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert!(!raw.contains("rebrick-secret"));
    assert!(!raw.contains("secret-sentinel"));
    assert!(!raw.contains("key-one"));
    assert_eq!(updated["rebrickable_api_key"]["configured"], true);
    assert_eq!(updated["rebrickable_api_key"]["source"], "app");
    assert_eq!(updated["brickowl_api_key"]["source"], "app");
    assert_eq!(updated["bricklink_consumer_secret"]["source"], "app");
    assert_eq!(updated["bricklink_token_secret"]["source"], "app");
    assert_eq!(updated["brickset_api_keys"]["configured"], true);
    assert_eq!(updated["brickset_api_keys"]["source"], "app");
    assert_eq!(updated["brickset_api_keys"]["count"], 3);

    // A later GET never reads the secrets back, and the effective settings
    // carry the trimmed values.
    let (status, fetched, raw) = app.call("GET", "/api/settings", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!raw.contains("secret-sentinel"));
    assert!(!raw.contains("key-three"));
    assert_eq!(fetched["brickset_api_keys"]["count"], 3);
    let effective = services::settings::provider_settings(&app.db)
        .await
        .expect("effective settings");
    assert_eq!(effective.rebrickable_api_key, "rebrick-secret");
    assert_eq!(
        effective.brickset_api_keys,
        vec!["key-one", "key-two", "key-three"]
    );

    // An absent field stays unchanged, while an empty secret deletes the app
    // override and falls back to the environment (or none).
    let (status, cleared, raw) = app
        .call(
            "PUT",
            "/api/settings",
            Some(json!({
                "rebrickable_api_key": "",
                "brickset_api_keys": "   "
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{cleared}");
    assert!(!raw.contains("secret-sentinel"));
    assert_ne!(cleared["rebrickable_api_key"]["source"], "app");
    assert_ne!(cleared["brickset_api_keys"]["source"], "app");
    assert_eq!(cleared["brickowl_api_key"]["source"], "app");
    let effective = services::settings::provider_settings(&app.db)
        .await
        .expect("effective settings");
    assert_eq!(
        effective.rebrickable_api_key,
        lego_tracker::integrations::ProviderSettings::from_env().rebrickable_api_key
    );
}

#[tokio::test]
async fn put_updates_non_secret_options_and_rejects_zero_gap() {
    let mut app = TestApp::new(Registry::new(Vec::new())).await;
    app.register_and_login().await;

    let (status, updated, _) = app
        .call(
            "PUT",
            "/api/settings",
            Some(json!({
                "brickset_public_prices": true,
                "brickset_public_gap_ms": 4500,
                "brickowl_country": "be"
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["brickset_public_prices"], true);
    assert_eq!(updated["brickset_public_gap_ms"], 4500);
    assert_eq!(updated["brickowl_country"], "be");

    // Empty country stores an explicit app override that disables the env value.
    let (status, updated, _) = app
        .call(
            "PUT",
            "/api/settings",
            Some(json!({ "brickowl_country": "  " })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["brickowl_country"], "");

    // Optional endpoint overrides are returned when set and cleared back to the
    // default (`null` or an environment override) when sent blank.
    let (status, updated, _) = app
        .call(
            "PUT",
            "/api/settings",
            Some(json!({
                "brickset_public_base_url": "http://127.0.0.1:9000/sets/",
                "image_base_url": "http://127.0.0.1:9001",
                "brickowl_fx_url": "http://127.0.0.1:9002/fx.xml"
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        updated["brickset_public_base_url"],
        "http://127.0.0.1:9000/sets"
    );
    assert_eq!(updated["image_base_url"], "http://127.0.0.1:9001");
    assert_eq!(updated["brickowl_fx_url"], "http://127.0.0.1:9002/fx.xml");
    let effective = services::settings::provider_settings(&app.db)
        .await
        .expect("effective settings");
    assert_eq!(
        effective.brickset_public_base_url.as_deref(),
        Some("http://127.0.0.1:9000/sets")
    );
    assert_eq!(
        effective.image_base_url.as_deref(),
        Some("http://127.0.0.1:9001")
    );

    let (status, cleared, _) = app
        .call(
            "PUT",
            "/api/settings",
            Some(json!({
                "brickset_public_base_url": "",
                "image_base_url": "",
                "brickowl_fx_url": ""
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_ne!(
        cleared["brickset_public_base_url"],
        "http://127.0.0.1:9000/sets"
    );
    assert_ne!(cleared["image_base_url"], "http://127.0.0.1:9001");
    assert_ne!(cleared["brickowl_fx_url"], "http://127.0.0.1:9002/fx.xml");

    // A zero gap is rejected before any field is written.
    let (status, body, _) = app
        .call(
            "PUT",
            "/api/settings",
            Some(json!({
                "brickowl_country": "FR",
                "brickset_public_gap_ms": 0
            })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], "invalid_setting");
    let (_, fetched, _) = app.call("GET", "/api/settings", None).await;
    assert_eq!(fetched["brickowl_country"], "");
    assert_eq!(fetched["brickset_public_gap_ms"], 4500);
}

#[tokio::test]
async fn saved_credentials_reload_the_live_registry_for_existing_clones() {
    let registry = Registry::new(Vec::new());
    let clone = registry.clone();
    let mut app = TestApp::new(registry).await;
    app.register_and_login().await;

    let (status, _, _) = app
        .call(
            "PUT",
            "/api/settings",
            Some(json!({
                "rebrickable_api_key": "rebrickable-live-key",
                "brickowl_api_key": "brickowl-live-key"
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        clone
            .catalog()
            .configured_names()
            .contains(&"rebrickable-api")
    );
    assert!(clone.prices().configured_names().contains(&"brickowl-api"));

    // Clearing falls back to whatever the environment provides, and the live
    // registry is rebuilt again from that effective configuration.
    let (status, cleared, _) = app
        .call(
            "PUT",
            "/api/settings",
            Some(json!({
                "rebrickable_api_key": "",
                "brickowl_api_key": ""
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_ne!(cleared["rebrickable_api_key"]["source"], "app");
    assert_ne!(cleared["brickowl_api_key"]["source"], "app");
    let env = lego_tracker::integrations::ProviderSettings::from_env();
    assert_eq!(
        clone
            .catalog()
            .configured_names()
            .contains(&"rebrickable-api"),
        !env.rebrickable_api_key.is_empty()
    );
    assert_eq!(
        clone.prices().configured_names().contains(&"brickowl-api"),
        !env.brickowl_api_key.is_empty()
    );
}
