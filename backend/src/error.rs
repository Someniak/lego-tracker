use axum::Json;
/** Domain error type + the consistent JSON error envelope.
 *
 * Every non-2xx response leaves the API as the same shape the SPA's fetch
 * wrapper already understands:
 *
 * ```text
 * { "error": { "code": "...", "message": "..." } }
 * ```
 *
 * Handlers therefore never build error bodies by hand: they return
 * `Result<T, ServiceError>` and `api::error` does the rest.
 */
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    /// A domain rule was violated (duplicate set number, negative quantity…).
    #[error("{message}")]
    Domain {
        code: String,
        message: String,
        status: StatusCode,
    },
    #[error("{0}")]
    Unauthorized(String),
    #[error("{0}")]
    Forbidden(String),
    /// Anything the client cannot fix: surfaced as a 500 with a stable code.
    #[error("{0}")]
    Internal(String),
}

impl ServiceError {
    pub fn domain(code: &str, message: impl Into<String>, status: StatusCode) -> Self {
        Self::Domain {
            code: code.to_string(),
            message: message.into(),
            status,
        }
    }

    pub fn bad_request(code: &str, message: impl Into<String>) -> Self {
        Self::domain(code, message, StatusCode::BAD_REQUEST)
    }

    pub fn conflict(code: &str, message: impl Into<String>) -> Self {
        Self::domain(code, message, StatusCode::CONFLICT)
    }

    pub fn not_found(code: &str, message: impl Into<String>) -> Self {
        Self::domain(code, message, StatusCode::NOT_FOUND)
    }

    pub fn status(&self) -> StatusCode {
        match self {
            Self::Domain { status, .. } => *status,
            Self::Unauthorized(_) => StatusCode::UNAUTHORIZED,
            Self::Forbidden(_) => StatusCode::FORBIDDEN,
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    /// Stable machine-readable code; the SPA switches on this, never on prose.
    pub fn code(&self) -> &str {
        match self {
            Self::Domain { code, .. } => code,
            Self::Unauthorized(_) => "not_authenticated",
            Self::Forbidden(_) => "forbidden",
            Self::Internal(_) => "internal",
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::Domain { message, .. } => message.clone(),
            other => other.to_string(),
        }
    }
}

/// Database failures are never echoed to the client — a SQL message leaks schema
/// and sometimes parameter values. Log the real cause, answer 500.
impl From<sqlx::Error> for ServiceError {
    fn from(err: sqlx::Error) -> Self {
        match err {
            sqlx::Error::RowNotFound => ServiceError::not_found("not_found", "Not found."),
            // A unique index fired. The services add the precise message, this is
            // the backstop for a check they missed.
            sqlx::Error::Database(db) if db.is_unique_violation() => {
                ServiceError::conflict("duplicate", "That record already exists.")
            }
            other => {
                tracing::error!(error = %other, "database error");
                ServiceError::Internal("Something went wrong.".into())
            }
        }
    }
}

#[derive(Serialize)]
struct ErrorBody {
    code: String,
    message: String,
}

#[derive(Serialize)]
struct ErrorEnvelope {
    error: ErrorBody,
}

impl IntoResponse for ServiceError {
    fn into_response(self) -> Response {
        let status = self.status();
        // Internal failures are logged where the underlying cause is still
        // available (e.g. `From<sqlx::Error>`); this layer only shapes the
        // client-facing envelope and must not log the same error twice.
        let body = ErrorEnvelope {
            error: ErrorBody {
                code: self.code().to_string(),
                message: self.message(),
            },
        };
        (status, Json(body)).into_response()
    }
}

pub type ApiResult<T> = Result<T, ServiceError>;
