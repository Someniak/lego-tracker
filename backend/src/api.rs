/** The route table.
 *
 * Two halves:
 *   * paths under `/api` — JSON. Every route that touches collection data takes
 *     `CurrentUser`, so authentication is a type-level property of the handler
 *     rather than a guard that has to be kept in sync with this list.
 *   * everything else — the SPA. Unknown paths fall back to `index.html` so the
 *     client-side router owns navigation.
 */
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use axum_extra::extract::cookie::CookieJar;
use serde_json::json;

use crate::error::ApiResult;
use crate::images;
use crate::models::{CopyIn, KitIn, LoginIn, PartAdjustIn, PartIn, RegisterIn, SellIn, UserOut};
use crate::services::{
    accounts, catalog, copies, export, kits, partcatalog, parts, pricing, stats,
};
use crate::session::{self, CurrentUser};
use crate::state::AppState;

pub fn router(state: AppState) -> Router {
    let api = Router::new()
        // ------------------------------------------------------------- auth
        .route("/auth/register", post(register))
        .route("/auth/login", post(login))
        .route("/auth/logout", post(logout))
        .route("/auth/registration-open", get(registration_open))
        .route("/me", get(me))
        // ------------------------------------------------------------- kits
        .route("/kits", get(list_kits).post(create_kit))
        .route("/kits/themes", get(list_themes))
        .route(
            "/kits/{id}",
            get(get_kit).put(update_kit).delete(delete_kit),
        )
        .route("/kits/{id}/copies", get(list_kit_copies).post(create_copy))
        // ------------------------------------------------------------ copies
        .route("/copies", get(list_copies))
        .route(
            "/copies/{id}",
            get(get_copy).patch(update_copy).delete(delete_copy),
        )
        .route("/copies/{id}/sell", post(sell_copy))
        .route("/copies/{id}/unsell", post(unsell_copy))
        // ------------------------------------------------------------- parts
        .route("/parts", get(list_parts).post(create_part))
        .route(
            "/parts/{id}",
            get(get_part).put(update_part).delete(delete_part),
        )
        .route("/parts/{id}/adjust", patch(adjust_part))
        // ----------------------------------------------------------- catalog
        // Lookups against BrickLink. Read-only against the collection: they
        // return data to prefill a form, and never write to your kits.
        .route("/catalog/status", get(catalog_status))
        .route("/catalog/set/{set_number}", get(catalog_set))
        // Part names, from the same keyless family. Cached permanently in the
        // database, so the first lookup for a number downloads the list once and
        // every later one is free.
        .route("/catalog/part/{part_number}", get(catalog_part))
        // Public and cacheable: an <img> tag cannot authenticate, and these are
        // catalog pictures rather than collection data.
        .route("/catalog/image/{kind}/{key}", get(catalog_image))
        // ----------------------------------------------------------- pricing
        // What the collection would fetch on the market today. `GET /pricing`
        // is a pure database read — it never spends a catalog request. The two
        // POSTs are the only writes into the price cache.
        .route("/pricing", get(price_list))
        .route("/pricing/{set_number}/refresh", post(refresh_price))
        .route("/pricing/refresh", post(refresh_all_prices))
        // ------------------------------------------------------------- stats
        .route("/stats", get(collection_stats))
        // ------------------------------------------------------------ export
        .route("/export.xlsx", get(export_xlsx))
        // ------------------------------------------------------------- health
        .route("/healthz", get(healthz))
        .with_state(state.clone());

    Router::new()
        .nest("/api", api)
        .fallback(spa)
        .with_state(state)
}

// ------------------------------------------------------------------ auth

async fn registration_open(State(state): State<AppState>) -> ApiResult<impl IntoResponse> {
    let open = accounts::count_users(&state.db).await? == 0;
    Ok(Json(json!({ "open": open })))
}

