/** Binary entry point: read the environment, open the database, serve.
 *
 * All the wiring lives in the library (`lib.rs`); this file exists so `cargo run`
 * starts the server and so the container has one obvious command.
 */
use std::net::SocketAddr;

use lego_tracker::{
    api, bricklink::BrickLink, catalog, images, partcatalog, prices, services, session, state,
};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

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
    services::accounts::bootstrap(&db)
        .await
        .map_err(|e| e.message())?;

    let addr: SocketAddr = std::env::var("BIND_ADDR")
        .unwrap_or_else(|_| "0.0.0.0:8000".to_string())
        .parse()?;

    // The catalog is keyless: it works on a fresh install with no configuration.
    let catalog = catalog::Source::from_env();
    let images = images::Sources::from_env();
    tracing::info!(source = catalog.base_url(), "catalog lookups enabled");

    // The price sources are keyless too, and asked in a fixed order. Logged at
    // boot so an operator can see where prices will come from.
    let prices = prices::Sources::from_env();
    tracing::info!(first = prices.brickset_base(), "price sources enabled");

    // BrickLink is optional and now redundant for catalog data; kept for the
    // price and inventory detail its API alone provides.
    let bricklink = BrickLink::from_env();
    if bricklink.is_configured() {
        tracing::info!("BrickLink API credentials present");
    }

    let app_state = AppState {
        db,
        config: std::sync::Arc::new(config),
        catalog,
        prices,
        images,
        partcatalog: partcatalog::Source::from_env(),
        bricklink,
    };

    // Expired sessions are dead weight no query will ever match again; clearing
    // them at boot keeps the table proportional to real logins.
    match session::purge_expired_sessions(&app_state).await {
        Ok(0) => {}
        Ok(n) => tracing::info!(purged = n, "removed expired sessions"),
        Err(err) => tracing::warn!(error = %err, "could not purge expired sessions"),
    }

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
