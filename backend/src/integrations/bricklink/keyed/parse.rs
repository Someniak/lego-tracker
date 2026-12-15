//! BrickLink envelope/error helpers and wire-to-domain conversion.
use crate::error::{ApiResult, ServiceError};

use super::client::{SetInfo, SubsetRow};

/// Reject input that cannot be a set number before spending a request on it.
pub fn validate_set_number(number: &str) -> ApiResult<()> {
    let ok = !number.is_empty()
        && number.len() <= 24
        && number
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-');
    if ok {
        Ok(())
    } else {
        Err(ServiceError::bad_request(
            "invalid_set_number",
            "A set number is letters and digits, like 10305.",
        ))
    }
}

/// Map an upstream status code to the one we answer with.
///
/// A 401 from BrickLink means OUR credentials are wrong, not the user's session —
/// never let that surface as a 401 the collector would read as "log in again".
pub fn http_status_for(code: u16) -> axum::http::StatusCode {
    use axum::http::StatusCode;
    match code {
        401 | 403 => StatusCode::BAD_GATEWAY,
        404 => StatusCode::NOT_FOUND,
        429 => StatusCode::TOO_MANY_REQUESTS,
        _ => StatusCode::BAD_GATEWAY,
    }
}

/// Build the error for an upstream failure named by `message`.
///
/// Both the HTTP-status path and the in-envelope path go through this, so one
/// failure yields one `code` however BrickLink frames it: a client switching on
/// `bricklink_invalid_uri` must not see `bricklink_error` merely because the
/// rejection arrived with a 200.
pub fn upstream_error(message: &str, status: axum::http::StatusCode) -> ServiceError {
    ServiceError::domain(
        &format!("bricklink_{}", message.to_lowercase()),
        describe_upstream(message),
        status,
    )
}

/// Turn BrickLink's `meta.message` into something a person can act on.
pub fn describe_upstream(message: &str) -> String {
    match message {
        "INVALID_URI" => "BrickLink does not know that lookup.".into(),
        "BAD_OAUTH_REQUEST" => "BrickLink rejected the API credentials.".into(),
        "INVALID_DATA" => "BrickLink did not recognise that set number.".into(),
        "RESOURCE_NOT_FOUND" => "BrickLink has no such set.".into(),
        // Worth naming explicitly: this is the failure a collector will actually
        // hit, and "try again tomorrow" is the correct advice.
        m if m.contains("RATE") || m.contains("LIMIT") => {
            "The BrickLink request limit is reached; try again later.".into()
        }
        other => format!("BrickLink said: {other}."),
    }
}

/// BrickLink wraps everything in `{"meta":{...},"data":...}`.
pub fn parse_envelope(body: &serde_json::Value) -> ApiResult<serde_json::Value> {
    let code = body
        .get("meta")
        .and_then(|m| m.get("code"))
        .and_then(|c| c.as_i64())
        .unwrap_or(0);
    if code != 200 && code != 201 && code != 204 {
        let message = body
            .get("meta")
            .and_then(|m| m.get("message"))
            .and_then(|m| m.as_str())
            .unwrap_or("unknown");
        let status = http_status_for(u16::try_from(code).unwrap_or(0));
        return Err(upstream_error(message, status));
    }
    Ok(body.get("data").cloned().unwrap_or(serde_json::Value::Null))
}

// ---------------------------------------------------------------- wire types

/// `/items/SET/{no}` — only the members used are declared; serde ignores the rest.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct SetItem {
    #[serde(default)]
    pub no: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub year_released: Option<i64>,
    #[serde(default)]
    pub category_id: i64,
    #[serde(default)]
    pub category_name: String,
}

/// One row of `/items/SET/{no}/subsets`. Fields are `default`ed because
/// BrickLink omits them for some item types (a minifig has no colour, for one).
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct SetSubset {
    #[serde(default)]
    pub item_type: String,
    #[serde(default)]
    pub item_no: String,
    #[serde(default)]
    pub item_name: String,
    #[serde(default)]
    pub color_name: String,
    #[serde(default)]
    pub quantity: i64,
    /// Counterparts and extra items are not part of the build; counting them
    /// would inflate the piece total.
    #[serde(default)]
    pub is_counterpart: bool,
    #[serde(default)]
    pub is_alternate: bool,
}

pub fn build_set_info(number: &str, item: SetItem, subsets: Vec<SetSubset>) -> SetInfo {
    let mut pieces = 0i64;
    let mut minifigs = 0i64;
    let mut rows = Vec::with_capacity(subsets.len());

    for row in subsets {
        // Alternates and counterparts are duplicates or spares: a set's piece
        // count is the primary build only.
        if row.is_counterpart || row.is_alternate {
            continue;
        }
        match row.item_type.as_str() {
            "PART" => pieces += row.quantity,
            "MINIFIG" => minifigs += row.quantity,
            // Instruction books, boxes, gear: not pieces.
            _ => continue,
        }
        rows.push(SubsetRow {
            item_type: row.item_type,
            item_no: row.item_no,
            item_name: row.item_name,
            color_name: row.color_name,
            quantity: row.quantity,
            is_counterpart: row.is_counterpart,
        });
    }

    SetInfo {
        set_number: if item.no.is_empty() {
            number.to_string()
        } else {
            item.no
        },
        name: item.name,
        category_id: item.category_id,
        category_name: item.category_name,
        year_released: item.year_released,
        piece_count: pieces,
        minifig_count: minifigs,
        distinct_parts: rows.len() as i64,
        subsets: rows,
        // Overwritten by `fetch_set`, which is the only caller that knows whether
        // a request was actually spent.
        from_cache: false,
    }
}
