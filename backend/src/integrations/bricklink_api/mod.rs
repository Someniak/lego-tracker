//! BrickLink API client: optional inventory detail (OAuth 1.0a).
//!
//! BrickLink authenticates with OAuth 1.0a (HMAC-SHA1); credentials are optional
//! and the app works without them. The client/cache lives in `client.rs`,
//! signing in `oauth.rs`, and envelope conversion in `parse.rs`.
pub mod client;
pub mod oauth;
pub mod parse;

pub use client::{BrickLink, SetInfo, SubsetRow, CACHE_TTL_DAYS};
