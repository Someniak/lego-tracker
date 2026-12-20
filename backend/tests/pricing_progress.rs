//! End-to-end tests for live full-rescan progress (`GET /api/pricing/refresh-status`).
//!
//! The fake price source blocks on a per-set gate, so the test can inspect the
//! status endpoint while a rescan is genuinely in flight, then release one set
//! at a time and check how each outcome is counted.
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use lego_tracker::error::{ApiResult, ServiceError};
use lego_tracker::integrations::Provider;
use lego_tracker::integrations::Registry;
use lego_tracker::integrations::model::{Quote, SourceValue};
use lego_tracker::{api, state};

// ---------------------------------------------------------------- fake source

/// Blocks every quote request until the test releases that set's gate, then
/// returns a refreshed, unpriced, or failed outcome by set number.
struct SlowSource {
    entered: tokio::sync::mpsc::UnboundedSender<String>,
    releases: Mutex<HashMap<String, std::sync::mpsc::Receiver<()>>>,
}

impl Provider for SlowSource {
    fn id(&self) -> &'static str {
        "slow"
    }

    fn label(&self) -> &'static str {
        "Slow Source"
    }

    fn supports_prices(&self) -> bool {
        true
    }

    fn fetch_quote(&self, normalized_set_number: &str, _set_name: &str) -> ApiResult<Quote> {
        let _ = self.entered.send(normalized_set_number.to_string());
        let receiver = self
            .releases
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(normalized_set_number)
            .unwrap_or_else(|| panic!("no gate for {normalized_set_number}"));
        receiver.recv().expect("the test released the set");

        match normalized_set_number {
            "10001-1" => Ok(Quote {
                sealed_cents: Some(36_200),
                opened_cents: Some(38_700),
                sealed_values: vec![SourceValue::new("slow", "Slow Source", 36_200)],
                opened_values: vec![SourceValue::new("slow", "Slow Source", 38_700)],
                intro_cents: Some(39_999),
                ..Quote::default()
            }),
            "10002-1" => Ok(Quote {
                intro_cents: Some(39_999),
                ..Quote::default()
            }),
            "10003-1" => Err(ServiceError::domain(
                "price_unavailable",
                "Simulated source refusal.",
                StatusCode::BAD_GATEWAY,
            )),
            other => panic!("unexpected set number {other}"),
        }
    }
}

fn slow_source(
    sets: &[&str],
) -> (
    Arc<SlowSource>,
    tokio::sync::mpsc::UnboundedReceiver<String>,
    HashMap<String, std::sync::mpsc::Sender<()>>,
) {
    let (entered, entered_rx) = tokio::sync::mpsc::unbounded_channel();
    let mut releases = HashMap::new();
    let mut senders = HashMap::new();
    for set in sets {
        let (tx, rx) = std::sync::mpsc::channel();
        releases.insert(format!("{set}-1"), rx);
        senders.insert(format!("{set}-1"), tx);
    }
    (
        Arc::new(SlowSource {
            entered,
            releases: Mutex::new(releases),
        }),
        entered_rx,
        senders,
    )
}

// -------------------------------------------------------------------- the app

struct TestApp {
    router: axum::Router,
    cookie: Option<String>,
    db: sqlx::SqlitePool,
    _db: tempfile::TempDir,
}

impl TestApp {
    async fn new(providers: Vec<Arc<dyn Provider>>) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("pricing-progress.db");
        let url = format!("sqlite://{}", path.display());
        let db = state::connect(&url).await.expect("connect");

        let app_state = state::AppState {
            db: db.clone(),
            config: std::sync::Arc::new(state::Config::from_env()),
            providers: Registry::new(providers),
            images: lego_tracker::images::Sources::fixed("http://127.0.0.1:1"),
            key_locks: state::KeyedLocks::default(),
            rescans: state::RescanGuard::default(),
            login_limiter: state::LoginLimiter::default(),
        };

