//! Pricing service: cached market quotes, totals and explicit rescans.
//!
//! `list` reads only from SQLite; `refresh`/`refresh_all` are the only paths
//! that spend requests. Pure row/total rules live in `rules.rs`, persistence
//! in `store.rs`, and rescan orchestration in `refresh.rs`.

mod history;
mod list;
pub mod models;
mod refresh;
pub mod rules;
mod status;
mod store;

pub use history::kit_history;
pub use list::list;
pub use models::{
    ActiveSetProgress, KitPriceHistory, PriceHistoryPoint, PriceList, PriceRow, PriceTotals,
    RefreshStatus, RefusedSource, RescanFailure, RescanReport, STALE_AFTER_DAYS, SourceInfo,
    SourceProgress, TotalSource,
};
pub use refresh::{refresh, refresh_all};
pub use status::refresh_status;
pub(crate) use store::cached_quote;