async fn register(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(input): Json<RegisterIn>,
) -> ApiResult<impl IntoResponse> {
    let user = accounts::register(&state.db, input).await?;
    // Registering logs you in: the only account that can ever register is the
    // instance's owner, so a redirect through the login form is pure friction.
    let token = session::create_session(&state, user.id).await?;
    let jar = jar.add(session::session_cookie(&state, token));
    Ok((StatusCode::CREATED, jar, Json(user)))
}

async fn login(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(input): Json<LoginIn>,
) -> ApiResult<impl IntoResponse> {
    let user = accounts::authenticate(&state.db, input).await?;
    let token = session::create_session(&state, user.id).await?;
    let jar = jar.add(session::session_cookie(&state, token));
    Ok((jar, Json(user)))
}

async fn logout(State(state): State<AppState>, jar: CookieJar) -> ApiResult<impl IntoResponse> {
    if let Some(token) = session::token_from_jar(&state, &jar) {
        session::delete_session(&state, &token).await?;
    }
    let jar = jar.add(session::cleared_cookie(&state));
    Ok((jar, StatusCode::NO_CONTENT))
}

async fn me(user: CurrentUser) -> Json<UserOut> {
    Json(UserOut {
        id: user.id,
        email: user.email,
        name: user.name,
    })
}

// ------------------------------------------------------------------ kits

async fn list_kits(
    State(state): State<AppState>,
    user: CurrentUser,
    axum::extract::Query(q): axum::extract::Query<KitQuery>,
) -> ApiResult<impl IntoResponse> {
    let rows = kits::list_kits(
        &state.db,
        user.id,
        q.q.as_deref(),
        q.theme.as_deref(),
        q.sort.as_deref().unwrap_or("set"),
    )
    .await?;
    Ok(Json(rows))
}

#[derive(serde::Deserialize)]
struct KitQuery {
    q: Option<String>,
    theme: Option<String>,
    sort: Option<String>,
}

async fn list_themes(
    State(state): State<AppState>,
    user: CurrentUser,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(kits::list_themes(&state.db, user.id).await?))
}

async fn get_kit(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(kits::get_kit(&state.db, user.id, id).await?))
}

async fn create_kit(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(input): Json<KitIn>,
) -> ApiResult<impl IntoResponse> {
    let kit = kits::create_kit(&state.db, user.id, input).await?;
    Ok((StatusCode::CREATED, Json(kit)))
}

async fn update_kit(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(input): Json<KitIn>,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(kits::update_kit(&state.db, user.id, id, input).await?))
}

async fn delete_kit(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<impl IntoResponse> {
    kits::delete_kit(&state.db, user.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------- copies

async fn list_copies(
    State(state): State<AppState>,
    user: CurrentUser,
    axum::extract::Query(q): axum::extract::Query<CopyQuery>,
) -> ApiResult<impl IntoResponse> {
    let rows = copies::list_copies(
        &state.db,
        user.id,
        q.kit_id,
        q.include_sold.unwrap_or(false),
        false,
    )
    .await?;
    Ok(Json(rows))
}

async fn list_kit_copies(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<impl IntoResponse> {
    // Includes sold copies: the kit detail screen is the ledger for that set.
    let rows = copies::list_copies(&state.db, user.id, Some(id), true, false).await?;
    Ok(Json(rows))
}

#[derive(serde::Deserialize)]
struct CopyQuery {
    kit_id: Option<i64>,
    include_sold: Option<bool>,
}

async fn get_copy(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(copies::get_copy(&state.db, user.id, id).await?))
}

async fn create_copy(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(kit_id): Path<i64>,
    Json(input): Json<CopyIn>,
) -> ApiResult<impl IntoResponse> {
    let copy = copies::create_copy(&state.db, user.id, kit_id, input).await?;
    Ok((StatusCode::CREATED, Json(copy)))
}

async fn update_copy(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(input): Json<CopyIn>,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(
        copies::update_copy(&state.db, user.id, id, input).await?,
    ))
}

async fn sell_copy(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(input): Json<SellIn>,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(
        copies::sell_copy(&state.db, user.id, id, input).await?,
    ))
}

async fn unsell_copy(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(copies::unsell_copy(&state.db, user.id, id).await?))
}

