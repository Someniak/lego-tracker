//! End-to-end tests for the price tool, over HTTP, against **fake sources**.
//!
//! Four properties matter and none of them can be checked with a unit test:
//!
//! * reading the price table spends **no** requests — it answers from the
//!   permanent cache, so the screen opens instantly and works offline;
//! * a single rescan spends exactly **one** request, and only for a set you own;
//! * the source chain falls through — when Brickset has no market figure the row
//!   is priced by BrickOwl and says so;
//! * a full rescan keeps going after a failure, and reports which sets failed.
//!
//! The fake server is the same shape as `catalog_client.rs`'s: a `TcpListener`
//! on port 0, one thread, one canned response per path. Every source is pointed
//! at it explicitly rather than through an environment variable, because `cargo
//! test` runs these in parallel threads in one process.
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use lego_tracker::integrations::brickowl::BrickOwlApi;
use lego_tracker::integrations::brickowl::public::BrickOwlPublic;
use lego_tracker::integrations::brickset::public::BricksetPublic;
use lego_tracker::integrations::{PriceRegistry, Registry};
use lego_tracker::models::OwnerId;
use lego_tracker::{api, services, state};

fn fixed_registry(base: &str) -> Registry {
    Registry::new(vec![
        Arc::new(BricksetPublic::new(base)),
        Arc::new(BrickOwlPublic::new(base)),
    ])
}

fn fixed_sources(base: &str) -> PriceRegistry {
    PriceRegistry::new(vec![
        Arc::new(BricksetPublic::new(base)),
        Arc::new(BrickOwlPublic::new(base)),
    ])
}

// ------------------------------------------------------------------ fixtures

/// A fake catalog. `routes` is a closed set of paths, so a request for anything
/// else is a 404 — which is how "the set is not in the catalog" is simulated.
struct FakeCatalog {
    base_url: String,
    requests: Arc<AtomicUsize>,
    seen: Arc<std::sync::Mutex<Vec<String>>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for FakeCatalog {
    fn drop(&mut self) {
        self.handle.take();
    }
}

fn start_fake(routes: Vec<(&'static str, u16, Vec<u8>)>) -> FakeCatalog {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(AtomicUsize::new(0));
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));

    let r = requests.clone();
    let s = seen.clone();
    let handle = std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));

            let mut request_line = String::new();
            if reader.read_line(&mut request_line).is_err() {
                continue;
            }
            // Drain the headers, or the client can see a reset.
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
            s.lock().unwrap().push(path.clone());

            let found = routes.iter().find(|(p, _, _)| {
                *p == path || (*p).ends_with('*') && path.starts_with(p.trim_end_matches('*'))
            });
            let (status, body) = match found {
                Some((_, code, body)) => (*code, body.clone()),
                None => (404, b"<html>not found</html>".to_vec()),
            };
            let header = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(&body);
            let _ = stream.flush();
        }
    });

    FakeCatalog {
        base_url: format!("http://127.0.0.1:{port}"),
        requests,
        seen,
        handle: Some(handle),
    }
}

/// A set page with the three prices the tool reads, parameterised so a test can
/// make the catalog answer different figures or drop the market value.
fn set_page(number: &str, rrp: &str, new: Option<&str>, used: Option<&str>) -> Vec<u8> {
    let current = match (new, used) {
        (Some(new), Some(used)) => {
            format!("New: <a href='#'>~&euro;{new}</a><br />Used: <a href='#'>~&euro;{used}</a>")
        }
        (Some(new), None) => format!("New: <a href='#'>~&euro;{new}</a>"),
        _ => String::new(),
    };
    format!(
        r#"<!DOCTYPE html><html><body><dl>
        <dt>Number</dt><dd>{number}-1</dd>
        <dt>Name</dt><dd>Set {number}</dd>
        <dt>Theme</dt><dd>Icons</dd>
        <dt>Year released</dt><dd>2022</dd>
        <dt>Pieces</dt><dd>4514</dd>
        <dt>RRP</dt><dd>{rrp}</dd>
        <dt>Current value</dt><dd>{current}</dd>
        </dl></body></html>"#
    )
    .into_bytes()
}

/// A BrickOwl catalog page, in the shape the live site actually serves: the
/// condition is split by a `<br/>` and the set number is the bare one. Two sealed
/// lots, so the parser has to pick the cheaper.
fn brickowl_page() -> Vec<u8> {
    r#"<html><body><table>
        <tr class="odd"><td><a href="https://indiabrix.brickowl.com/store/lego-set-10305#1">img</a></td>
          <td><div>New<br/>(Complete)</div></td><td>1</td>
          <td><span class='price'>€391.59</span></td></tr>
        <tr class="even"><td><a href="https://indiabrix.brickowl.com/store/lego-set-10305#2">img</a></td>
          <td><div>New<br/>(Sealed)</div></td><td>1</td>
          <td><span class='price'>€451.83</span></td></tr>
        <tr class="odd"><td><a href="https://orthanc.brickowl.com/store/lego-set-10305#3">img</a></td>
          <td><div>New<br/>(Sealed)</div></td><td>1</td>
          <td><span class='price'>€465.00&nbsp;</span></td></tr>
        </table></body></html>"#
        .as_bytes()
        .to_vec()
}

