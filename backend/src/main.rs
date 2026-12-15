/** Binary entry point: read the environment, open the database, serve.
 *
 * All the wiring lives in the library (`lib.rs`); this file exists so `cargo run`
 * starts the server and so the container has one obvious command.
 */
use std::net::SocketAddr;

use lego_tracker::{api, images, integrations, services, session, state};
use tracing_subscriber::{EnvFilter, layer::SubscriberExt, util::SubscriberInitExt};

use crate::state::{AppState, Config};

#[tokio::main]
async fn main() {
    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with(tracing_subscriber::fmt::layer())
        .init();

    if let Err(err) = run().await {
        tracing::error!(error = %err, "startup failed");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env();
    let database_url =
        std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite://data/lego.db".to_string());

    // SQLite creates the file but not the directory above it.
    if let Some(path) = database_url.strip_prefix("sqlite://") {
        if let Some(parent) = std::path::Path::new(path).parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
    }

    let db = state::connect(&database_url)
        .await
        .map_err(|e| e.message())?;
    let bootstrap = services::accounts::BootstrapCredentials::from_env();
    services::accounts::bootstrap(&db, bootstrap.as_ref())
        .await
        .map_err(|e| e.message())?;

    let addr: SocketAddr = std::env::var("BIND_ADDR")
        .unwrap_or_else(|_| "0.0.0.0:8000".to_string())
        .parse()?;

    // Keyed APIs are used when their keys are set; public scrapers remain the
    // keyless fallback, so a fresh install still has a catalog and prices.
    let providers = integrations::Registry::from_env();
    let images = images::Sources::from_env_with(providers.all_providers());
    tracing::info!(
        catalog = ?providers.catalog().configured_names(),
        parts = ?providers.parts().configured_names(),
        prices = ?providers.prices().configured_names(),
        "external providers enabled"
    );

    // BrickLink's OAuth client is optional; catalog facts and prices no longer
    // depend on it.
    let bricklink = integrations::BrickLink::from_env();
    if bricklink.is_configured() {
        tracing::info!("BrickLink API credentials present");
    }

    let app_state = AppState {
        db,
        config: std::sync::Arc::new(config),
        providers,
        images,
        partcatalog: integrations::rebrickable::public::Source::from_env(),
        bricklink,
        key_locks: state::KeyedLocks::default(),
        rescans: state::RescanGuard::default(),
        login_limiter: state::LoginLimiter::default(),
    };

    // Expired sessions are dead weight no query will ever match again; clearing
    // them at boot keeps the table proportional to real logins.
    match session::purge_expired_sessions(&app_state).await {
        Ok(0) => {}
        Ok(n) => tracing::info!(purged = n, "removed expired sessions"),
        Err(err) => tracing::warn!(error = %err, "could not purge expired sessions"),
    }

    // A long-lived process also needs to clear expired sessions it accumulates
    // after boot.
    let purge_state = app_state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(6 * 60 * 60));
        interval.tick().await; // the boot purge already ran; skip the immediate tick
        loop {
            interval.tick().await;
            match session::purge_expired_sessions(&purge_state).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(purged = n, "removed expired sessions"),
                Err(err) => tracing::warn!(error = %err, "could not purge expired sessions"),
            }
        }
    });

    let app = api::router(app_state);

    tracing::info!(%addr, "LEGO Tracker listening");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

/// Exit cleanly on Ctrl-C or SIGTERM (SIGTERM is what a container gets), so
/// SQLite finishes its WAL checkpoint instead of being killed mid-write.
async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c().await.ok();
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(err) => tracing::warn!(error = %err, "could not install SIGTERM handler"),
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("shutting down");
}
