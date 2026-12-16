//! Generic keyed-provider cache persistence tests.
use lego_tracker::repositories::provider_cache;

async fn temp_pool() -> (sqlx::SqlitePool, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("tempdir");
    let url = format!("sqlite://{}", dir.path().join("cache.db").display());
    let pool = lego_tracker::state::connect(&url).await.expect("connect");
    (pool, dir)
}

#[tokio::test]
async fn provider_ids_namespace_the_cache_keys() {
    let (pool, _dir) = temp_pool().await;
    let now = chrono::Utc::now().to_rfc3339();
    let cutoff = (chrono::Utc::now() - chrono::Duration::days(30)).to_rfc3339();

    provider_cache::save(&pool, "alpha", "set:10305", r#"{"from":"alpha"}"#, &now)
        .await
        .expect("save alpha");
    provider_cache::save(&pool, "beta", "set:10305", r#"{"from":"beta"}"#, &now)
        .await
        .expect("save beta");

    assert_eq!(
        provider_cache::load(&pool, "alpha", "set:10305", &cutoff)
            .await
            .expect("load alpha")
            .as_deref(),
        Some(r#"{"from":"alpha"}"#)
    );
    assert_eq!(
        provider_cache::load(&pool, "beta", "set:10305", &cutoff)
            .await
            .expect("load beta")
            .as_deref(),
        Some(r#"{"from":"beta"}"#)
    );

    // Upsert replaces only the same provider's entry.
    provider_cache::save(&pool, "alpha", "set:10305", r#"{"from":"alpha2"}"#, &now)
        .await
        .expect("upsert alpha");
    assert_eq!(
        provider_cache::load(&pool, "alpha", "set:10305", &cutoff)
            .await
            .expect("load alpha again")
            .as_deref(),
        Some(r#"{"from":"alpha2"}"#)
    );
    assert_eq!(
        provider_cache::load(&pool, "beta", "set:10305", &cutoff)
            .await
            .expect("load beta again")
            .as_deref(),
        Some(r#"{"from":"beta"}"#)
    );
}

#[tokio::test]
async fn rows_older_than_the_cutoff_are_not_returned() {
    let (pool, _dir) = temp_pool().await;
    let old = "2020-01-01T00:00:00+00:00";
    let cutoff = (chrono::Utc::now() - chrono::Duration::days(30)).to_rfc3339();

    provider_cache::save(&pool, "alpha", "set:10305", r#"{"old":true}"#, old)
        .await
        .expect("save old");

    assert_eq!(
        provider_cache::load(&pool, "alpha", "set:10305", &cutoff)
            .await
            .expect("load old"),
        None
    );
}