// ----------------------------------------------------------------- the app

/// The real router, with every source pointed at the fake instead of the web.
struct TestApp {
    router: axum::Router,
    cookie: Option<String>,
    db: sqlx::SqlitePool,
    _db: tempfile::TempDir,
}

impl TestApp {
    async fn new(fake: &FakeCatalog) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("pricing.db");
        let url = format!("sqlite://{}", path.display());
        let db = state::connect(&url).await.expect("connect");

        let app_state = state::AppState {
            db: db.clone(),
            config: std::sync::Arc::new(state::Config::from_env()),
            providers: fixed_registry(&fake.base_url),
            images: lego_tracker::images::Sources::fixed(&fake.base_url),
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
                    "email": "pricer@example.com",
                    "name": "Pricer",
                    "password": "bricks-bricks"
                })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED);
    }

    /// A kit with one sealed copy, inserted through the API so the owner scope
    /// and the aggregate rules are the real ones.
    async fn own(&mut self, set_number: &str, retail: i64) -> i64 {
        self.own_as(set_number, retail, &[("sealed", 2)]).await
    }

    /// A kit owned in specific conditions, so a test can say which boxes the
    /// sealed total and the opened total each cover.
    async fn own_as(&mut self, set_number: &str, retail: i64, copies: &[(&str, i64)]) -> i64 {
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
        assert_eq!(status, StatusCode::CREATED, "kit {set_number}: {kit}");
        let id = kit["id"].as_i64().unwrap();

        for (condition, quantity) in copies {
            let (status, copy) = self
                .call(
                    "POST",
                    &format!("/api/kits/{id}/copies"),
                    Some(json!({ "condition": condition, "quantity": quantity })),
                )
                .await;
            assert_eq!(status, StatusCode::CREATED, "copy: {copy}");
        }
        id
    }
}

// ------------------------------------------------------------------- tests

