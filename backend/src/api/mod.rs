//! HTTP API and SPA handlers, one module per resource.
//! Handlers parse and delegate to `services/`; `routes.rs` wires the table.
mod auth;
mod catalog;
mod copies;
mod export;
mod health;
mod kits;
mod pricing;
mod routes;
mod security;
mod settings;
mod spa;
mod stats;

pub use routes::router;
