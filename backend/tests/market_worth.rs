//! Collection worth from the latest collected market data.
//!
//! A copy's worth is its manual appraisal, else the latest collected market
//! projection for its condition, else the set's retail price. Unknown is
//! `null`, never `0`, and the two caches are compared by `fetched_at` so an
//! older snapshot cannot overwrite newer data.
use axum::body::Body;
use axum::http::{Request, StatusCode};
use chrono::{Duration, Utc};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use lego_tracker::{api, state};

struct TestApp {
    router: axum::Router,
    cookie: Option<String>,
    db: sqlx::SqlitePool,
    _db: tempfile::TempDir,
}

impl TestApp {
    async fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("market.db");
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
                    "email": "worth@example.com",
                    "name": "Worth",
                    "password": "bricks-bricks"
                })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED);
    }

    async fn create_kit(&mut self, set_number: &str, retail: i64) -> i64 {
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
                    "retail_price_cents": retail,
                    "notes": ""
                })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "kit creation: {kit}");
        kit["id"].as_i64().expect("kit id")
    }

    async fn add_copy(&mut self, kit_id: i64, body: Value) -> Value {
        let (status, copy) = self
            .call("POST", &format!("/api/kits/{kit_id}/copies"), Some(body))
            .await;
        assert_eq!(status, StatusCode::CREATED, "copy creation: {copy}");
        copy
    }
}

fn set_page_json(new: Option<i64>, used: Option<i64>) -> String {
    json!({
        "set_number": "10305-1",
        "name": "Lion Knights' Castle",
        "theme": "Icons",
        "theme_group": "Model making",
        "subtheme": "Castle System",
        "year_released": 2022,
        "piece_count": 4514,
        "minifig_count": 22,
        "retail_price_cents": 39_999,
        "retail_currency": "EUR",
        "value_new_cents": new,
        "value_used_cents": used,
        "retail_is_estimate": false,
        "image_url": null
    })
    .to_string()
}

fn quote_json(sealed: Option<i64>, opened: Option<i64>) -> String {
    json!({
        "sealed_cents": sealed,
        "opened_cents": opened,
        "sealed_values": [],
        "opened_values": [],
        "intro_cents": null,
        "intro_is_estimate": false,
        "listings": null
    })
    .to_string()
}

async fn seed_catalog(
    pool: &sqlx::SqlitePool,
    normalized_set_number: &str,
    new: Option<i64>,
    used: Option<i64>,
    fetched_at: &str,
) {
    sqlx::query(
        "INSERT INTO catalog_cache (cache_key, payload, fetched_at)
         VALUES (?, ?, ?)
         ON CONFLICT (cache_key) DO UPDATE SET
             payload = excluded.payload,
             fetched_at = excluded.fetched_at",
    )
    .bind(format!("catalog:{normalized_set_number}"))
    .bind(set_page_json(new, used))
    .bind(fetched_at)
    .execute(pool)
    .await
    .expect("seed catalog cache");
}

async fn seed_quote(
    pool: &sqlx::SqlitePool,
    normalized_set_number: &str,
    sealed: Option<i64>,
    opened: Option<i64>,
    fetched_at: &str,
) {
    sqlx::query(
        "INSERT INTO price_cache (set_number, source, payload, fetched_at)
         VALUES (?, 'brickset', ?, ?)
         ON CONFLICT (set_number) DO UPDATE SET
             source = excluded.source,
             payload = excluded.payload,
             fetched_at = excluded.fetched_at",
    )
    .bind(normalized_set_number)
    .bind(quote_json(sealed, opened))
    .bind(fetched_at)
    .execute(pool)
    .await
    .expect("seed price cache");
}

