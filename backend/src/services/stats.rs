/** Collection totals: the numbers on the dashboard.
 *
 * The definitions are stated in the repository SQL:
 *   * a live copy is not soft-deleted and not sold;
 *   * owned pieces = Σ (copy.quantity × kit.piece_count);
 *   * a copy's value = appraised value when set, else the kit's retail price × qty;
 *   * the collection's worth = live kit copies.
 *
 * This service assembles the repository rows into the screen's response.
 */
use sqlx::SqlitePool;

use crate::error::ApiResult;
use crate::models::{ConditionStat, OwnerId, StatsOut, ThemeStat};
use crate::repositories::stats as repo;

pub async fn collection_stats(pool: &SqlitePool, owner_id: OwnerId) -> ApiResult<StatsOut> {
    let (kits, copies, kit_pieces, kits_value, total_spent, total_spent_known) =
        repo::kit_totals(pool, owner_id).await?;
    let (sold_count, sold_value) = repo::sold_totals(pool, owner_id).await?;
    let themes = repo::theme_totals(pool, owner_id).await?;
    let by_condition = repo::condition_totals(pool, owner_id).await?;

    Ok(StatsOut {
        kits,
        copies,
        kit_pieces,
        total_pieces: kit_pieces,
        kits_value_cents: kits_value,
        total_value_cents: kits_value,
        total_spent_cents: total_spent,
        total_spent_known: total_spent_known != 0,
        sold_count,
        sold_value_cents: sold_value,
        themes: themes
            .into_iter()
            .map(|(theme, kits, pieces, value_cents)| ThemeStat {
                theme,
                kits,
                pieces,
                value_cents,
            })
            .collect(),
        by_condition: by_condition
            .into_iter()
            .map(
                |(condition, copies, value_cents, spent_cents, spent_known)| ConditionStat {
                    condition,
                    copies,
                    value_cents,
                    spent_cents,
                    spent_known: spent_known != 0,
                },
            )
            .collect(),
    })
}