        Self {
            router: api::router(app_state),
            cookie: None,
            db,
            _db: dir,
        }
    }

    async fn call(&mut self, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let (status, value, set_cookie) = send(
            self.router.clone(),
            self.cookie.as_deref(),
            method,
            path,
            body,
        )
        .await;
        if let Some(pair) = set_cookie {
            self.cookie = if pair.ends_with('=') {
                None
            } else {
                Some(pair)
            };
        }
        (status, value)
    }

    async fn register(&mut self) {
        let (status, body) = self
            .call(
                "POST",
                "/api/auth/register",
                Some(json!({
                    "email": "first@example.com",
                    "name": "First",
                    "password": "bricks-bricks"
                })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
    }

    async fn login(&mut self, email: &str) {
        let (status, body) = self
            .call(
                "POST",
                "/api/auth/login",
                Some(json!({ "email": email, "password": "bricks-bricks" })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    async fn own(&mut self, set_number: &str) {
        let (status, kit) = self
            .call(
                "POST",
                "/api/kits",
                Some(json!({
                    "set_number": set_number,
                    "name": format!("Set {set_number}"),
                    "theme": "Icons",
                    "release_year": 2022,
                    "piece_count": 4514,
                    "minifig_count": 22,
                    "retail_price_cents": 39_999,
                    "notes": ""
                })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "kit {set_number}: {kit}");
        let id = kit["id"].as_i64().unwrap();
        let (status, copy) = self
            .call(
                "POST",
                &format!("/api/kits/{id}/copies"),
                Some(json!({ "condition": "sealed", "quantity": 2 })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "copy: {copy}");
    }
}

async fn send(
    router: axum::Router,
    cookie: Option<&str>,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value, Option<String>) {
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
    let response = router.oneshot(request).await.expect("response");
    let set_cookie = response
        .headers()
        .get("set-cookie")
        .and_then(|raw| raw.to_str().ok())
        .map(|raw| raw.split(';').next().unwrap_or("").to_string());
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, value, set_cookie)
}

fn spawn_rescan(app: &TestApp) -> tokio::task::JoinHandle<(StatusCode, Value)> {
    let router = app.router.clone();
    let cookie = app.cookie.clone().expect("cookie");
    tokio::spawn(async move {
        let (status, value, _) =
            send(router, Some(&cookie), "POST", "/api/pricing/refresh", None).await;
        (status, value)
    })
}

async fn wait_for_completed(app: &mut TestApp, completed: i64) -> Value {
    for _ in 0..300 {
        let (status, progress) = app.call("GET", "/api/pricing/refresh-status", None).await;
        assert_eq!(status, StatusCode::OK, "{progress}");
        if progress["completed"] == completed {
            return progress;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("rescan did not reach {completed} completed sets");
}

// -------------------------------------------------------------------- tests

#[tokio::test]
async fn full_rescan_exposes_live_progress_and_outcome_counts() {
    let (source, mut entered, release) = slow_source(&["10001", "10002", "10003"]);
    let mut app = TestApp::new(vec![source]).await;
    app.register().await;
    for set in ["10001", "10002", "10003"] {
        app.own(set).await;
    }

    let rescan = spawn_rescan(&app);

    // All three sets run concurrently, so all three source lookups are in flight.
    let mut entered_sets = Vec::new();
    for _ in 0..3 {
        entered_sets.push(entered.recv().await.expect("entered"));
    }
    entered_sets.sort();
    assert_eq!(
        entered_sets,
        vec![
            "10001-1".to_string(),
            "10002-1".to_string(),
            "10003-1".to_string()
        ]
    );

    let (status, progress) = app.call("GET", "/api/pricing/refresh-status", None).await;
    assert_eq!(status, StatusCode::OK, "{progress}");
    assert_eq!(progress["running"], true);
    assert_eq!(progress["total"], 3);
    assert_eq!(progress["completed"], 0);
    assert_eq!(progress["refreshed"], 0);
    assert_eq!(progress["unpriced"], 0);
    assert_eq!(progress["failed"], 0);
    assert_eq!(progress["current_set"], "10001");
    assert_eq!(
        progress["active_sets"],
        json!([
            { "set_number": "10001", "name": "Set 10001" },
            { "set_number": "10002", "name": "Set 10002" },
            { "set_number": "10003", "name": "Set 10003" }
        ])
    );
    // The UI can name the API being queried and how many lookups are active.
    assert_eq!(progress["sources"].as_array().unwrap().len(), 1);
    assert_eq!(progress["sources"][0]["label"], "Slow Source");
    assert_eq!(progress["sources"][0]["active"], 3);
    assert_eq!(progress["sources"][0]["queried"], 3);

    // Let 10001 finish as refreshed; two concurrent sets remain in flight.
    release["10001-1"].send(()).unwrap();
    let progress = wait_for_completed(&mut app, 1).await;
    assert_eq!(progress["running"], true);
    assert_eq!(progress["refreshed"], 1);
    assert_eq!(progress["unpriced"], 0);
    assert_eq!(progress["failed"], 0);
    assert_eq!(progress["current_set"], "10002");
    assert_eq!(
        progress["active_sets"],
        json!([
            { "set_number": "10002", "name": "Set 10002" },
            { "set_number": "10003", "name": "Set 10003" }
        ])
    );
    assert_eq!(progress["sources"][0]["active"], 2);

    // Let the failing set finish out of order; 10002 is still in flight.
    release["10003-1"].send(()).unwrap();
    let progress = wait_for_completed(&mut app, 2).await;
    assert_eq!(progress["refreshed"], 1);
    assert_eq!(progress["unpriced"], 0);
    assert_eq!(progress["failed"], 1);
    assert_eq!(progress["current_set"], "10002");
    assert_eq!(
        progress["active_sets"],
        json!([{ "set_number": "10002", "name": "Set 10002" }])
    );

    // Let 10002 finish as unpriced and finish the run. The existing report shape is unchanged.
    release["10002-1"].send(()).unwrap();
    let (status, report) = rescan.await.expect("join");
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report["total"], 3);
    assert_eq!(report["refreshed"], 1);
    assert_eq!(report["unpriced"], 1);
    assert_eq!(report["failed"].as_array().unwrap().len(), 1);
    assert_eq!(report["failed"][0]["set_number"], "10003");

    // Status is cleared once the run finishes.
    let (status, progress) = app.call("GET", "/api/pricing/refresh-status", None).await;
    assert_eq!(status, StatusCode::OK, "{progress}");
    assert_eq!(progress["running"], false);
    assert_eq!(progress["total"], 0);
    assert_eq!(progress["completed"], 0);
    assert_eq!(progress["refreshed"], 0);
    assert_eq!(progress["unpriced"], 0);
    assert_eq!(progress["failed"], 0);
    assert_eq!(progress["current_set"], Value::Null);
    assert_eq!(progress["active_sets"], json!([]));
    assert_eq!(progress["sources"], json!([]));
}

#[tokio::test]
async fn refresh_status_is_owner_scoped_and_requires_a_session() {
    let (source, mut entered, release) = slow_source(&["10001", "10002"]);
    let mut app = TestApp::new(vec![source]).await;

    // Unauthenticated status is refused like every other pricing route.
    let (status, body, _) = send(
        app.router.clone(),
        None,
        "GET",
        "/api/pricing/refresh-status",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["error"]["code"], "not_authenticated");

    app.register().await;
    app.own("10001").await;
    app.own("10002").await;
    let first_cookie = app.cookie.clone().expect("first cookie");

    let rescan = spawn_rescan(&app);
    // Both sets enter concurrently; wait for both before inspecting status.
    let mut entered_sets = vec![
        entered.recv().await.expect("first entered"),
        entered.recv().await.expect("second entered"),
    ];
    entered_sets.sort();
    assert_eq!(
        entered_sets,
        vec!["10001-1".to_string(), "10002-1".to_string()]
    );

    // A second owner sees no running scan of their own while the first is busy.
    let hash = lego_tracker::auth::hash_password("bricks-bricks").unwrap();
    sqlx::query("INSERT INTO users (email, name, password_hash, created_at) VALUES (?, ?, ?, ?)")
        .bind("second@example.com")
        .bind("Second")
        .bind(&hash)
        .bind(chrono::Utc::now().to_rfc3339())
        .execute(&app.db)
        .await
        .unwrap();
    app.cookie = None;
    app.login("second@example.com").await;
    let (status, second) = app.call("GET", "/api/pricing/refresh-status", None).await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(second["running"], false);
    assert_eq!(second["total"], 0);
    assert_eq!(second["completed"], 0);
    assert_eq!(second["refreshed"], 0);
    assert_eq!(second["unpriced"], 0);
    assert_eq!(second["failed"], 0);
    assert_eq!(second["current_set"], Value::Null);
    assert_eq!(second["active_sets"], json!([]));
    assert_eq!(second["sources"], json!([]));

    // The first owner's own status still reports the in-flight scan.
    let (status, first, _) = send(
        app.router.clone(),
        Some(&first_cookie),
        "GET",
        "/api/pricing/refresh-status",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["running"], true);
    assert_eq!(first["total"], 2);
    assert_eq!(first["completed"], 0);
    assert_eq!(first["current_set"], "10001");
    assert_eq!(
        first["active_sets"],
        json!([
            { "set_number": "10001", "name": "Set 10001" },
            { "set_number": "10002", "name": "Set 10002" }
        ])
    );

    // Release both sets so the scan finishes cleanly.
    release["10001-1"].send(()).unwrap();
    release["10002-1"].send(()).unwrap();
    let (status, report) = rescan.await.expect("join");
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report["total"], 2);
    assert_eq!(report["refreshed"], 1);
    assert_eq!(report["unpriced"], 1);
}
