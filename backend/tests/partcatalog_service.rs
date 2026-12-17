//! Part-name service cache tests.
use lego_tracker::integrations::rebrickable::public::RebrickablePublic;
use lego_tracker::services::partcatalog::{lookup, stats};
use sqlx::SqlitePool;

const SOURCE_KEY: &str = "rebrickable:parts";

async fn temp_pool() -> (SqlitePool, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("temp dir");
    let url = format!("sqlite://{}", dir.path().join("test.db").display());
    let pool = lego_tracker::state::connect(&url).await.expect("connect");
    (pool, dir)
}

const CSV: &str = "part_num,name,part_cat_id,part_material\n\
3001,Brick 2 x 4,11,Plastic\n\
3062b,Brick 1 x 1 Round with Hollow Stud,11,Plastic\n";

/// Seed the source cache directly, so the test never touches the network.
async fn seed_source(pool: &SqlitePool, body: &str) {
    sqlx::query(
        "INSERT INTO part_catalog_source (source_key, body, byte_size, fetched_at)
         VALUES (?, ?, ?, ?)",
    )
    .bind(SOURCE_KEY)
    .bind(body)
    .bind(body.len() as i64)
    .bind("2026-01-01T00:00:00Z")
    .execute(pool)
    .await
    .expect("seed");
}

#[tokio::test]
async fn a_known_part_resolves_from_the_cached_source() {
    let (pool, _dir) = temp_pool().await;
    seed_source(&pool, CSV).await;
    // Any base URL: the source cache means no request is made.
    let source = RebrickablePublic::new("http://127.0.0.1:1");

    let found = lookup(&pool, &source, "3001").await.expect("lookup");
    assert!(found.found);
    assert_eq!(found.name, "Brick 2 x 4");
    assert!(found.from_cache, "the body came from SQLite, not the wire");
}

#[tokio::test]
async fn a_miss_is_cached_so_it_is_not_re_scanned() {
    let (pool, _dir) = temp_pool().await;
    seed_source(&pool, CSV).await;
    let source = RebrickablePublic::new("http://127.0.0.1:1");

    let first = lookup(&pool, &source, "99999").await.expect("lookup");
    assert!(!first.found);

    // The miss is now a row, which is what makes the second answer instant
    // and independent of the source.
    let (found,): (i64,) =
        sqlx::query_as("SELECT found FROM part_catalog WHERE part_number = '99999'")
            .fetch_one(&pool)
            .await
            .expect("row");
    assert_eq!(found, 0, "a miss is stored as found = 0, not as no row");

    let second = lookup(&pool, &source, "99999").await.expect("lookup");
    assert!(!second.found);
}

#[tokio::test]
async fn a_bad_part_number_is_rejected_before_any_request() {
    let (pool, _dir) = temp_pool().await;
    let source = RebrickablePublic::new("http://127.0.0.1:1");
    let err = lookup(&pool, &source, "../../etc/passwd")
        .await
        .expect_err("must be rejected");
    assert_eq!(err.code(), "invalid_part_number");
}

#[tokio::test]
async fn an_empty_cached_source_is_discarded_rather_than_trusted() {
    let (pool, _dir) = temp_pool().await;
    seed_source(&pool, "").await;
    // The refetch will fail (nothing is listening), which proves the empty
    // row was not used to answer "not found" for everything.
    let source = RebrickablePublic::new("http://127.0.0.1:1");
    let err = lookup(&pool, &source, "3001")
        .await
        .expect_err("must refetch");
    assert!(
        err.code().starts_with("parts_catalog") || err.code() == "internal",
        "unexpected code {}",
        err.code()
    );
}

#[tokio::test]
async fn stats_separate_hits_from_misses() {
    let (pool, _dir) = temp_pool().await;
    seed_source(&pool, CSV).await;
    let source = RebrickablePublic::new("http://127.0.0.1:1");

    lookup(&pool, &source, "3001").await.expect("hit");
    lookup(&pool, &source, "99999").await.expect("miss");

    let (hits, misses, has_source) = stats(&pool).await.expect("stats");
    assert_eq!(hits, 1);
    assert_eq!(misses, 1);
    assert!(has_source);
}
