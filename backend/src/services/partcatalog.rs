//! Part names, cached permanently.
//!
//! The wire (downloading and parsing Rebrickable's CSV) lives in
//! `crate::partcatalog`; this module is the part that touches the database and
//! decides when a request is worth spending.
//!
//! Two caches, both permanent and both deliberately without a TTL:
//!
//! * the **source body**, downloaded once and kept;
//! * each **resolved part**, keyed by the number the collector typed, with
//!   misses recorded (`found = 0`).
//!
//! So the first lookup for an unknown part costs one download and one scan; the
//! second costs nothing at all, and the app keeps answering part names with no
//! network. That matters because the parts screen is where a collector types
//! most, and a lookup that needs the internet to fill a form field is a lookup
//! that fails on a train.
use chrono::Utc;
use sqlx::SqlitePool;

use crate::error::{ApiResult, ServiceError};
use crate::partcatalog::{self, PartRecord, Source};

/// Provider-prefixed so a second source can be added without a collision.
const SOURCE_KEY: &str = "rebrickable:parts";

/// A resolved part, as the SPA receives it.
#[derive(Debug, serde::Serialize)]
pub struct PartLookup {
    pub part_number: String,
    pub name: String,
    pub material: String,
    /// False when the source has no such part. The SPA says "not in the
    /// catalog" rather than showing an empty name.
    pub found: bool,
    /// True when the answer came from the local cache rather than the network.
    pub from_cache: bool,
}

/// Resolve one part number, reading through both caches.
pub async fn lookup(
    pool: &SqlitePool,
    source: &Source,
    part_number: &str,
) -> ApiResult<PartLookup> {
    let number = partcatalog::normalize_part_number(part_number).ok_or_else(|| {
        ServiceError::bad_request(
            "invalid_part_number",
            "A part number is letters and digits, like 3001.",
        )
    })?;

    // 1. The per-part cache. This is the path taken for every part after the
    //    first, and for every known miss.
    if let Some(cached) = read_cached(pool, &number).await? {
        return Ok(cached);
    }

    // 2. The source body, from SQLite or downloaded once.
    let (body, body_from_cache) = read_source(pool, source).await?;

    // 3. Parse and remember the answer, including a miss.
    let record = partcatalog::lookup(&body, &number);
    store(pool, &number, record.as_ref()).await?;

    Ok(match record {
        Some(record) => PartLookup {
            part_number: record.part_number,
            name: record.name,
            material: record.material,
            found: true,
            from_cache: body_from_cache,
        },
        None => PartLookup {
            part_number: number,
            name: String::new(),
            material: String::new(),
            found: false,
            from_cache: body_from_cache,
        },
    })
}

/// One row of the per-part cache, if we have looked before.
async fn read_cached(pool: &SqlitePool, number: &str) -> ApiResult<Option<PartLookup>> {
    let row: Option<(String, String, String, i64)> = sqlx::query_as(
        "SELECT part_number, name, material, found FROM part_catalog WHERE part_number = ?",
    )
    .bind(number)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(|(part_number, name, material, found)| PartLookup {
        part_number,
        name,
        material,
        found: found == 1,
        from_cache: true,
    }))
}

/// The CSV body: from SQLite when we have it, otherwise downloaded once.
///
/// Returns `(body, was_cached)`.
async fn read_source(pool: &SqlitePool, source: &Source) -> ApiResult<(String, bool)> {
    let cached: Option<(String,)> =
        sqlx::query_as("SELECT body FROM part_catalog_source WHERE source_key = ?")
            .bind(SOURCE_KEY)
            .fetch_optional(pool)
            .await?;

    if let Some((body,)) = cached {
        // An empty body is worse than no cache: it would answer every lookup
        // with "not found" forever. Treat it as missing and refetch.
        if !body.is_empty() {
            return Ok((body, true));
        }
        tracing::warn!("stored parts list is empty; refetching");
    }

    let source = source.clone();
    let body = tokio::task::spawn_blocking(move || source.download())
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "parts list task panicked");
            ServiceError::Internal("The parts lookup failed.".into())
        })??;

    if body.is_empty() {
        return Err(ServiceError::domain(
            "parts_catalog_bad_response",
            "The parts list came back empty.",
            axum::http::StatusCode::BAD_GATEWAY,
        ));
    }

    sqlx::query(
        "INSERT INTO part_catalog_source (source_key, body, byte_size, fetched_at)
         VALUES (?, ?, ?, ?)
         ON CONFLICT (source_key) DO UPDATE SET body = excluded.body,
                                               byte_size = excluded.byte_size,
                                               fetched_at = excluded.fetched_at",
    )
    .bind(SOURCE_KEY)
    .bind(&body)
    .bind(body.len() as i64)
    .bind(Utc::now().to_rfc3339())
    .execute(pool)
    .await?;

    tracing::info!(bytes = body.len(), "cached the parts list");
    Ok((body, false))
}

/// Remember one resolved part — a hit or a miss.
async fn store(pool: &SqlitePool, number: &str, record: Option<&PartRecord>) -> ApiResult<()> {
    let (name, material, found) = match record {
        Some(r) => (r.name.as_str(), r.material.as_str(), 1),
        None => ("", "", 0),
    };

    sqlx::query(
        "INSERT INTO part_catalog (part_number, name, material, found, fetched_at)
         VALUES (?, ?, ?, ?, ?)
         ON CONFLICT (part_number) DO UPDATE SET name = excluded.name,
                                                material = excluded.material,
                                                found = excluded.found,
                                                fetched_at = excluded.fetched_at",
    )
    .bind(number)
    .bind(name)
    .bind(material)
    .bind(found)
    .bind(Utc::now().to_rfc3339())
    .execute(pool)
    .await?;

    Ok(())
}

/// How much of the catalog is cached. For `/api/catalog/status`, so the collector
/// can see the cache growing — and can tell whether a lookup will need a network.
pub async fn stats(pool: &SqlitePool) -> ApiResult<(i64, i64, bool)> {
    let (resolved,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM part_catalog WHERE found = 1")
        .fetch_one(pool)
        .await?;
    let (misses,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM part_catalog WHERE found = 0")
        .fetch_one(pool)
        .await?;
    let (has_source,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM part_catalog_source WHERE byte_size > 0")
            .fetch_one(pool)
            .await?;
    Ok((resolved, misses, has_source > 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn temp_pool() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().expect("temp dir");
        let url = format!("sqlite://{}", dir.path().join("test.db").display());
        let pool = crate::state::connect(&url).await.expect("connect");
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
        let source = Source::new("http://127.0.0.1:1");

        let found = lookup(&pool, &source, "3001").await.expect("lookup");
        assert!(found.found);
        assert_eq!(found.name, "Brick 2 x 4");
        assert!(found.from_cache, "the body came from SQLite, not the wire");
    }

    #[tokio::test]
    async fn a_miss_is_cached_so_it_is_not_re_scanned() {
        let (pool, _dir) = temp_pool().await;
        seed_source(&pool, CSV).await;
        let source = Source::new("http://127.0.0.1:1");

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
        let source = Source::new("http://127.0.0.1:1");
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
        let source = Source::new("http://127.0.0.1:1");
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
        let source = Source::new("http://127.0.0.1:1");

        lookup(&pool, &source, "3001").await.expect("hit");
        lookup(&pool, &source, "99999").await.expect("miss");

        let (hits, misses, has_source) = stats(&pool).await.expect("stats");
        assert_eq!(hits, 1);
        assert_eq!(misses, 1);
        assert!(has_source);
    }
}
