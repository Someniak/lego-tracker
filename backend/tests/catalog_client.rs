//! End-to-end test of the keyless catalog against a **fake upstream**.
//!
//! The parser has unit tests against a fixture. This file proves the parts the
//! fixture cannot: that the request actually goes out with the normalised set
//! number, that the response is cached **permanently** (a second lookup spends
//! nothing), that `refresh` is the only path that spends a request, and that a
//! missing image is remembered as a miss rather than retried forever.
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use lego_tracker::images;
use lego_tracker::integrations::brickset::public::BricksetPublic;

/// A fake catalog server. `paths` maps a request path to a canned response.
struct FakeCatalog {
    base_url: String,
    requests: Arc<AtomicUsize>,
    /// Every path asked for, so a test can assert the *normalised* number.
    seen: Arc<std::sync::Mutex<Vec<String>>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for FakeCatalog {
    fn drop(&mut self) {
        self.handle.take();
    }
}

/// One canned response: status, content type, body.
type Route = (&'static str, u16, &'static str, Vec<u8>);

fn start_fake(routes: Vec<Route>) -> FakeCatalog {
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
            // Drain the headers, or the client sees a reset on some platforms.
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

            let found = routes.iter().find(|(p, _, _, _)| *p == path);
            let (status, ctype, body) = match found {
                Some((_, code, ctype, body)) => (*code, *ctype, body.clone()),
                None => (404, "text/html", b"<html>not found</html>".to_vec()),
            };

            let header = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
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

/// The details block of a real set page, trimmed to what the parser reads.
fn set_page_html() -> Vec<u8> {
    r#"<!DOCTYPE html><html><body>
    <dl>
        <dt>Number</dt><dd>10305-1</dd>
        <dt>Name</dt><dd>Lion Knights' Castle</dd>
        <dt>Theme</dt><dd><a href='/sets/theme-Icons'>Icons</a></dd>
        <dt>Theme group</dt><dd>Model making</dd>
        <dt>Subtheme</dt><dd>Castle System</dd>
        <dt>Year released</dt><dd>2022</dd>
        <dt>Pieces</dt><dd><a class='plain' href='/inventories/10305-1'>4514</a></dd>
        <dt>Minifigs</dt><dd><a class='plain' href='/minifigs/in-10305-1'>22</a>, 19 unique to this set</dd>
        <dt>RRP</dt><dd>&#163;344.99, $399.99, &euro;399.99</dd>
        <dt>Current value</dt><dd>New: <a class='plain' href='#'>~&euro;362</a><br />
            Used: <a class='plain' href='#'>~&euro;387</a></dd>
    </dl>
    <img src="https://images.brickset.com/sets/images/10305-1.jpg" />
    </body></html>"#
        .as_bytes()
        .to_vec()
}

/// A tiny valid PNG, so the image path exercises real bytes.
fn png_bytes() -> Vec<u8> {
    // 1x1 transparent PNG.
    vec![
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f,
        0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ]
}

async fn temp_pool() -> (sqlx::SqlitePool, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("tempdir");
    let url = format!("sqlite://{}", dir.path().join("cat.db").display());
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

#[tokio::test]
async fn a_set_is_fetched_once_and_kept_forever() {
    let fake = start_fake(vec![("/10305-1", 200, "text/html", set_page_html())]);
    // Point the client at the fake explicitly. Never `std::env::set_var`: these
    // tests run in parallel threads, and a shared variable would let one test's
    // fake server answer another test's request.
    let source = BricksetPublic::new(&fake.base_url);
    let (pool, _dir) = temp_pool().await;

    // The bare number must be normalised to `-1`, or the fake would 404.
    let page = source.fetch_set_page("10305").expect("should fetch");
    assert_eq!(page.set_number, "10305-1");
    assert_eq!(page.name, "Lion Knights' Castle");
    assert_eq!(page.piece_count, Some(4514));
    assert_eq!(page.minifig_count, Some(22));
    assert_eq!(page.retail_price_cents, Some(39_999));
    assert_eq!(page.value_new_cents, Some(36_200));
    assert_eq!(page.value_used_cents, Some(38_700));
    assert_eq!(fake.requests.load(Ordering::SeqCst), 1);
    assert_eq!(
        fake.seen.lock().unwrap().as_slice(),
        ["/10305-1".to_string()],
        "the request must carry the normalised set number"
    );

    // Now go through the service, which owns the permanent cache.
    let owner = lego_tracker::models::OwnerId::new(1);
    let first =
        lego_tracker::services::catalog::lookup(&pool, &source, owner, "10305", None, false)
            .await
            .expect("lookup");
    assert!(!first.from_cache, "the first service lookup is live");
    let (cache_key,): (String,) = sqlx::query_as("SELECT cache_key FROM catalog_cache")
        .fetch_one(&pool)
        .await
        .expect("catalog cache row");
    assert_eq!(
        cache_key, "catalog:10305-1",
        "catalog cache keys must use the provider-neutral prefix"
    );

    let second =
        lego_tracker::services::catalog::lookup(&pool, &source, owner, "10305", None, false)
            .await
            .expect("lookup");
    assert!(second.from_cache, "the second must come from the cache");
    // Two service lookups plus the direct fetch = 2 network requests total,
    // because the second service lookup was served from SQLite.
    assert_eq!(
        fake.requests.load(Ordering::SeqCst),
        2,
        "a cached lookup must not touch the network"
    );

    // `refresh` is the only thing that spends a request on a known set.
    let refreshed =
        lego_tracker::services::catalog::lookup(&pool, &source, owner, "10305", None, true)
            .await
            .expect("refresh");
    assert!(!refreshed.from_cache);
    assert_eq!(fake.requests.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn the_cache_survives_a_restart() {
    let fake = start_fake(vec![("/10305-1", 200, "text/html", set_page_html())]);
    let source = BricksetPublic::new(&fake.base_url);

    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("cat.db");
    let url = format!("sqlite://{}", path.display());

    // First "process": fetch and cache.
    {
        let opts: sqlx::sqlite::SqliteConnectOptions = url.parse().expect("opts");
        let pool = sqlx::SqlitePool::connect_with(opts.create_if_missing(true))
            .await
            .expect("pool");
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .expect("migrate");
        lego_tracker::services::catalog::lookup(
            &pool,
            &source,
            lego_tracker::models::OwnerId::new(1),
            "10305",
            None,
            false,
        )
        .await
        .expect("lookup");
        assert_eq!(fake.requests.load(Ordering::SeqCst), 1);
        pool.close().await;
    }

    // Second "process": same database, no network needed. This is the point of
    // a permanent cache — the app must not depend on the catalog being up.
    {
        let opts: sqlx::sqlite::SqliteConnectOptions = url.parse().expect("opts");
        let pool = sqlx::SqlitePool::connect_with(opts.create_if_missing(true))
            .await
            .expect("pool");
        let again = lego_tracker::services::catalog::lookup(
            &pool,
            &source,
            lego_tracker::models::OwnerId::new(1),
            "10305",
            None,
            false,
        )
        .await
        .expect("lookup after restart");
        assert!(again.from_cache);
        assert_eq!(again.piece_count, 4514);
        assert_eq!(
            fake.requests.load(Ordering::SeqCst),
            1,
            "a restart must not re-spend a request"
        );
        pool.close().await;
    }
}

#[tokio::test]
async fn a_cache_hit_reports_the_stored_fetched_at_not_now() {
    let fake = start_fake(vec![("/10305-1", 200, "text/html", set_page_html())]);
    let source = BricksetPublic::new(&fake.base_url);
    let (pool, _dir) = temp_pool().await;
    let owner = lego_tracker::models::OwnerId::new(1);

    let live = lego_tracker::services::catalog::lookup(&pool, &source, owner, "10305", None, false)
        .await
        .expect("live lookup");
    assert!(!live.from_cache);
    let (stored_at,): (String,) = sqlx::query_as("SELECT fetched_at FROM catalog_cache")
        .fetch_one(&pool)
        .await
        .expect("catalog cache row");
    assert_eq!(
        live.fetched_at, stored_at,
        "a live lookup must report the timestamp it stored"
    );

    let old = "2024-01-02T03:04:05+00:00";
    sqlx::query("UPDATE catalog_cache SET fetched_at = ? WHERE cache_key = 'catalog:10305-1'")
        .bind(old)
        .execute(&pool)
        .await
        .expect("rewrite timestamp");

    let cached =
        lego_tracker::services::catalog::lookup(&pool, &source, owner, "10305-1", None, false)
            .await
            .expect("cached lookup");
    assert!(cached.from_cache);
    assert_eq!(
        cached.fetched_at, old,
        "a cache hit must report when the catalog was actually read"
    );
    assert_eq!(
        fake.requests.load(Ordering::SeqCst),
        1,
        "the cache hit must not touch the network"
    );

    let refreshed =
        lego_tracker::services::catalog::lookup(&pool, &source, owner, "10305", None, true)
            .await
            .expect("refresh");
    assert!(!refreshed.from_cache);
    assert_ne!(refreshed.fetched_at, old);
    let (new_stored,): (String,) = sqlx::query_as("SELECT fetched_at FROM catalog_cache")
        .fetch_one(&pool)
        .await
        .expect("catalog cache row");
    assert_eq!(
        refreshed.fetched_at, new_stored,
        "refresh must report the timestamp it just stored"
    );
}

#[tokio::test]
async fn an_unknown_set_is_a_404_not_an_empty_kit() {
    let fake = start_fake(vec![]); // everything 404s
    let source = BricksetPublic::new(&fake.base_url);

    let err = source.fetch_set_page("99999").unwrap_err();
    assert_eq!(err.code(), "set_not_found");
    assert!(err.message().contains("not in the catalog"));
}

#[tokio::test]
async fn an_image_is_stored_once_and_served_from_sqlite_afterwards() {
    let png = png_bytes();
    let fake = start_fake(vec![
        ("/sets/images/10305-1.jpg", 200, "image/png", png.clone()),
        ("/media/sets/10305-1.jpg", 200, "image/png", png.clone()),
        ("/ItemImage/SN/0/10305-1.png", 200, "image/png", png.clone()),
    ]);
    // The image client builds its own CDN URLs; point it at the fake by making
    // the first candidate resolve here.
    let sources = images::Sources::fixed(&fake.base_url);
    let (pool, _dir) = temp_pool().await;

    // Nothing cached yet: this is "never looked".
    assert!(
        images::read(&pool, images::Kind::Set, "10305-1")
            .await
            .expect("read")
            .is_none(),
        "an unlooked image must read as unknown, not missing"
    );

    // Fetch once.
    let stored = images::fetch_and_store(&pool, &sources, images::Kind::Set, "10305-1")
        .await
        .expect("fetch");
    assert!(stored.is_some(), "the fake serves an image");

    let (count, bytes) = images::stats(&pool).await.expect("stats");
    assert_eq!(count, 1);
    assert_eq!(bytes as usize, png.len());

    // Now it reads back from SQLite with no further request.
    let cached = images::read(&pool, images::Kind::Set, "10305-1")
        .await
        .expect("read")
        .expect("known")
        .expect("present");
    assert_eq!(cached.content_type, "image/png");
    assert_eq!(cached.bytes, png);
}

#[tokio::test]
async fn an_svg_image_is_rejected_and_never_cached_as_a_picture() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#;
    let fake = start_fake(vec![(
        "/sets/images/10305-1.jpg",
        200,
        "image/svg+xml",
        svg.to_vec(),
    )]);
    let sources = images::Sources::fixed(&fake.base_url);
    let (pool, _dir) = temp_pool().await;

    let stored = images::fetch_and_store(&pool, &sources, images::Kind::Set, "10305-1")
        .await
        .expect("fetch");
    assert!(stored.is_none(), "SVG must not be stored or returned");
    assert!(
        fake.requests.load(Ordering::SeqCst) > 0,
        "the SVG response was seen and rejected"
    );

    let (count, bytes) = images::stats(&pool).await.expect("stats");
    assert_eq!(count, 0, "an SVG must not count as a cached image");
    assert_eq!(bytes, 0);

    // It is remembered as a miss so the rejected response is not retried.
    let cached = images::read(&pool, images::Kind::Set, "10305-1")
        .await
        .expect("read")
        .expect("known miss row");
    assert!(cached.is_none());
}

#[tokio::test]
async fn a_rate_limited_image_is_not_remembered_as_permanently_missing() {
    let fake = start_fake(vec![(
        "/sets/images/10305-1.jpg",
        429,
        "text/html",
        b"slow down".to_vec(),
    )]);
    let sources = images::Sources::fixed(&fake.base_url);
    let (pool, _dir) = temp_pool().await;

    let err = match images::fetch_and_store(&pool, &sources, images::Kind::Set, "10305-1").await {
        Ok(_) => panic!("a rate-limited CDN is a transient failure"),
        Err(err) => err,
    };
    assert_eq!(err.code(), "image_rate_limited");

    // It must stay unknown, not become a permanent negative cache entry: the
    // next request should be allowed to try again.
    let cached = images::read(&pool, images::Kind::Set, "10305-1")
        .await
        .expect("read");
    assert!(cached.is_none(), "no missing row may be written for a 429");
}

#[tokio::test]
async fn a_missing_image_is_remembered_so_it_is_not_retried() {
    let fake = start_fake(vec![]); // no images anywhere
    let sources = images::Sources::fixed(&fake.base_url);
    let (pool, _dir) = temp_pool().await;

    let first = images::fetch_and_store(&pool, &sources, images::Kind::Part, "9999:Red")
        .await
        .expect("fetch");
    assert!(first.is_none(), "no source has this part");

    // The miss is recorded: "known to have no image", distinct from "unknown".
    let second = images::read(&pool, images::Kind::Part, "9999:Red")
        .await
        .expect("read")
        .expect("a row must exist");
    assert!(second.is_none(), "the cached answer is 'no image'");

    // And the stats do not count a miss as a cached image.
    let (count, _) = images::stats(&pool).await.expect("stats");
    assert_eq!(count, 0);
}