async fn delete_copy(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<impl IntoResponse> {
    copies::delete_copy(&state.db, user.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ----------------------------------------------------------------- parts

async fn list_parts(
    State(state): State<AppState>,
    user: CurrentUser,
    axum::extract::Query(q): axum::extract::Query<PartQuery>,
) -> ApiResult<impl IntoResponse> {
    let rows = parts::list_parts(&state.db, user.id, q.q.as_deref(), q.category.as_deref()).await?;
    Ok(Json(rows))
}

#[derive(serde::Deserialize)]
struct PartQuery {
    q: Option<String>,
    category: Option<String>,
}

async fn get_part(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(parts::get_part(&state.db, user.id, id).await?))
}

async fn create_part(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(input): Json<PartIn>,
) -> ApiResult<impl IntoResponse> {
    let part = parts::create_part(&state.db, user.id, input).await?;
    Ok((StatusCode::CREATED, Json(part)))
}

async fn update_part(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(input): Json<PartIn>,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(
        parts::update_part(&state.db, user.id, id, input).await?,
    ))
}

async fn adjust_part(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(input): Json<PartAdjustIn>,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(
        parts::adjust_part(&state.db, user.id, id, input.delta).await?,
    ))
}

async fn delete_part(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<impl IntoResponse> {
    parts::delete_part(&state.db, user.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// --------------------------------------------------------------- catalog

async fn catalog_status(State(state): State<AppState>) -> ApiResult<impl IntoResponse> {
    Ok(Json(catalog::status(&state.db).await?))
}

/// Resolve a part number to its name. Authenticated: it spends a download on the
/// first call, and there is no reason to offer that to anonymous callers.
async fn catalog_part(
    State(state): State<AppState>,
    _user: CurrentUser,
    Path(part_number): Path<String>,
) -> ApiResult<impl IntoResponse> {
    let found = partcatalog::lookup(&state.db, &state.partcatalog, &part_number).await?;
    Ok(Json(found))
}

#[derive(serde::Deserialize)]
struct CatalogQuery {
    /// Set the kit being edited, so its own retail price and notes survive.
    kit_id: Option<i64>,
    /// Bypass the cache and read the catalog again. The only path that spends a
    /// request on a set we already know.
    #[serde(default)]
    refresh: bool,
}

async fn catalog_set(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(set_number): Path<String>,
    axum::extract::Query(q): axum::extract::Query<CatalogQuery>,
) -> ApiResult<impl IntoResponse> {
    let imported = catalog::lookup(
        &state.db,
        &state.catalog,
        user.id,
        &set_number,
        q.kit_id,
        q.refresh,
    )
    .await?;
    Ok(Json(imported))
}

/// Serve a cached image. Public and keyless: an `<img src>` cannot usefully
/// carry a session cookie, and these are catalog pictures, not your data.
///
/// `immutable` and long-lived on purpose — the bytes never change, so the
/// browser should never ask twice.
async fn catalog_image(
    State(state): State<AppState>,
    Path((kind, key)): Path<(String, String)>,
) -> ApiResult<axum::response::Response> {
    let kind = match kind.as_str() {
        "set" => images::Kind::Set,
        "part" => images::Kind::Part,
        _ => {
            return Err(crate::error::ServiceError::not_found(
                "not_found",
                "Not found.",
            ))
        }
    };

    match images::get(&state.db, &state.images, kind, &key).await? {
        Some(image) => Ok((
            StatusCode::OK,
            [
                (axum::http::header::CONTENT_TYPE, image.content_type),
                (
                    axum::http::header::CACHE_CONTROL,
                    "public, max-age=31536000, immutable".to_string(),
                ),
            ],
            image.bytes,
        )
            .into_response()),
        // A set or part with no picture is a normal answer, not an error.
        None => Ok(StatusCode::NOT_FOUND.into_response()),
    }
}

// --------------------------------------------------------------- pricing

async fn price_list(
    State(state): State<AppState>,
    user: CurrentUser,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(pricing::list(&state.db, user.id).await?))
}

/// Re-read one set's catalog page and answer the row it now produces.
/// Authenticated, and scoped to a set you own: this is the one path that spends
/// a request on a set we already know.
async fn refresh_price(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(set_number): Path<String>,
) -> ApiResult<impl IntoResponse> {
    let row = pricing::refresh(&state.db, &state.prices, user.id, &set_number).await?;
    Ok(Json(row))
}

/// Rescan every set in the collection — the "rescan all" toggle.
///
/// Deliberately sequential, with a small pause between requests: the catalog is
/// a free public page, and a burst of parallel GETs is how a scraper gets
/// rate-limited. A set that fails does not abort the run; it is reported with
/// its code so the UI can name what did not update.
///
/// Answers `200` even when some sets failed, because the run itself succeeded:
/// the failures are data in the body, not an error of the request.
async fn refresh_all_prices(
    State(state): State<AppState>,
    user: CurrentUser,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(
        pricing::refresh_all(&state.db, &state.prices, user.id).await?,
    ))
}

// ----------------------------------------------------------------- stats

async fn collection_stats(
    State(state): State<AppState>,
    user: CurrentUser,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(stats::collection_stats(&state.db, user.id).await?))
}

