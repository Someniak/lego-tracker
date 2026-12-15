//! Export build orchestration: query the same services the screens use.
use sqlx::SqlitePool;

use crate::error::{ApiResult, ServiceError};
use crate::models::OwnerId;
use crate::services::{copies, kits, parts, stats};

use super::render;

/// A generated workbook, ready to stream to the client.
pub struct Export {
    pub filename: String,
    pub bytes: Vec<u8>,
}

/// Build the workbook for one owner.
///
/// The same three queries the screens use, so the export cannot drift from the
/// UI. Every query is scoped by `owner_id`.
pub async fn build(pool: &SqlitePool, owner_id: OwnerId) -> ApiResult<Export> {
    let totals = stats::collection_stats(pool, owner_id).await?;
    // Sorted by set number: the export is for reading in a spreadsheet, where a
    // stable, predictable order beats "recently touched".
    let kit_rows = kits::list_kits(pool, owner_id, None, None, "set").await?;
    // Sold copies included and flagged, so the file is a complete ledger.
    let copy_rows = copies::list_copies(pool, owner_id, None, true, false).await?;
    let part_rows = parts::list_parts(pool, owner_id, None, None).await?;

    let bytes = tokio::task::spawn_blocking(move || {
        render::render(&totals, &kit_rows, &copy_rows, &part_rows)
    })
    .await
    .map_err(|err| {
        tracing::error!(error = %err, "export task panicked");
        ServiceError::Internal("The export failed.".into())
    })??;

    Ok(Export {
        filename: format!(
            "lego-collection-{}.xlsx",
            chrono::Utc::now().format("%Y-%m-%d")
        ),
        bytes,
    })
}
