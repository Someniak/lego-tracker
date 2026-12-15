/** End-to-end tests over a real SQLite database and the real router.
 *
 * These are the tests that matter: the collection totals are a set of SQL
 * definitions, and the only way to know they agree with the list screens is to
 * drive both through HTTP and compare. Everything runs in-process against a
 * temp-file database, so there is no network and no shared state.
 */
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use lego_tracker::{api, services, state};

/// A throwaway app: own database file, own cookie jar (the client's job here is
/// just to carry `Set-Cookie` back, which `call` below does).
struct TestApp {
    router: axum::Router,
    cookie: Option<String>,
    db: sqlx::SqlitePool,
    _db: tempfile::TempDir,
}

impl TestApp {
    async fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("test.db");
        let url = format!("sqlite://{}", path.display());
        let db = state::connect(&url).await.expect("connect");
        let state = state::AppState {
            db: db.clone(),
            config: std::sync::Arc::new(state::Config::from_env()),
            // Keyless fallbacks stay available when no API keys are set; these
            // tests only call endpoints that do not hit the network.
            providers: lego_tracker::integrations::Registry::from_env(),
            images: lego_tracker::images::Sources::from_env(),
            // Keyless, and the source is only read when a lookup misses the
            // cache — so these tests never touch the network.
            partcatalog: lego_tracker::integrations::part_csv::Source::from_env(),
            // BrickLink is optional and unconfigured here, which is also the
            // default state of a real install.
            bricklink: lego_tracker::integrations::bricklink_api::BrickLink::from_env(),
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

    /// One HTTP round trip, carrying the session cookie both ways.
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

        // Remember the session cookie exactly as a browser would.
        if let Some(set_cookie) = response.headers().get("set-cookie") {
            let raw = set_cookie.to_str().unwrap();
            let pair = raw.split(';').next().unwrap().to_string();
            // A cleared cookie (empty value) ends the session.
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

    async fn register_and_login(&mut self) {
        let (status, _) = self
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
        assert_eq!(status, StatusCode::CREATED, "registration should succeed");
    }

    /// Create a kit and return its id.
    async fn create_kit(&mut self, set_number: &str, pieces: i64, retail: i64) -> i64 {
        let (status, kit) = self
            .call(
                "POST",
                "/api/kits",
                Some(json!({
                    "set_number": set_number,
                    "name": format!("Set {set_number}"),
                    "theme": "Icons",
                    "release_year": 2024,
                    "piece_count": pieces,
                    "retail_price_cents": retail
                })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "kit creation: {kit}");
        kit["id"].as_i64().expect("kit id")
    }
}

#[tokio::test]
async fn registration_is_open_only_until_the_first_account() {
    let mut app = TestApp::new().await;

    let (_, open) = app.call("GET", "/api/auth/registration-open", None).await;
    assert_eq!(open["open"], true);

    app.register_and_login().await;

    let (_, open) = app.call("GET", "/api/auth/registration-open", None).await;
    assert_eq!(open["open"], false);

    // A second account would be a second, invisible collection: refused.
    let (status, err) = app
        .call(
            "POST",
            "/api/auth/register",
            Some(
                json!({"email": "other@example.com", "name": "Other", "password": "bricks-bricks"}),
            ),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(err["error"]["code"], "forbidden");
}

#[tokio::test]
async fn collection_data_requires_a_session() {
    let mut app = TestApp::new().await;

    let (status, err) = app.call("GET", "/api/kits", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(err["error"]["code"], "not_authenticated");

    let (status, _) = app.call("GET", "/api/stats", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn login_rejects_a_wrong_password_without_revealing_which_half_was_wrong() {
    let mut app = TestApp::new().await;
    app.register_and_login().await;

    let (status, err) = app
        .call(
            "POST",
            "/api/auth/login",
            Some(json!({"email": "collector@example.com", "password": "wrong-password"})),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let wrong_password_message = err["error"]["message"].clone();

    let (status, err) = app
        .call(
            "POST",
            "/api/auth/login",
            Some(json!({"email": "nobody@example.com", "password": "wrong-password"})),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        err["error"]["message"], wrong_password_message,
        "a missing account must not be distinguishable from a wrong password"
    );
}

#[tokio::test]
async fn duplicate_set_number_is_refused() {
    let mut app = TestApp::new().await;
    app.register_and_login().await;
    app.create_kit("10305", 1679, 30000).await;

    let (status, err) = app
        .call(
            "POST",
            "/api/kits",
            Some(json!({"set_number": "10305", "name": "Duplicate", "piece_count": 10})),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(err["error"]["code"], "duplicate_set_number");
}

#[tokio::test]
async fn pieces_and_value_multiply_by_copy_quantity() {
    let mut app = TestApp::new().await;
    app.register_and_login().await;
    let kit = app.create_kit("10305", 1679, 30000).await;

    // Three identical sealed boxes: one row, quantity 3.
    let (status, _) = app
        .call(
            "POST",
            &format!("/api/kits/{kit}/copies"),
            Some(json!({"condition": "sealed", "quantity": 3, "purchase_price_cents": 20000})),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);

    let (_, stats) = app.call("GET", "/api/stats", None).await;
    assert_eq!(stats["copies"], 3);
    assert_eq!(stats["kit_pieces"], 3 * 1679);
    assert_eq!(stats["total_pieces"], 3 * 1679);
    // No appraised value, so the kit's retail price is the fallback.
    assert_eq!(stats["total_value_cents"], 3 * 30000);
    assert_eq!(stats["total_spent_cents"], 3 * 20000);

    // The list screen must tell the same story as the dashboard.
    let (_, kits) = app.call("GET", "/api/kits", None).await;
    assert_eq!(kits[0]["owned_count"], 3);
    assert_eq!(kits[0]["owned_pieces"], 3 * 1679);
    assert_eq!(kits[0]["owned_value_cents"], 3 * 30000);
}

#[tokio::test]
async fn an_appraised_value_overrides_retail_and_sold_copies_leave_the_total() {
    let mut app = TestApp::new().await;
    app.register_and_login().await;
    let kit = app.create_kit("10276", 4845, 50000).await;

    // One appraised copy (worth more than retail), one at retail.
    let (_, copy) = app
        .call(
            "POST",
            &format!("/api/kits/{kit}/copies"),
            Some(json!({"condition": "complete", "quantity": 1, "value_cents": 80000})),
        )
        .await;
    let copy_id = copy["id"].as_i64().unwrap();
    app.call(
        "POST",
        &format!("/api/kits/{kit}/copies"),
        Some(json!({"condition": "built", "quantity": 1})),
    )
    .await;

    let (_, stats) = app.call("GET", "/api/stats", None).await;
    assert_eq!(stats["copies"], 2);
    assert_eq!(stats["total_value_cents"], 80000 + 50000);

    // Sell one; it leaves the live worth but stays in the ledger.
    let (status, _) = app
        .call(
            "POST",
            &format!("/api/copies/{copy_id}/sell"),
            Some(json!({"sold_price_cents": 95000})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let (_, stats) = app.call("GET", "/api/stats", None).await;
    assert_eq!(
        stats["copies"], 1,
        "the sold copy no longer counts as owned"
    );
    assert_eq!(stats["total_value_cents"], 50000);
    assert_eq!(stats["sold_count"], 1);
    assert_eq!(stats["sold_value_cents"], 95000);

    // ...and it is still listed when the ledger is asked for.
    let (_, all) = app.call("GET", "/api/copies?include_sold=true", None).await;
    assert_eq!(all.as_array().unwrap().len(), 2);
    let sold = all
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["is_sold"] == true)
        .unwrap();
    assert_eq!(sold["sold_price_cents"], 95000);
}

#[tokio::test]
async fn loose_parts_add_to_pieces_and_worth() {
    let mut app = TestApp::new().await;
    app.register_and_login().await;
    let kit = app.create_kit("10305", 1000, 10000).await;
    app.call(
        "POST",
        &format!("/api/kits/{kit}/copies"),
        Some(json!({"condition": "complete", "quantity": 1})),
    )
    .await;

    let (status, part) = app
        .call(
            "POST",
            "/api/parts",
            Some(json!({
                "name": "Brick 2x4", "color": "Light Bluish Gray",
                "quantity": 300, "unit_value_cents": 3
            })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let part_id = part["id"].as_i64().unwrap();
    assert_eq!(part["total_value_cents"], 900);

    let (_, stats) = app.call("GET", "/api/stats", None).await;
    assert_eq!(stats["kit_pieces"], 1000);
    assert_eq!(stats["part_pieces"], 300);
    assert_eq!(stats["total_pieces"], 1300);
    assert_eq!(stats["parts_value_cents"], 900);
    assert_eq!(stats["total_value_cents"], 10000 + 900);

    // The +/- control: a delta adjusts and re-prices.
    let (status, part) = app
        .call(
            "PATCH",
            &format!("/api/parts/{part_id}/adjust"),
            Some(json!({"delta": -50})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(part["quantity"], 250);
    assert_eq!(part["total_value_cents"], 750);

    // Clamped at zero rather than going negative.
    let (_, part) = app
        .call(
            "PATCH",
            &format!("/api/parts/{part_id}/adjust"),
            Some(json!({"delta": -9999})),
        )
        .await;
    assert_eq!(part["quantity"], 0);
}

#[tokio::test]
async fn a_deleted_kit_leaves_every_total() {
    let mut app = TestApp::new().await;
    app.register_and_login().await;
    let kit = app.create_kit("10305", 1679, 30000).await;
    app.call(
        "POST",
        &format!("/api/kits/{kit}/copies"),
        Some(json!({"condition": "complete", "quantity": 2})),
    )
    .await;

    let (_, stats) = app.call("GET", "/api/stats", None).await;
    assert_eq!(stats["kits"], 1);

    let (status, _) = app.call("DELETE", &format!("/api/kits/{kit}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (_, stats) = app.call("GET", "/api/stats", None).await;
    assert_eq!(stats["kits"], 0);
    assert_eq!(stats["copies"], 0, "a deleted kit's copies stop counting");
    assert_eq!(stats["total_pieces"], 0);
    assert_eq!(stats["total_value_cents"], 0);

    // The kit is gone from the list, and its detail 404s.
    let (_, kits) = app.call("GET", "/api/kits", None).await;
    assert_eq!(kits.as_array().unwrap().len(), 0);
    let (status, _) = app.call("GET", &format!("/api/kits/{kit}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn one_collector_cannot_read_anothers_kit() {
    let mut app = TestApp::new().await;
    app.register_and_login().await;
    let kit = app.create_kit("10305", 1679, 30000).await;

    // A second collector. Registration is closed by design, so the account is made
    // the same way `bootstrap` makes the first one, then logged in through the API
    // — the isolation this test asserts is about the session, not the signup path.
    let hash = lego_tracker::auth::hash_password("bricks-bricks").unwrap();
    sqlx::query("INSERT INTO users (email, name, password_hash, created_at) VALUES (?, ?, ?, ?)")
        .bind("intruder@example.com")
        .bind("Intruder")
        .bind(&hash)
        .bind(chrono::Utc::now().to_rfc3339())
        .execute(&app.db)
        .await
        .unwrap();

    let (status, _) = app
        .call(
            "POST",
            "/api/auth/login",
            Some(json!({"email": "intruder@example.com", "password": "bricks-bricks"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    // The other collection is empty, and the kit is not addressable by id.
    let (_, kits) = app.call("GET", "/api/kits", None).await;
    assert_eq!(
        kits.as_array().unwrap().len(),
        0,
        "no kit leaked across owners"
    );

    let (status, _) = app.call("GET", &format!("/api/kits/{kit}"), None).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "someone else's kit reads as absent"
    );

    // ...and cannot be modified or deleted either.
    let (status, _) = app.call("DELETE", &format!("/api/kits/{kit}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Hanging a copy on it is refused for the same reason.
    let (status, _) = app
        .call(
            "POST",
            &format!("/api/kits/{kit}/copies"),
            Some(json!({"condition": "sealed", "quantity": 1})),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Anonymous access is rejected outright.
    app.cookie = None;
    let (status, _) = app.call("GET", "/api/kits", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn selling_twice_is_a_conflict_not_a_lost_update() {
    let mut app = TestApp::new().await;
    app.register_and_login().await;
    let kit = app.create_kit("10305", 1679, 30000).await;
    let (_, copy) = app
        .call(
            "POST",
            &format!("/api/kits/{kit}/copies"),
            Some(json!({"condition": "sealed", "quantity": 1})),
        )
        .await;
    let copy_id = copy["id"].as_i64().unwrap();

    let (status, _) = app
        .call(
            "POST",
            &format!("/api/copies/{copy_id}/sell"),
            Some(json!({"sold_price_cents": 100})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let (status, err) = app
        .call(
            "POST",
            &format!("/api/copies/{copy_id}/sell"),
            Some(json!({"sold_price_cents": 200})),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(err["error"]["code"], "already_sold");

    // Unsell puts it back, and it counts again.
    let (status, _) = app
        .call("POST", &format!("/api/copies/{copy_id}/unsell"), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, stats) = app.call("GET", "/api/stats", None).await;
    assert_eq!(stats["copies"], 1);
}

#[tokio::test]
async fn themes_are_grouped_and_totaled() {
    let mut app = TestApp::new().await;
    app.register_and_login().await;
    let a = app.create_kit("10001", 500, 1000).await;
    let b = app.create_kit("10002", 500, 1000).await;
    app.call(
        "POST",
        &format!("/api/kits/{a}/copies"),
        Some(json!({"condition": "complete", "quantity": 1})),
    )
    .await;
    app.call(
        "POST",
        &format!("/api/kits/{b}/copies"),
        Some(json!({"condition": "complete", "quantity": 2})),
    )
    .await;

    let (_, stats) = app.call("GET", "/api/stats", None).await;
    let themes = stats["themes"].as_array().unwrap();
    assert_eq!(themes.len(), 1, "both kits share one theme");
    assert_eq!(themes[0]["theme"], "Icons");
    assert_eq!(themes[0]["kits"], 2);
    assert_eq!(themes[0]["pieces"], 1500);
    assert_eq!(themes[0]["value_cents"], 3000);
}

#[tokio::test]
async fn search_and_sort_reach_only_this_collection() {
    let mut app = TestApp::new().await;
    app.register_and_login().await;
    app.create_kit("10305", 1679, 30000).await;
    app.create_kit("75192", 7541, 85000).await;

    let (_, found) = app.call("GET", "/api/kits?q=1030", None).await;
    assert_eq!(found.as_array().unwrap().len(), 1);
    assert_eq!(found[0]["set_number"], "10305");

    let (_, sorted) = app.call("GET", "/api/kits?sort=pieces", None).await;
    assert_eq!(sorted[0]["set_number"], "75192");

    // An unknown sort falls back to set number instead of erroring.
    let (status, _) = app.call("GET", "/api/kits?sort=nonsense", None).await;
    assert_eq!(status, StatusCode::OK);

    // LIKE wildcards in the search box are literal, not a match-everything.
    let (_, literal) = app.call("GET", "/api/kits?q=%25", None).await;
    assert!(literal.as_array().unwrap().is_empty());
}

#[tokio::test]
async fn invalid_input_is_rejected_with_a_code() {
    let mut app = TestApp::new().await;
    app.register_and_login().await;

    let (status, err) = app
        .call(
            "POST",
            "/api/parts",
            Some(json!({"name": "  ", "quantity": 1})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"]["code"], "invalid_name");

    let (status, err) = app
        .call(
            "POST",
            "/api/parts",
            Some(json!({"name": "Brick", "quantity": -5})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"]["code"], "invalid_quantity");

    let kit = app.create_kit("10305", 100, 1000).await;

    let (status, err) = app
        .call(
            "POST",
            &format!("/api/kits/{kit}/copies"),
            Some(json!({"condition": "melted", "quantity": 1})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"]["code"], "invalid_condition");

    let (status, err) = app
        .call(
            "POST",
            "/api/kits",
            Some(json!({"set_number": "999", "name": "Bad year", "release_year": 1200})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"]["code"], "invalid_year");
}

#[tokio::test]
async fn copy_dates_must_be_real_dates() {
    let mut app = TestApp::new().await;
    app.register_and_login().await;
    let kit = app.create_kit("10305", 100, 1000).await;

    let (status, err) = app
        .call(
            "POST",
            &format!("/api/kits/{kit}/copies"),
            Some(json!({"condition": "complete", "quantity": 1, "purchase_date": "yesterday"})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"]["code"], "invalid_purchase_date");

    let (status, copy) = app
        .call(
            "POST",
            &format!("/api/kits/{kit}/copies"),
            Some(json!({
                "condition": "complete",
                "quantity": 1,
                "purchase_date": " 2024-05-01 "
            })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{copy}");
    assert_eq!(copy["purchase_date"], "2024-05-01");
    let copy_id = copy["id"].as_i64().unwrap();

    let (status, err) = app
        .call(
            "POST",
            &format!("/api/copies/{copy_id}/sell"),
            Some(json!({"sold_price_cents": 500, "sold_at": "not-a-date"})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"]["code"], "invalid_sold_at");

    let (status, sold) = app
        .call(
            "POST",
            &format!("/api/copies/{copy_id}/sell"),
            Some(json!({"sold_price_cents": 500, "sold_at": "2024-06-15"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{sold}");
    assert_eq!(sold["sold_at"], "2024-06-15");
}

#[tokio::test]
async fn failed_logins_are_throttled() {
    let mut app = TestApp::new().await;
    app.register_and_login().await;
    app.cookie = None;

    for attempt in 0..5 {
        let (status, err) = app
            .call(
                "POST",
                "/api/auth/login",
                Some(json!({"email": "collector@example.com", "password": "wrong-password"})),
            )
            .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "attempt {attempt}: {err}");
    }

    let (status, err) = app
        .call(
            "POST",
            "/api/auth/login",
            Some(json!({"email": "collector@example.com", "password": "bricks-bricks"})),
        )
        .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{err}");
    assert_eq!(err["error"]["code"], "too_many_attempts");
}

#[tokio::test]
async fn a_second_full_rescan_is_refused_while_one_is_running() {
    let guard = state::RescanGuard::default();
    let one = lego_tracker::models::OwnerId::new(1);
    let two = lego_tracker::models::OwnerId::new(2);
    let first = guard.try_start(one).expect("first rescan");
    assert!(
        guard.try_start(one).is_none(),
        "same owner is already scanning"
    );
    assert!(
        guard.try_start(two).is_some(),
        "another owner is independent"
    );
    drop(first);
    assert!(guard.try_start(one).is_some(), "slot is released on drop");
}

#[tokio::test]
async fn logout_invalidates_the_session_server_side() {
    let mut app = TestApp::new().await;
    app.register_and_login().await;

    // Hold a second handle with the same cookie to prove the row is gone, not
    // just that the client forgot it.
    let stale_cookie = app.cookie.clone().unwrap();
    let (status, _) = app.call("POST", "/api/auth/logout", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(app.cookie.is_none(), "the cookie is cleared");

    app.cookie = Some(stale_cookie);
    let (status, _) = app.call("GET", "/api/kits", None).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "a captured cookie must not survive logout"
    );
}

#[tokio::test]
async fn bootstrap_creates_the_first_account_once() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}", dir.path().join("boot.db").display());
    let db = state::connect(&url).await.unwrap();
    let credentials = services::accounts::BootstrapCredentials {
        email: "owner@example.com".into(),
        password: "bricks-bricks".into(),
        name: "Owner".into(),
    };

    services::accounts::bootstrap(&db, Some(&credentials))
        .await
        .unwrap();
    assert_eq!(services::accounts::count_users(&db).await.unwrap(), 1);

    // Running again must not create a duplicate (or fail on the unique index).
    services::accounts::bootstrap(&db, Some(&credentials))
        .await
        .unwrap();
    assert_eq!(services::accounts::count_users(&db).await.unwrap(), 1);
}

// --------------------------------------------------------------- BrickLink

#[tokio::test]
async fn catalog_is_available_with_no_credentials_at_all() {
    let mut app = TestApp::new().await;

    // The whole point of the keyless source: a fresh install with no
    // configuration can still look sets up. There is nothing to configure.
    let (status, body) = app.call("GET", "/api/catalog/status", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["configured"], true);
    assert_eq!(body["source"], "Brickset");
    assert_eq!(body["cached_sets"], 0);
    assert_eq!(body["cached_images"], 0);
}

/// A malformed set number is a client error even though the integration is
/// always available — input validation must not depend on configuration.
#[tokio::test]
async fn catalog_rejects_a_bad_set_number_before_any_request() {
    let mut app = TestApp::new().await;
    app.register_and_login().await;

    let (status, err) = app
        .call("GET", "/api/catalog/set/not%20a%20set", None)
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert_eq!(err["error"]["code"], "invalid_set_number");
}

#[tokio::test]
async fn catalog_routes_require_a_session() {
    let mut app = TestApp::new().await;

    // The status probe is deliberately public (the UI asks before login), but a
    // lookup is not: it can spend a rate-limited request.
    let (status, _) = app.call("GET", "/api/catalog/status", None).await;
    assert_eq!(status, StatusCode::OK);

    let (status, err) = app.call("GET", "/api/catalog/set/10305", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(err["error"]["code"], "not_authenticated");
}

#[tokio::test]
async fn catalog_rejects_a_set_number_that_cannot_be_one() {
    let mut app = TestApp::new().await;
    app.register_and_login().await;

    // Path traversal in the set number must never reach the upstream URL builder.
    let (status, err) = app
        .call("GET", "/api/catalog/set/..%2F..%2Fetc", None)
        .await;
    // Either the router rejects it (404) or the validator does (400) — both are
    // acceptable, a request to BrickLink is not.
    assert!(
        status == StatusCode::BAD_REQUEST || status == StatusCode::NOT_FOUND,
        "unexpected status {status}: {err}"
    );
}

/// The password KDF must not run on the async runtime.
///
/// Argon2id is deliberately slow and memory-hard. Called inline from a handler it
/// parks a tokio worker for the whole verification, so a login stalls every other
/// request on that worker — health checks included.
///
/// Why this measures overlap rather than checking the future is `Pending`: the DB
/// lookup yields before the KDF runs, so the inline and offloaded versions look
/// identical on their first poll. The only observable difference is that an inline
/// hash cannot overlap with anything else.
///
/// Why it calibrates instead of using a fixed threshold: one verify costs ~100 ms
/// in a release build but several *seconds* in a debug build, and the assertions
/// here run in debug. A hard-coded number would be either meaningless or flaky
/// depending on the profile, so the test first measures a single verify on this
/// machine and derives its budget from that.
///
/// With the hash offloaded, N concurrent logins take ~1×T (they run in parallel on
/// the blocking pool) and health checks stay fast throughout. Inline, they take
/// ~N×T and every health check queues behind whichever verify holds the worker.
#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn login_does_not_stall_the_runtime_while_it_hashes() {
    use std::time::{Duration, Instant};

    let mut app = TestApp::new().await;
    app.register_and_login().await;
    let router = app.router.clone();

    let login_request = || {
        Request::builder()
            .method("POST")
            .uri("/api/auth/login")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({"email": "collector@example.com", "password": "bricks-bricks"}).to_string(),
            ))
            .unwrap()
    };
    let health_request = || {
        Request::builder()
            .method("GET")
            .uri("/api/healthz")
            .body(Body::empty())
            .unwrap()
    };

    // Calibrate: one login, one verify, measured on this machine and this profile.
    let t = Instant::now();
    let res = router
        .clone()
        .oneshot(login_request())
        .await
        .expect("login response");
    assert_eq!(res.status(), StatusCode::OK);
    let one_verify = t.elapsed();

    const LOGINS: usize = 6;

    // Start the burst, then keep health checks flowing while it runs.
    let burst = async {
        let mut handles = Vec::new();
        for _ in 0..LOGINS {
            let r = router.clone();
            handles.push(tokio::spawn(
                async move { r.oneshot(login_request()).await },
            ));
        }
        for h in handles {
            let res = h.await.expect("login task").expect("login response");
            assert_eq!(res.status(), StatusCode::OK, "login should still succeed");
        }
    };

    let checks = async {
        let mut worst = Duration::ZERO;
        let mut served = 0usize;
        let deadline = Instant::now() + one_verify * 2;
        // Sample until the burst has had time to finish at least once.
        while Instant::now() < deadline {
            let t = Instant::now();
            let res = router
                .clone()
                .oneshot(health_request())
                .await
                .expect("health response");
            assert_eq!(res.status(), StatusCode::OK);
            worst = worst.max(t.elapsed());
            served += 1;
        }
        (served, worst)
    };

    let ((), (served, worst)) = tokio::join!(burst, checks);

    // The meaningful assertion: health checks were actually served *while* the
    // hashes ran. Inline, the single worker is inside argon2 and this loop barely
    // advances — it cannot complete even a handful of iterations in 2×T.
    assert!(
        served >= 20,
        "only {served} health checks were served while {LOGINS} logins ran \
         (one verify = {one_verify:?}); the hash is blocking the async worker"
    );
    assert!(
        worst < one_verify,
        "a health check waited {worst:?}, longer than a whole verify ({one_verify:?})"
    );
}
