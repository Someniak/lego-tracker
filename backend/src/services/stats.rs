/** Collection totals: the numbers on the dashboard, in one round trip.
 *
 * The definitions here are the whole point of the app, so they are stated once:
 *
 *   * a *live* copy is one that is not soft-deleted and not sold;
 *   * owned pieces = Σ (copy.quantity × kit.piece_count) + Σ part.quantity;
 *   * a copy's value = appraised value when set, else the kit's retail price,
 *     times quantity;
 *   * the collection's worth = live kit copies + loose parts.
 *
 * Every SQL fragment below repeats those rules rather than deriving them from
 * another endpoint, because a dashboard that disagrees with the list screen is
 * worse than one that is slow.
 */
use sqlx::SqlitePool;

use crate::error::ApiResult;
use crate::models::{ConditionStat, StatsOut, ThemeStat};

pub async fn collection_stats(pool: &SqlitePool, owner_id: i64) -> ApiResult<StatsOut> {
    // Kit-side totals, aggregated over live copies only.
    let (kits, copies, kit_pieces, kits_value, total_spent): (i64, i64, i64, i64, i64) =
        sqlx::query_as(
            r#"
            SELECT
              (SELECT COUNT(*) FROM kits WHERE owner_id = ? AND is_deleted = 0),
              COALESCE(SUM(c.quantity), 0),
              COALESCE(SUM(c.quantity * k.piece_count), 0),
              COALESCE(SUM(c.quantity * COALESCE(c.value_cents, k.retail_price_cents)), 0),
              COALESCE(SUM(c.quantity * c.purchase_price_cents), 0)
              FROM copies c
              JOIN kits k ON k.id = c.kit_id
             WHERE c.owner_id = ? AND c.is_deleted = 0 AND c.sold_at IS NULL
               AND k.is_deleted = 0
            "#,
        )
        .bind(owner_id)
        .bind(owner_id)
        .fetch_one(pool)
        .await?;

    // Loose parts.
    let (parts_rows, part_pieces, parts_value): (i64, i64, i64) = sqlx::query_as(
        r#"
        SELECT COALESCE(COUNT(*), 0),
               COALESCE(SUM(quantity), 0),
               COALESCE(SUM(quantity * unit_value_cents), 0)
          FROM parts
         WHERE owner_id = ? AND is_deleted = 0
        "#,
    )
    .bind(owner_id)
    .fetch_one(pool)
    .await?;

    // The sold ledger: what left the collection and what it fetched. Summed over
    // quantity so selling a row of three counts as three.
    let (sold_count, sold_value): (i64, i64) = sqlx::query_as(
        r#"
        SELECT COALESCE(SUM(quantity), 0),
               COALESCE(SUM(quantity * sold_price_cents), 0)
          FROM copies
         WHERE owner_id = ? AND is_deleted = 0 AND sold_at IS NOT NULL
           AND sold_price_cents IS NOT NULL
        "#,
    )
    .bind(owner_id)
    .fetch_one(pool)
    .await?;

    let themes: Vec<(String, i64, i64, i64)> = sqlx::query_as(
        r#"
        SELECT COALESCE(NULLIF(k.theme, ''), '—') AS theme,
               COUNT(DISTINCT k.id),
               COALESCE(SUM(c.quantity * k.piece_count), 0),
               COALESCE(SUM(c.quantity * COALESCE(c.value_cents, k.retail_price_cents)), 0)
          FROM kits k
          LEFT JOIN copies c
                 ON c.kit_id = k.id AND c.is_deleted = 0 AND c.sold_at IS NULL
         WHERE k.owner_id = ? AND k.is_deleted = 0
         GROUP BY COALESCE(NULLIF(k.theme, ''), '—')
         ORDER BY 4 DESC, 1 COLLATE NOCASE
        "#,
    )
    .bind(owner_id)
    .fetch_all(pool)
    .await?;

    let by_condition: Vec<(String, i64, i64)> = sqlx::query_as(
        r#"
        SELECT c.condition,
               COALESCE(SUM(c.quantity), 0),
               COALESCE(SUM(c.quantity * COALESCE(c.value_cents, k.retail_price_cents)), 0)
          FROM copies c
          JOIN kits k ON k.id = c.kit_id
         WHERE c.owner_id = ? AND c.is_deleted = 0 AND c.sold_at IS NULL
           AND k.is_deleted = 0
         GROUP BY c.condition
         ORDER BY 3 DESC
        "#,
    )
    .bind(owner_id)
    .fetch_all(pool)
    .await?;

    Ok(StatsOut {
        kits,
        copies,
        parts_rows,
        kit_pieces,
        part_pieces,
        total_pieces: kit_pieces + part_pieces,
        kits_value_cents: kits_value,
        parts_value_cents: parts_value,
        total_value_cents: kits_value + parts_value,
        total_spent_cents: total_spent,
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
            .map(|(condition, copies, value_cents)| ConditionStat {
                condition,
                copies,
                value_cents,
            })
            .collect(),
    })
}