// ----------------------------------------------------------------- export

/// Download the whole collection as an Excel workbook.
///
/// Authenticated like every other collection read: it contains everything you
/// own, including what you paid. `Content-Disposition` makes a browser save the
/// file instead of trying to render it, and `no-store` keeps a copy out of any
/// shared cache.
async fn export_xlsx(
    State(state): State<AppState>,
    user: CurrentUser,
) -> ApiResult<axum::response::Response> {
    let export = export::build(&state.db, user.id).await?;
    Ok((
        StatusCode::OK,
        [
            (
                axum::http::header::CONTENT_TYPE,
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_string(),
            ),
            (
                axum::http::header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{}\"", export.filename),
            ),
            (axum::http::header::CACHE_CONTROL, "no-store".to_string()),
        ],
        export.bytes,
    )
        .into_response())
}

async fn healthz(State(state): State<AppState>) -> impl IntoResponse {
    // A cheap liveness probe that actually proves the database answers.
    let ok = sqlx::query_scalar::<_, i64>("SELECT 1")
        .fetch_one(&state.db)
        .await
        .is_ok();
    let status = if ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (
        status,
        Json(json!({ "status": if ok { "ok" } else { "degraded" } })),
    )
}

// --------------------------------------------------------------------- spa

/// Serve the built SPA. A request for a real file is served as-is; anything else
/// gets `index.html` so the client-side router can handle the path (including a
/// hard refresh on a deep link).
async fn spa(State(state): State<AppState>, uri: axum::http::Uri) -> impl IntoResponse {
    let dist = std::path::Path::new(&state.config.static_dir);
    let index = dist.join("index.html");

    let requested = uri.path().trim_start_matches('/');
    // `..` is not a path the SPA can have; refusing it here keeps the static
    // lookup from ever escaping `dist`.
    if !requested.is_empty() && !requested.contains("..") {
        let candidate = dist.join(requested);
        if candidate.is_file() {
            if let Ok(bytes) = tokio::fs::read(&candidate).await {
                return (
                    StatusCode::OK,
                    [(axum::http::header::CONTENT_TYPE, content_type(&candidate))],
                    bytes,
                )
                    .into_response();
            }
        }
    }

    match tokio::fs::read(&index).await {
        Ok(bytes) => (
            StatusCode::OK,
            [(axum::http::header::CONTENT_TYPE, "text/html; charset=utf-8")],
            bytes,
        )
            .into_response(),
        Err(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            "The frontend has not been built yet. Run `npm run build` in frontend/.",
        )
            .into_response(),
    }
}

fn content_type(path: &std::path::Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "webmanifest" => "application/manifest+json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "map" => "application/json",
        _ => "application/octet-stream",
    }
}