/// The whole point of the screen: it opens with no request spent, and reports
/// "no price" rather than €0 for a set nobody has looked up.
#[tokio::test]
async fn reading_the_price_table_spends_no_request() {
    let fake = start_fake(vec![(
        "/10305-1",
        200,
        set_page(
            "10305",
            "&pound;344.99, $399.99, &euro;399.99",
            Some("362"),
            Some("387"),
        ),
    )]);
    let mut app = TestApp::new(&fake).await;
    app.register().await;
    app.own("10305", 39_999).await;

    let (status, body) = app.call("GET", "/api/pricing", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let row = &body["rows"][0];
    assert_eq!(row["set_number"], "10305");
    assert_eq!(row["owned_count"], 2);
    assert_eq!(row["has_price"], false, "nothing has been looked up yet");
    assert_eq!(row["unopened_cents"], Value::Null);
    // The recorded retail price is still the honest introduction price.
    assert_eq!(row["intro_cents"], 39_999);
    assert_eq!(row["intro_source"], "recorded");
    assert_eq!(body["totals"]["copies"], 2);
    assert_eq!(body["totals"]["sets_priced"], 0);

    assert_eq!(
        fake.requests.load(Ordering::SeqCst),
        0,
        "reading the table must never touch the catalog"
    );
}

/// A single rescan asks each source once, and the next read is free and carries
/// the new figures. BrickOwl 404s here, so Brickset alone prices it.
#[tokio::test]
async fn one_rescan_spends_one_request_per_source_and_the_next_read_is_cached() {
    let fake = start_fake(vec![(
        "/10305-1",
        200,
        set_page(
            "10305",
            "&pound;344.99, $399.99, &euro;399.99",
            Some("362"),
            Some("387"),
        ),
    )]);
    let mut app = TestApp::new(&fake).await;
    app.register().await;
    app.own("10305", 39_999).await;

    let (status, row) = app.call("POST", "/api/pricing/10305/refresh", None).await;
    assert_eq!(status, StatusCode::OK, "{row}");
    assert_eq!(row["unopened_cents"], 36_200);
    assert_eq!(row["opened_cents"], 38_700);
    assert_eq!(row["intro_cents"], 39_999);
    assert_eq!(row["intro_source"], "catalog");
    assert_eq!(row["has_price"], true);
    // The provenance names the one source that had a figure. A source that 404s
    // contributes nothing, and must not appear as if it had.
    assert_eq!(row["market_sources"], json!(["brickset"]));
    // Every source is asked, so a mean can be taken: Brickset, then BrickOwl.
    // The set number is normalised before it reaches a URL, exactly like the
    // lookup.
    assert_eq!(
        fake.seen.lock().unwrap().as_slice(),
        [
            "/10305-1".to_string(),
            "/lego-set-10305-set-10305".to_string()
        ]
    );
    assert_eq!(fake.requests.load(Ordering::SeqCst), 2);

    // The read after it is free and agrees with the rescan.
    let (status, body) = app.call("GET", "/api/pricing", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["rows"][0]["unopened_cents"], 36_200);
    assert_eq!(body["rows"][0]["is_stale"], false);
    // Totals multiply by the two boxes owned.
    assert_eq!(body["totals"]["unopened_cents"], 72_400);
    assert_eq!(body["totals"]["intro_cents"], 79_998);
    assert_eq!(body["totals"]["unopened_gain_cents"], -7_598);
    assert_eq!(
        fake.requests.load(Ordering::SeqCst),
        2,
        "the read spent nothing"
    );
}

/// The rescan endpoint is not a general-purpose catalog proxy: a set you do not
/// own is refused before any request goes out.
#[tokio::test]
async fn rescans_are_scoped_to_sets_you_own() {
    let fake = start_fake(vec![(
        "/10305-1",
        200,
        set_page("10305", "&euro;399.99", Some("362"), Some("387")),
    )]);
    let mut app = TestApp::new(&fake).await;
    app.register().await;
    app.own("10305", 39_999).await;

    let (status, body) = app.call("POST", "/api/pricing/75192/refresh", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["error"]["code"], "kit_not_found");
    assert_eq!(
        fake.requests.load(Ordering::SeqCst),
        0,
        "an unknown set must not cost a request"
    );
}

/// A full rescan walks every owned set, keeps going after a set the catalog does
/// not have, and names it rather than silently counting it as refreshed.
#[tokio::test]
async fn a_full_rescan_reports_the_sets_it_could_not_read() {
    let fake = start_fake(vec![
        (
            "/10305-1",
            200,
            set_page("10305", "&euro;399.99", Some("362"), Some("387")),
        ),
        // 75192 is deliberately absent, so the fake answers it with a 404.
        (
            "/10276-1",
            200,
            set_page("10276", "&euro;549.99", Some("480"), Some("430")),
        ),
    ]);
    let mut app = TestApp::new(&fake).await;
    app.register().await;
    app.own("10305", 39_999).await;
    app.own("75192", 84_999).await;
    app.own("10276", 54_999).await;

    let (status, report) = app.call("POST", "/api/pricing/refresh", None).await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report["total"], 3);
    assert_eq!(
        report["refreshed"], 2,
        "the two that exist were read: {report}"
    );
    assert_eq!(report["failed"].as_array().unwrap().len(), 1);
    assert_eq!(report["failed"][0]["set_number"], "75192");
    // The chain's first source is the one whose failure is reported: a missing
    // Brickset page is a 404, not a parse failure.
    assert_eq!(report["failed"][0]["code"], "price_not_found");

    // The run is over, and the table now carries the two prices it managed.
    let (status, body) = app.call("GET", "/api/pricing", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["totals"]["sets"], 3);
    assert_eq!(body["totals"]["sets_priced"], 2);

    let unread = body["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["set_number"] == "75192")
        .expect("the failed set is still listed");
    assert_eq!(unread["has_price"], false);
}

/// A failed set still contributes its refusals to the report. When every source
/// is blocked for a set it lands under `failed`, and `refused` must still name
/// each source with the right count — including the refusals from sets that did
/// come back.
#[tokio::test]
async fn a_full_rescan_counts_refusals_for_failed_and_refreshed_sets() {
    let fake = start_fake(vec![(
        "/10305-1",
        200,
        set_page("10305", "&euro;399.99", Some("362"), Some("387")),
    )]);
    let mut app = TestApp::new(&fake).await;
    app.register().await;
    app.own("10305", 39_999).await;
    app.own("75192", 84_999).await;

    let (status, report) = app.call("POST", "/api/pricing/refresh", None).await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report["total"], 2);
    assert_eq!(report["refreshed"], 1, "{report}");
    assert_eq!(report["unpriced"], 0, "{report}");
    assert_eq!(report["failed"].as_array().unwrap().len(), 1);
    assert_eq!(report["failed"][0]["set_number"], "75192");
    assert_eq!(report["failed"][0]["code"], "price_not_found");

    // BrickOwl refused for both sets; Brickset only for 75192, where every
    // source failed.
    let refused: Vec<(&str, i64)> = report["refused"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["id"].as_str().unwrap(), s["sets"].as_i64().unwrap()))
        .collect();
    assert_eq!(refused, vec![("brickowl", 2), ("brickset", 1)], "{report}");
}