#[tokio::test]
async fn worth_uses_latest_market_data_by_condition_in_copies_kits_and_stats() {
    let mut app = TestApp::new().await;
    app.register().await;
    let old = (Utc::now() - Duration::days(60)).to_rfc3339();
    seed_catalog(&app.db, "10305-1", Some(50_000), Some(45_000), &old).await;

    let kit_id = app.create_kit("10305", 30_000).await;
    let (_, kit) = app.call("GET", &format!("/api/kits/{kit_id}"), None).await;
    assert_eq!(kit["market_new_cents"], 50_000);
    assert_eq!(kit["market_used_cents"], 45_000);
    assert_eq!(kit["market_fetched_at"], old);
    assert_eq!(kit["market_is_stale"], true);

    // Two sealed boxes and one complete (opened) box.
    app.add_copy(kit_id, json!({"condition": "sealed", "quantity": 2}))
        .await;
    app.add_copy(kit_id, json!({"condition": "complete", "quantity": 1}))
        .await;

    let (status, copies) = app
        .call("GET", &format!("/api/kits/{kit_id}/copies"), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    let copies = copies.as_array().unwrap();
    let sealed = copies.iter().find(|c| c["condition"] == "sealed").unwrap();
    assert_eq!(sealed["value_source"], "market");
    assert_eq!(sealed["effective_value_cents"], 50_000);
    assert_eq!(sealed["total_value_cents"], 100_000);
    assert_eq!(sealed["value_fetched_at"], old);
    assert_eq!(sealed["value_is_stale"], true);

    let opened = copies
        .iter()
        .find(|c| c["condition"] == "complete")
        .unwrap();
    assert_eq!(opened["value_source"], "market");
    assert_eq!(opened["effective_value_cents"], 45_000);
    assert_eq!(opened["total_value_cents"], 45_000);
    assert_eq!(opened["value_fetched_at"], old);

    let (_, detail) = app.call("GET", &format!("/api/kits/{kit_id}"), None).await;
    assert_eq!(detail["owned_value_cents"], 145_000, "market beats retail");
    let conditions = detail["conditions"].as_array().unwrap();
    assert_eq!(
        conditions,
        &vec![
            json!({"condition": "sealed", "copies": 2}),
            json!({"condition": "complete", "copies": 1}),
        ],
        "the kit reports every condition with its own count"
    );
    let (_, listed) = app.call("GET", "/api/kits", None).await;
    assert_eq!(
        listed[0]["conditions"], detail["conditions"],
        "the collection list carries the same condition buckets as kit detail"
    );

    let (_, stats) = app.call("GET", "/api/stats", None).await;
    assert_eq!(stats["total_value_cents"], 145_000);
    assert_eq!(stats["kits_value_cents"], 145_000);
    assert_eq!(stats["total_spent_cents"], 3 * 30_000);
    assert_eq!(stats["total_spent_known"], true);
    let by_condition = stats["by_condition"].as_array().unwrap();
    let sealed_row = by_condition
        .iter()
        .find(|row| row["condition"] == "sealed")
        .unwrap();
    assert_eq!(sealed_row["value_cents"], 100_000);
    assert_eq!(sealed_row["spent_cents"], 2 * 30_000);
    assert_eq!(sealed_row["spent_known"], true);
    let complete_row = by_condition
        .iter()
        .find(|row| row["condition"] == "complete")
        .unwrap();
    assert_eq!(complete_row["value_cents"], 45_000);
    assert_eq!(complete_row["spent_cents"], 30_000);
}

#[tokio::test]
async fn manual_appraisal_wins_retail_is_fallback_and_unknown_is_null() {
    let mut app = TestApp::new().await;
    app.register().await;
    let recent = (Utc::now() - Duration::days(1)).to_rfc3339();
    seed_catalog(&app.db, "10276-1", Some(55_000), Some(40_000), &recent).await;

    let priced = app.create_kit("10276", 30_000).await;
    app.add_copy(
        priced,
        json!({"condition": "sealed", "quantity": 1, "value_cents": 60_000}),
    )
    .await;
    app.add_copy(priced, json!({"condition": "built", "quantity": 1}))
        .await;
    let (_, copies) = app
        .call("GET", &format!("/api/kits/{priced}/copies"), None)
        .await;
    let copies = copies.as_array().unwrap();
    let manual = copies.iter().find(|c| c["condition"] == "sealed").unwrap();
    assert_eq!(manual["value_source"], "manual");
    assert_eq!(manual["effective_value_cents"], 60_000);
    assert_eq!(manual["value_fetched_at"], Value::Null);
    let market = copies.iter().find(|c| c["condition"] == "built").unwrap();
    assert_eq!(market["value_source"], "market");
    assert_eq!(market["effective_value_cents"], 40_000);

    // A kit with no collected market data falls back to its retail price.
    let no_cache = app.create_kit("10305", 30_000).await;
    app.add_copy(no_cache, json!({"condition": "complete", "quantity": 1}))
        .await;
    let (_, copy) = app
        .call("GET", &format!("/api/kits/{no_cache}/copies"), None)
        .await;
    let copy = copy.as_array().unwrap().first().unwrap();
    assert_eq!(copy["value_source"], "retail");
    assert_eq!(copy["effective_value_cents"], 30_000);
    assert_eq!(copy["total_value_cents"], 30_000);

    // No market data and no retail price: unknown is null, not €0.00.
    let unknown = app.create_kit("75192", 0).await;
    app.add_copy(unknown, json!({"condition": "sealed", "quantity": 1}))
        .await;
    let (_, copies) = app
        .call("GET", &format!("/api/kits/{unknown}/copies"), None)
        .await;
    let copy = copies.as_array().unwrap().first().unwrap();
    assert_eq!(copy["value_source"], "none");
    assert_eq!(copy["effective_value_cents"], Value::Null);
    assert_eq!(copy["total_value_cents"], Value::Null);
    assert_eq!(copy["value_fetched_at"], Value::Null);
    assert_eq!(copy["value_is_stale"], false);
}

#[tokio::test]
async fn newest_snapshot_between_catalog_and_price_cache_wins() {
    let mut app = TestApp::new().await;
    app.register().await;
    let old = (Utc::now() - Duration::days(5)).to_rfc3339();
    let recent = (Utc::now() - Duration::hours(2)).to_rfc3339();

    // Price rescan is newer than the catalog page: its figures win.
    seed_catalog(&app.db, "10305-1", Some(50_000), Some(45_000), &old).await;
    seed_quote(&app.db, "10305-1", Some(52_000), Some(43_000), &recent).await;
    let kit_id = app.create_kit("10305", 30_000).await;
    let (_, kit) = app.call("GET", &format!("/api/kits/{kit_id}"), None).await;
    assert_eq!(kit["market_new_cents"], 52_000);
    assert_eq!(kit["market_used_cents"], 43_000);
    assert_eq!(kit["market_fetched_at"], recent);

    // Catalog page is newer than the price rescan: its figures win.
    seed_quote(&app.db, "10276-1", Some(65_000), Some(55_000), &old).await;
    seed_catalog(&app.db, "10276-1", Some(70_000), Some(60_000), &recent).await;
    let kit_id = app.create_kit("10276", 30_000).await;
    let (_, kit) = app.call("GET", &format!("/api/kits/{kit_id}"), None).await;
    assert_eq!(kit["market_new_cents"], 70_000);
    assert_eq!(kit["market_used_cents"], 60_000);
}

#[tokio::test]
async fn an_older_catalog_cache_hit_does_not_overwrite_newer_rescan_data() {
    let mut app = TestApp::new().await;
    app.register().await;
    let old = (Utc::now() - Duration::days(5)).to_rfc3339();
    let recent = (Utc::now() - Duration::hours(2)).to_rfc3339();

    seed_quote(&app.db, "10305-1", Some(52_000), Some(43_000), &recent).await;
    let kit_id = app.create_kit("10305", 30_000).await;
    app.add_copy(kit_id, json!({"condition": "sealed", "quantity": 1}))
        .await;
    assert_eq!(
        app.call("GET", &format!("/api/kits/{kit_id}"), None)
            .await
            .1["market_new_cents"],
        52_000
    );

    // Now an older catalog page is cached and requested: it must leave the
    // newer rescan snapshot in place.
    seed_catalog(&app.db, "10305-1", Some(50_000), Some(45_000), &old).await;
    let (status, lookup) = app.call("GET", "/api/catalog/set/10305", None).await;
    assert_eq!(status, StatusCode::OK, "{lookup}");
    let (_, kit) = app.call("GET", &format!("/api/kits/{kit_id}"), None).await;
    assert_eq!(kit["market_new_cents"], 52_000);
    assert_eq!(kit["market_used_cents"], 43_000);
    assert_eq!(kit["market_fetched_at"], recent);

    let (_, copies) = app
        .call("GET", &format!("/api/kits/{kit_id}/copies"), None)
        .await;
    assert_eq!(copies[0]["effective_value_cents"], 52_000);
    assert_eq!(copies[0]["value_source"], "market");
}

#[tokio::test]
async fn a_catalog_lookup_carries_its_market_figures_onto_an_existing_kit() {
    let mut app = TestApp::new().await;
    app.register().await;
    let kit_id = app.create_kit("10305", 0).await;
    app.add_copy(kit_id, json!({"condition": "sealed", "quantity": 1}))
        .await;
    let (_, before) = app
        .call("GET", &format!("/api/kits/{kit_id}/copies"), None)
        .await;
    assert_eq!(before[0]["value_source"], "none");
    assert_eq!(before[0]["effective_value_cents"], Value::Null);

    let recent = (Utc::now() - Duration::days(1)).to_rfc3339();
    seed_catalog(&app.db, "10305-1", Some(48_000), Some(44_000), &recent).await;
    let (status, lookup) = app.call("GET", "/api/catalog/set/10305", None).await;
    assert_eq!(status, StatusCode::OK, "{lookup}");

    let (_, kit) = app.call("GET", &format!("/api/kits/{kit_id}"), None).await;
    assert_eq!(kit["market_new_cents"], 48_000);
    assert_eq!(kit["market_used_cents"], 44_000);
    assert_eq!(kit["market_fetched_at"], recent);

    let (_, copies) = app
        .call("GET", &format!("/api/kits/{kit_id}/copies"), None)
        .await;
    assert_eq!(copies[0]["value_source"], "market");
    assert_eq!(copies[0]["effective_value_cents"], 48_000);
    assert_eq!(copies[0]["value_fetched_at"], recent);
}