/// A set with no market value on its page is not an error. The introduction
/// price lands, the two market figures stay unknown, and the row says so.
#[tokio::test]
async fn a_page_without_a_market_value_leaves_the_market_figures_unknown() {
    let fake = start_fake(vec![(
        "/10305-1",
        200,
        // RRP present, "Current value" empty.
        set_page("10305", "&euro;399.99", None, None),
    )]);
    let mut app = TestApp::new(&fake).await;
    app.register().await;
    app.own("10305", 0).await;

    let (status, row) = app.call("POST", "/api/pricing/10305/refresh", None).await;
    assert_eq!(status, StatusCode::OK, "{row}");
    assert_eq!(row["intro_cents"], 39_999);
    assert_eq!(row["unopened_cents"], Value::Null);
    assert_eq!(row["opened_cents"], Value::Null);
    // A page with no prices is not a quote: the row is not priced, and it must
    // not claim a market source for a figure it does not have.
    assert_eq!(row["has_price"], false);
    assert!(row["market_sources"].as_array().unwrap().is_empty());
    let refused: Vec<&str> = row["refused_sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap())
        .collect();
    assert!(refused.contains(&"brickowl"));
}

/// Every source is asked, and the figure is the mean of what they say. Brickset
/// has the RRP but no market value here, so BrickOwl alone prices the row.
#[tokio::test]
async fn a_row_is_priced_by_whichever_sources_have_a_figure() {
    let fake = start_fake(vec![
        (
            "/10305-1",
            200,
            set_page("10305", "&euro;399.99", None, None),
        ),
        ("/lego-set-10305-set-10305", 200, brickowl_page()),
    ]);
    let mut app = TestApp::new(&fake).await;
    app.register().await;
    app.own("10305", 39_999).await;

    let (status, row) = app.call("POST", "/api/pricing/10305/refresh", None).await;
    assert_eq!(status, StatusCode::OK, "{row}");
    // Brickset's page has no market value, so BrickOwl is the only figure.
    assert_eq!(row["unopened_cents"], 45_183);
    assert_eq!(row["opened_cents"], 39_159);
    assert_eq!(row["market_sources"], json!(["brickowl"]));
    assert_eq!(row["market_listings"], 3);
    assert_eq!(row["has_price"], true);
    // Brickset's page did carry the RRP, so the introduction price is the
    // catalog's, not the recorded one — even though BrickOwl priced the market.
    assert_eq!(row["intro_cents"], 39_999);
    assert_eq!(row["intro_source"], "catalog");
}

/// The headline the collector asked for: sealed total, opened total, each with a
/// signed signal and percentage, plus the two combined.
#[tokio::test]
async fn the_headline_carries_both_conditions_their_signal_and_a_combined_total() {
    let fake = start_fake(vec![
        (
            "/10305-1",
            200,
            set_page("10305", "&euro;399.99", Some("362"), Some("387")),
        ),
        ("/lego-set-10305-set-10305", 200, brickowl_page()),
    ]);
    let mut app = TestApp::new(&fake).await;
    app.register().await;
    // Two sealed boxes and one opened one, so each headline covers its own boxes.
    app.own_as("10305", 39_999, &[("sealed", 2), ("complete", 1)])
        .await;
    let (status, _) = app.call("POST", "/api/pricing/10305/refresh", None).await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = app.call("GET", "/api/pricing", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let totals = &body["totals"];

    // Brickset said 362.00 sealed / 387.00 opened; BrickOwl said 451.83 / 391.59.
    // The mean is 406.92 sealed and 389.30 opened (both rounded half-up).
    // The sealed mean covers the two sealed boxes; the opened mean covers the one
    // opened box. Counting every box in both totals would double each figure.
    assert_eq!(totals["sealed_boxes"], 2);
    assert_eq!(totals["opened_boxes"], 1);
    assert_eq!(totals["copies"], 3);
    assert_eq!(totals["unopened_cents"], 81_384, "mean sealed x 2 boxes");
    assert_eq!(totals["opened_cents"], 38_930, "mean opened x 1 box");
    assert_eq!(totals["intro_cents"], 119_997, "399.99 x 3 boxes");

    // The combined headline is sealed + opened, and its launch base is the same
    // three boxes — not twice the collection.
    assert_eq!(totals["combined_cents"], 120_314);
    assert_eq!(totals["combined_intro_cents"], 119_997);

    // Each line carries the signal and the percentage, signed.
    let sealed_gain = totals["unopened_gain_cents"].as_i64().unwrap();
    let opened_gain = totals["opened_gain_cents"].as_i64().unwrap();
    let combined_gain = totals["combined_gain_cents"].as_i64().unwrap();
    assert_eq!(sealed_gain, 1_386, "(406.92 - 399.99) x 2");
    assert_eq!(opened_gain, -1_069, "(389.30 - 399.99) x 1");
    assert_eq!(combined_gain, sealed_gain + opened_gain);
    // 1,386 / 79,998 = +1.7% -> +2%; -1,069 / 39,999 = -2.7% -> -3%;
    // 317 / 119,997 = +0.26% -> 0, because it genuinely is flat to the percent.
    // The euro amount is reported alongside, so "0%" here is not hiding a move.
    assert_eq!(totals["unopened_gain_pct"], 2);
    assert_eq!(totals["opened_gain_pct"], -3);
    assert_eq!(totals["combined_gain_pct"], 0);

    // The provenance is per condition, so the screen can name the sources.
    let sealed: Vec<&str> = totals["sealed_sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap())
        .collect();
    let opened: Vec<&str> = totals["opened_sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap())
        .collect();
    assert_eq!(sealed, vec!["brickowl", "brickset"]);
    assert_eq!(opened, vec!["brickowl", "brickset"]);
}

/// The response lists the whole chain and marks the source that actually
/// answered — so the screen can say where the numbers came from instead of
/// implying a single source for everything.
#[tokio::test]
async fn the_response_lists_the_source_chain_and_marks_the_primary() {
    let fake = start_fake(vec![
        (
            "/10305-1",
            200,
            set_page("10305", "&euro;399.99", None, None),
        ),
        ("/lego-set-10305-set-10305", 200, brickowl_page()),
    ]);
    let mut app = TestApp::new(&fake).await;
    app.register().await;
    app.own("10305", 39_999).await;
    let (status, _) = app.call("POST", "/api/pricing/10305/refresh", None).await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = app.call("GET", "/api/pricing", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let sources = body["sources"].as_array().expect("sources list");
    assert_eq!(sources.len(), 2);
    // Fixed order, so the chain is visible rather than implied.
    assert_eq!(sources[0]["id"], "brickset");
    assert_eq!(sources[1]["id"], "brickowl");
    // BrickOwl is the only source that priced this row, so it is the primary,
    // and the per-source counts say so honestly.
    assert_eq!(sources[0]["primary"], false);
    assert_eq!(sources[0]["priced_sets"], 0);
    assert_eq!(sources[1]["primary"], true);
    assert_eq!(sources[1]["priced_sets"], 1);
    assert_eq!(body["source"], "BrickOwl");
}

/// A keyed price API supplies the market figure and public fallbacks are not
/// asked — so normal rescans with `BRICKOWL_API_KEY` do not hit Brickset.
#[tokio::test]
async fn a_keyed_price_api_skips_public_fallbacks_when_it_answers() {
    let fake = start_fake(vec![
        (
            "/catalog/id_lookup*",
            200,
            serde_json::json!({ "boids": ["BOID-10305"] })
                .to_string()
                .into_bytes(),
        ),
        (
            "/catalog/availability*",
            200,
            serde_json::json!({
                "1": {
                    "con": "new",
                    "lot_condition": "news",
                    "price": "451.83",
                    "base_currency": "EUR",
                    "qty": "1",
                    "open": true
                },
                "2": {
                    "con": "new",
                    "lot_condition": "newc",
                    "price": "391.59",
                    "base_currency": "EUR",
                    "qty": "1",
                    "open": true
                }
            })
            .to_string()
            .into_bytes(),
        ),
        ("/10305-1", 429, b"<html>rate limited</html>".to_vec()),
    ]);
    let sources = PriceRegistry::new(vec![
        Arc::new(BrickOwlApi::new("test-key", &fake.base_url).with_gap(0)),
        Arc::new(BricksetPublic::new(&fake.base_url)),
    ]);
    let (pool, _dir) = temp_pool().await;
    let owner = seed_owner(&pool).await;
    seed_kit(&pool, owner, "10305", 39_999).await;

    let row = services::pricing::refresh(&pool, &sources, owner, "10305")
        .await
        .expect("keyed price refresh");
    assert_eq!(row.unopened_cents, Some(45_183));
    assert_eq!(row.opened_cents, Some(39_159));
    assert_eq!(row.market_sources, vec!["brickowl-api"]);
    assert!(row.refused_sources.is_empty());

    let seen = fake.seen.lock().unwrap();
    assert!(
        seen.iter()
            .any(|path| path.starts_with("/catalog/id_lookup?"))
    );
    assert!(
        seen.iter()
            .any(|path| path.starts_with("/catalog/availability?"))
    );
    assert!(
        !seen.iter().any(|path| path.starts_with("/10305-1")),
        "public Brickset fallback must not be asked when the keyed API answered: {seen:?}"
    );
}

#[tokio::test]
async fn a_keyed_market_still_gets_missing_intro_from_public_brickset() {
    let fake = start_fake(vec![
        (
            "/catalog/id_lookup*",
            200,
            serde_json::json!({ "boids": ["BOID-10305"] })
                .to_string()
                .into_bytes(),
        ),
        (
            "/catalog/availability*",
            200,
            serde_json::json!({
                "1": {
                    "con": "new",
                    "lot_condition": "news",
                    "price": "451.83",
                    "base_currency": "EUR",
                    "qty": "1",
                    "open": true
                },
                "2": {
                    "con": "new",
                    "lot_condition": "newc",
                    "price": "391.59",
                    "base_currency": "EUR",
                    "qty": "1",
                    "open": true
                }
            })
            .to_string()
            .into_bytes(),
        ),
        (
            "/10305-1",
            200,
            set_page("10305", "&euro;399.99", Some("362"), Some("387")),
        ),
    ]);
    let sources = PriceRegistry::new(vec![
        Arc::new(BrickOwlApi::new("test-key", &fake.base_url).with_gap(0)),
        // With BRICKSET_API_KEY set, public Brickset prices are disabled by
        // default; its standalone RRP still fills a missing introduction price.
        Arc::new(BricksetPublic::new(&fake.base_url).with_prices(false)),
    ]);
    let (pool, _dir) = temp_pool().await;
    let owner = seed_owner(&pool).await;
    seed_kit(&pool, owner, "10305", 0).await;

    let row = services::pricing::refresh(&pool, &sources, owner, "10305")
        .await
        .expect("refresh with RRP fallback");
    assert_eq!(row.unopened_cents, Some(45_183));
    assert_eq!(row.opened_cents, Some(39_159));
    assert_eq!(row.market_sources, vec!["brickowl-api"]);
    assert_eq!(row.intro_cents, Some(39_999));
    assert_eq!(row.intro_source, "catalog");
    assert!(row.refused_sources.is_empty());
    assert!(
        fake.seen
            .lock()
            .unwrap()
            .iter()
            .any(|path| path == "/10305-1"),
        "public Brickset should be asked for the missing RRP"
    );
}

/// A public fallback is still asked when keyed providers cover only one
/// condition (for example BrickOwl has Used but no New).
#[tokio::test]
async fn a_public_fallback_can_fill_a_condition_missing_from_keyed_apis() {
    let fake = start_fake(vec![
        (
            "/catalog/id_lookup*",
            200,
            serde_json::json!({ "boids": ["BOID-10305"] })
                .to_string()
                .into_bytes(),
        ),
        (
            "/catalog/availability*",
            200,
            serde_json::json!({
                "1": {
                    "con": "new",
                    "lot_condition": "news",
                    "price": "451.83",
                    "base_currency": "EUR",
                    "qty": "1",
                    "open": true
                }
            })
            .to_string()
            .into_bytes(),
        ),
        (
            "/10305-1",
            200,
            set_page("10305", "&euro;399.99", Some("362"), Some("387")),
        ),
    ]);
    let sources = PriceRegistry::new(vec![
        Arc::new(BrickOwlApi::new("test-key", &fake.base_url).with_gap(0)),
        Arc::new(BricksetPublic::new(&fake.base_url)),
    ]);
    let (pool, _dir) = temp_pool().await;
    let owner = seed_owner(&pool).await;
    seed_kit(&pool, owner, "10305", 39_999).await;

    let row = services::pricing::refresh(&pool, &sources, owner, "10305")
        .await
        .expect("refresh with partial keyed quote");
    assert_eq!(row.unopened_cents, Some(40_692));
    assert_eq!(row.opened_cents, Some(38_700));
    assert!(row.refused_sources.is_empty());

    let seen = fake.seen.lock().unwrap();
    assert!(
        seen.iter().any(|path| path == "/10305-1"),
        "public Brickset should be asked for the missing condition: {seen:?}"
    );
}

/// A rescan's quote is the newest collected market data, so it updates the
/// kit and its copies' worth immediately — not just the Prices screen.
#[tokio::test]
async fn a_price_rescan_updates_the_kits_latest_market_snapshot() {
    let fake = start_fake(vec![(
        "/10305-1",
        200,
        set_page("10305", "&euro;399.99", Some("362"), Some("387")),
    )]);
    let mut app = TestApp::new(&fake).await;
    app.register().await;
    let kit_id = app
        .own_as("10305", 39_999, &[("sealed", 1), ("complete", 1)])
        .await;

    let (status, row) = app.call("POST", "/api/pricing/10305/refresh", None).await;
    assert_eq!(status, StatusCode::OK, "{row}");

    let (_, kit) = app.call("GET", &format!("/api/kits/{kit_id}"), None).await;
    assert_eq!(kit["market_new_cents"], 36_200);
    assert_eq!(kit["market_used_cents"], 38_700);
    assert_eq!(kit["market_fetched_at"], row["fetched_at"]);

    let (_, copies) = app
        .call("GET", &format!("/api/kits/{kit_id}/copies"), None)
        .await;
    let copies = copies.as_array().unwrap();
    let sealed = copies.iter().find(|c| c["condition"] == "sealed").unwrap();
    assert_eq!(sealed["value_source"], "market");
    assert_eq!(sealed["effective_value_cents"], 36_200);
    assert_eq!(sealed["value_fetched_at"], row["fetched_at"]);
    let opened = copies
        .iter()
        .find(|c| c["condition"] == "complete")
        .unwrap();
    assert_eq!(opened["value_source"], "market");
    assert_eq!(opened["effective_value_cents"], 38_700);

    let (_, stats) = app.call("GET", "/api/stats", None).await;
    assert_eq!(stats["total_value_cents"], 36_200 + 38_700);
}

/// The price table is collection data: it requires a session like every other
/// read, and the rescan endpoints likewise.
#[tokio::test]
async fn price_routes_require_a_session() {
    let fake = start_fake(vec![]);
    let mut app = TestApp::new(&fake).await;

    let (status, body) = app.call("GET", "/api/pricing", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "not_authenticated");

    let (status, _) = app.call("POST", "/api/pricing/10305/refresh", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, _) = app.call("POST", "/api/pricing/refresh", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(fake.requests.load(Ordering::SeqCst), 0);
}

/// A junk set number is refused before it can reach a URL, exactly like the
/// form's lookup.
#[tokio::test]
async fn a_junk_set_number_is_refused_before_a_request() {
    let fake = start_fake(vec![]);
    let mut app = TestApp::new(&fake).await;
    app.register().await;

    let (status, body) = app
        .call("POST", "/api/pricing/..%2F..%2Fetc/refresh", None)
        .await;
    assert!(
        status == StatusCode::BAD_REQUEST || status == StatusCode::NOT_FOUND,
        "unexpected {status}: {body}"
    );
    assert_eq!(fake.requests.load(Ordering::SeqCst), 0);
}

/// A price written by one collector is invisible to another: the table is keyed
/// on the session's owner, not on the set number.
#[tokio::test]
async fn one_collectors_prices_are_not_anothers() {
    let fake = start_fake(vec![(
        "/10305-1",
        200,
        set_page("10305", "&euro;399.99", Some("362"), Some("387")),
    )]);
    let mut app = TestApp::new(&fake).await;
    app.register().await;
    app.own("10305", 39_999).await;
    let (status, _) = app.call("POST", "/api/pricing/10305/refresh", None).await;
    assert_eq!(status, StatusCode::OK);
    let (_, first) = app.call("GET", "/api/pricing", None).await;
    assert_eq!(first["rows"].as_array().unwrap().len(), 1);

    // A second collector, inserted directly because registration is closed once
    // the instance has its account.
    let hash = lego_tracker::auth::hash_password("bricks-bricks").unwrap();
    sqlx::query("INSERT INTO users (email, name, password_hash, created_at) VALUES (?, ?, ?, ?)")
        .bind("intruder@example.com")
        .bind("Intruder")
        .bind(&hash)
        .bind(chrono::Utc::now().to_rfc3339())
        .execute(&app.db)
        .await
        .unwrap();

    app.cookie = None;
    let (status, _) = app
        .call(
            "POST",
            "/api/auth/login",
            Some(json!({ "email": "intruder@example.com", "password": "bricks-bricks" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let (status, second) = app.call("GET", "/api/pricing", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        second["rows"].as_array().unwrap().is_empty(),
        "another collector's set must not appear"
    );

    // And a rescan of a set they do not own is refused, not served from the
    // shared cache row.
    let (status, _) = app.call("POST", "/api/pricing/10305/refresh", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// The two caches are deliberately separate. A form lookup records what a set
/// *is*; it must not create a price, and a price rescan must not overwrite the
/// RRP the form relies on.
#[tokio::test]
async fn a_form_lookup_does_not_create_a_price() {
    let fake = start_fake(vec![
        (
            "/10305-1",
            200,
            set_page("10305", "&euro;399.99", Some("362"), Some("387")),
        ),
        ("/lego-set-10305-set-10305", 200, brickowl_page()),
    ]);
    let source = BricksetPublic::new(&fake.base_url);
    let sources = fixed_sources(&fake.base_url);
    let (pool, _dir) = temp_pool().await;

    let owner = seed_owner(&pool).await;
    seed_kit(&pool, owner, "10305", 39_999).await;

    // The form's lookup writes the catalog cache.
    services::catalog::lookup(&pool, &source, owner, "10305", None, false)
        .await
        .expect("lookup");
    assert_eq!(fake.requests.load(Ordering::SeqCst), 1);

    // The price table does not read it: no rescan has run, so there is no quote.
    let list = services::pricing::list(&pool, owner, &sources)
        .await
        .expect("list");
    assert_eq!(list.rows.len(), 1);
    assert_eq!(list.rows[0].unopened_cents, None);
    assert!(!list.rows[0].has_price);
    assert_eq!(list.rows[0].intro_source, "recorded");
    assert_eq!(
        fake.requests.load(Ordering::SeqCst),
        1,
        "reading the price table must never spend a request"
    );

    // A rescan writes the price cache and leaves the catalog cache alone.
    services::pricing::refresh(&pool, &sources, owner, "10305")
        .await
        .expect("refresh");
    let list = services::pricing::list(&pool, owner, &sources)
        .await
        .expect("list");
    // Brickset and BrickOwl both have a figure, so the row is their mean:
    // (362.00 + 451.83) / 2 = 406.92 (rounded half-up).
    assert_eq!(list.rows[0].unopened_cents, Some(40_692));
    assert_eq!(list.rows[0].market_sources, vec!["brickset", "brickowl"]);

    // The form's view of the set is unchanged by the rescan.
    let page = services::catalog::read_through(&pool, &source, "10305-1", false)
        .await
        .expect("read through");
    assert!(page.1, "the catalog cache row is still there");
    assert_eq!(page.0.retail_price_cents, Some(39_999));
}

/// A rescan blocks its blocking-pool worker on source requests and pacing
/// sleeps, not a runtime worker: a timer on the same single-thread runtime must
/// still fire promptly while the rescan is in flight.
#[tokio::test(flavor = "current_thread")]
async fn a_rescan_does_not_stall_the_async_runtime() {
    let (pool, _dir) = temp_pool().await;
    let owner = seed_owner(&pool).await;
    seed_kit(&pool, owner, "10305", 39_999).await;
    // Nothing listens on port 1, so the sources fail fast; the 250 ms gap
    // between sources still keeps the rescan busy on its blocking thread.
    let sources = fixed_sources("http://127.0.0.1:1");
    let rescan = tokio::spawn({
        let pool = pool.clone();
        let sources = sources.clone();
        async move { services::pricing::refresh(&pool, &sources, owner, "10305").await }
    });

    tokio::task::yield_now().await;
    let started = std::time::Instant::now();
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    let elapsed = started.elapsed();
    assert!(
        elapsed < std::time::Duration::from_millis(200),
        "runtime worker was stalled for {elapsed:?}"
    );
    assert!(rescan.await.expect("join").is_err(), "no source answered");
}

// ------------------------------------------------------------ service fixtures

async fn temp_pool() -> (sqlx::SqlitePool, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("tempdir");
    let url = format!("sqlite://{}", dir.path().join("svc.db").display());
    let opts: sqlx::sqlite::SqliteConnectOptions = url.parse().expect("opts");
    let pool = sqlx::SqlitePool::connect_with(opts.create_if_missing(true))
        .await
        .expect("pool");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrate");
    (pool, dir)
}

async fn seed_owner(pool: &sqlx::SqlitePool) -> OwnerId {
    let now = chrono::Utc::now().to_rfc3339();
    let hash = lego_tracker::auth::hash_password("bricks-bricks").unwrap();
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO users (email, name, password_hash, created_at) VALUES (?, ?, ?, ?) RETURNING id",
    )
    .bind("svc@example.com")
    .bind("Service")
    .bind(&hash)
    .bind(&now)
    .fetch_one(pool)
    .await
    .expect("owner");
    OwnerId::new(id)
}

async fn seed_kit(pool: &sqlx::SqlitePool, owner: OwnerId, set_number: &str, retail: i64) -> i64 {
    let now = chrono::Utc::now().to_rfc3339();
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO kits (owner_id, set_number, name, theme, release_year, piece_count,
                           minifig_count, retail_price_cents, notes, created_at, updated_at)
         VALUES (?, ?, ?, 'Icons', 2022, 4514, 22, ?, '', ?, ?) RETURNING id",
    )
    .bind(owner.get())
    .bind(set_number)
    .bind(format!("Set {set_number}"))
    .bind(retail)
    .bind(&now)
    .bind(&now)
    .fetch_one(pool)
    .await
    .expect("kit");

    sqlx::query(
        "INSERT INTO copies (kit_id, owner_id, condition, quantity, purchase_price_cents,
                             created_at, updated_at)
         VALUES (?, ?, 'sealed', 2, 0, ?, ?)",
    )
    .bind(id)
    .bind(owner.get())
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await
    .expect("copy");

    id
}
