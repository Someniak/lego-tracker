//! What each set in the collection is worth on the market **right now**.
//!
//! Three numbers per set, and they are deliberately three:
//!
//! * the **introduction price** — what LEGO asked at launch (the catalog's RRP,
//!   else the retail price you recorded);
//! * the **unopened** price — what a sealed box fetches today;
//! * the **opened** price — what a used, complete copy fetches today.
//!
//! The market figures come from the public sources in `crate::prices`. **Every**
//! source is asked, and the figure shown is the **mean** of what each one says.
//! Each row keeps every source's own number, so a BrickOwl figure and a Brickset
//! one are never collapsed into an average with no workings behind it.
//!
//! Two rules carried over from `services::catalog`:
//!
//! * **Reading is free.** `list` never touches the network. It answers from the
//!   permanent cache, so the screen opens instantly and works offline.
//! * **Only an explicit rescan spends a request.** `refresh` asks the sources
//!   once and rewrites the cache row — including `fetched_at`, which is what
//!   makes "as of <date>" honest.
use sqlx::SqlitePool;

use crate::catalog;
use crate::error::{ApiResult, ServiceError};
use crate::prices::{Quote, SourceId, SourceValue, Sources};

/// How old a price snapshot may get before the UI calls it stale.
///
/// Not a cache expiry — the cached facts are still correct and still served.
/// A market figure is a quote, and a month-old quote is worth flagging.
pub const STALE_AFTER_DAYS: i64 = 30;

/// One set, with every price the tool knows.
#[derive(Debug, serde::Serialize)]
pub struct PriceRow {
    pub kit_id: i64,
    pub set_number: String,
    pub name: String,
    pub theme: String,
    /// Live boxes of this set, summed over every condition.
    pub owned_count: i64,
    /// Live **sealed** boxes of this set. A sealed price only applies to these,
    /// so this is the count the sealed total multiplies by.
    pub sealed_count: i64,
    /// Live **opened** boxes: every condition other than sealed.
    pub opened_count: i64,
    /// LEGO's introduction price in cents, when we know it.
    pub intro_cents: Option<i64>,
    /// Where `intro_cents` came from: `"catalog"` (the RRP on the set page),
    /// `"recorded"` (the retail price in your own kit row) or `"none"`.
    pub intro_source: &'static str,
    /// True when the catalog's RRP is an aftermarket estimate rather than a
    /// shelf price — a retired set it never sold itself.
    pub intro_is_estimate: bool,
    /// What a sealed box fetches today: the mean of every sealed figure found.
    pub unopened_cents: Option<i64>,
    /// What an opened, complete copy fetches today: the mean of every opened figure.
    pub opened_cents: Option<i64>,
    /// The individual sealed figures behind `unopened_cents`, one per source, so
    /// the row can show its workings instead of an average from nowhere.
    pub sealed_sources: Vec<SourceValue>,
    /// The individual opened figures behind `opened_cents`.
    pub opened_sources: Vec<SourceValue>,
    /// The public sources that contributed a figure to this row, or empty when
    /// there are none. A stable lowercase string the SPA switches on.
    pub market_sources: Vec<String>,
    /// How many live listings the figure was drawn from, when any source says.
    /// `None` is "not stated", which is not the same as zero.
    pub market_listings: Option<i64>,
    /// When the market figures were read. `None` means never looked up.
    pub fetched_at: Option<String>,
    /// True when `fetched_at` is older than `STALE_AFTER_DAYS`.
    pub is_stale: bool,
    /// False when this set has no cached page at all, so the UI offers a first
    /// lookup instead of showing a price of zero.
    pub has_price: bool,
}

/// The whole screen in one response, totals included, so the table and its
/// headline can never disagree.
#[derive(Debug, serde::Serialize)]
pub struct PriceList {
    pub rows: Vec<PriceRow>,
    /// Shown in the UI so a collector knows where the numbers come from.
    pub source: &'static str,
    /// Every source the rescan asks, in the order it asks them. The UI lists
    /// these so the fallback order is visible rather than implied.
    pub sources: Vec<SourceInfo>,
    /// The rule behind each row's `is_stale`.
    pub stale_after_days: i64,
    pub totals: PriceTotals,
}

/// One entry in the source chain, for the UI's "where do these come from" panel.
#[derive(Debug, serde::Serialize)]
pub struct SourceInfo {
    pub id: &'static str,
    pub label: &'static str,
    /// True for the source that priced the most rows, so the UI can lead with it.
    pub primary: bool,
    /// How many sets this source contributed a figure for. Zero is honest: the
    /// source was asked and had nothing, which is different from not not asked.
    pub priced_sets: i64,
}

/// What the collection would fetch at today's prices.
///
/// Every total multiplies by the number of live copies, because that is what you
/// would actually be selling. A set you own none of contributes nothing: it
/// still appears in the table, but it is not part of the estimate.
///
/// Percentages are **signed integers** (a 5% drop is `-5`), and are `None` when
/// there is nothing honest to divide by — no introduction price, or a zero one.
/// A zero percent would claim the set held its value exactly.
#[derive(Debug, serde::Serialize)]
pub struct PriceTotals {
    /// Live boxes across every set.
    pub copies: i64,
    /// The same boxes split by condition. Every box is exactly one of these, so
    /// they sum to `copies` — which is what keeps the two headline figures from
    /// each counting the other's boxes.
    pub sealed_boxes: i64,
    pub opened_boxes: i64,
    /// How many of those boxes the corresponding figure actually covers — a
    /// sealed box whose set has no sealed price is not in `unopened_cents`. The
    /// cards print this rather than the raw count, so a figure covering four of
    /// eight boxes cannot be captioned as if it covered all eight.
    pub sealed_boxes_priced: i64,
    pub opened_boxes_priced: i64,
    /// Sets listed, and how many of them have a market price at all.
    pub sets: i64,
    pub sets_priced: i64,
    /// Introduction price × copies, over the sets whose RRP is known.
    pub intro_cents: i64,
    /// Today's sealed value: each sealed mean × the **sealed** boxes owned.
    pub unopened_cents: i64,
    /// Today's opened value: each opened mean × the **opened** boxes owned.
    pub opened_cents: i64,
    /// Sealed + opened: what the whole collection is worth if you sold every box
    /// both ways. The headline figure the collector asked for.
    pub combined_cents: i64,
    /// The same boxes at introduction prices — the boxes the two market figures
    /// cover, so the printed base and the percentage describe the same thing.
    /// A set with no market price has no place in it.
    pub combined_intro_cents: i64,
    /// How many sets carry both an introduction price and a market price — the
    /// only rows a gain can be computed from, and stated so the UI can say so.
    pub compared_sets: i64,
    /// `(unopened - intro) × sealed boxes`, over the compared sets only. Signed:
    /// a set that lost value is a negative number, not a zero.
    pub unopened_gain_cents: i64,
    pub opened_gain_cents: i64,
    /// The same two gains as signed whole percentages.
    pub unopened_gain_pct: Option<i64>,
    pub opened_gain_pct: Option<i64>,
    /// The combined figure against the same boxes at introduction.
    pub combined_gain_cents: i64,
    pub combined_gain_pct: Option<i64>,
    /// Which sources contributed, per condition, and how many sets each priced.
    /// This is what lets the screen say "sealed: Brickset, BrickOwl" rather than
    /// presenting a mean with no provenance.
    pub sealed_sources: Vec<TotalSource>,
    pub opened_sources: Vec<TotalSource>,
}

/// One source's share of the totals: which condition it priced, and over how
/// many sets. Counts rather than euro amounts, because the mean makes a per-set
/// euro contribution ambiguous and a count is what explains the figure.
#[derive(Debug, serde::Serialize)]
pub struct TotalSource {
    pub id: &'static str,
    pub label: &'static str,
    /// How many sets this source contributed a figure for. One source can price
    /// both conditions, so the two lists are counted independently.
    pub sets: i64,
}

/// A kit row plus its owned-copy count: the only collection data this module
/// needs, and the same definition of "owned" the rest of the app uses.
#[derive(sqlx::FromRow)]
struct PriceKitRow {
    id: i64,
    set_number: String,
    name: String,
    theme: String,
    retail_price_cents: i64,
    owned_count: i64,
    sealed_count: i64,
    opened_count: i64,
}

/// Every listed set, costed at today's market price.
///
/// Reads only, and only from the database: no set page is fetched here even on a
/// cold cache. `refresh` is the one path that spends a request.
pub async fn list(pool: &SqlitePool, owner_id: i64) -> ApiResult<PriceList> {
    let kits: Vec<PriceKitRow> = sqlx::query_as(
        "SELECT k.id, k.set_number, k.name, k.theme, k.retail_price_cents,
                COALESCE(agg.copies, 0) AS owned_count,
                COALESCE(agg.sealed, 0) AS sealed_count,
                COALESCE(agg.opened, 0) AS opened_count
           FROM kits k
           LEFT JOIN (
               SELECT c.kit_id,
                      SUM(c.quantity) AS copies,
                      SUM(CASE WHEN c.condition = 'sealed' THEN c.quantity ELSE 0 END) AS sealed,
                      SUM(CASE WHEN c.condition = 'sealed' THEN 0 ELSE c.quantity END) AS opened
                 FROM copies c
                WHERE c.is_deleted = 0 AND c.sold_at IS NULL
                GROUP BY c.kit_id
           ) agg ON agg.kit_id = k.id
          WHERE k.owner_id = ? AND k.is_deleted = 0
          ORDER BY k.set_number COLLATE NOCASE ASC",
    )
    .bind(owner_id)
    .fetch_all(pool)
    .await?;

    // Normalise once, so the cache keys asked for are exactly the ones a
    // rescan would have written (`10305-1`).
    let keys: Vec<Option<String>> = kits
        .iter()
        .map(|kit| catalog::normalize_set_number(&kit.set_number))
        .collect();

    let wanted: Vec<String> = keys.iter().flatten().cloned().collect();
    let cached = cached_quotes(pool, &wanted).await?;
    let now = chrono::Utc::now();

    let rows: Vec<PriceRow> = kits
        .into_iter()
        .zip(keys)
        .map(|(kit, number)| match number {
            Some(number) => match cached.get(&number) {
                Some(hit) => row_from(kit, Some(hit), now),
                None => row_from(kit, None, now),
            },
            // A set number that cannot be one has no catalog page and no
            // market price. It must not be queried for either.
            None => row_from(kit, None, now),
        })
        .collect();

    let totals = totals_of(&rows);

    // The chain, in the order it is asked, with the sources that actually
    // contributed figures marked. "primary" is the one that priced the most
    // rows; because every source is now asked, several can be primary-ish, so
    // the flag is advisory and `priced_sets` carries the real detail.
    let usage = source_usage(&rows);
    let sources = [SourceId::Brickset, SourceId::BrickOwl, SourceId::BrickLink]
        .into_iter()
        .map(|id| SourceInfo {
            id: id.as_str(),
            label: id.label(),
            primary: usage.first().map(|(top, _)| *top) == Some(id),
            priced_sets: usage
                .iter()
                .find(|(seen, _)| *seen == id)
                .map(|(_, count)| *count as i64)
                .unwrap_or(0),
        })
        .collect();

    Ok(PriceList {
        rows,
        source: usage.first().map(|(id, _)| id.label()).unwrap_or("none"),
        sources,
        stale_after_days: STALE_AFTER_DAYS,
        totals,
    })
}

/// Re-ask the price sources for one set and answer the row it now produces.
///
/// The set must already be in the caller's collection. That is not red tape:
/// without it this endpoint would be a general-purpose proxy for hammering the
/// sources with any number a client cared to send.
pub async fn refresh(
    pool: &SqlitePool,
    sources: &Sources,
    owner_id: i64,
    set_number: &str,
) -> ApiResult<PriceRow> {
    let (row, _refused) = refresh_tracked(pool, sources, owner_id, set_number).await?;
    Ok(row)
}

/// The same rescan, but also saying which sources refused.
///
/// `refresh` answers a row and nothing else, because that is what the endpoint
/// returns. A full run also wants to report a blocked source, and it should not
/// have to ask the sources a second time to find out.
async fn refresh_tracked(
    pool: &SqlitePool,
    sources: &Sources,
    owner_id: i64,
    set_number: &str,
) -> ApiResult<(PriceRow, Vec<SourceId>)> {
    let normalized = catalog::normalize_set_number(set_number).ok_or_else(|| {
        ServiceError::bad_request(
            "invalid_set_number",
            "A set number is letters and digits, like 10305.",
        )
    })?;

    let kit: Option<PriceKitRow> = sqlx::query_as(
        "SELECT k.id, k.set_number, k.name, k.theme, k.retail_price_cents,
                COALESCE(agg.copies, 0) AS owned_count,
                COALESCE(agg.sealed, 0) AS sealed_count,
                COALESCE(agg.opened, 0) AS opened_count
           FROM kits k
           LEFT JOIN (
               SELECT c.kit_id,
                      SUM(c.quantity) AS copies,
                      SUM(CASE WHEN c.condition = 'sealed' THEN c.quantity ELSE 0 END) AS sealed,
                      SUM(CASE WHEN c.condition = 'sealed' THEN 0 ELSE c.quantity END) AS opened
                 FROM copies c
                WHERE c.is_deleted = 0 AND c.sold_at IS NULL
                GROUP BY c.kit_id
           ) agg ON agg.kit_id = k.id
          WHERE k.owner_id = ? AND k.is_deleted = 0
            AND k.set_number IN (?, ?)",
    )
    .bind(owner_id)
    .bind(set_number.trim())
    .bind(&normalized)
    .fetch_optional(pool)
    .await?;

    let Some(kit) = kit else {
        return Err(ServiceError::not_found(
            "kit_not_found",
            "That set is not in your collection.",
        ));
    };

    // The name is what BrickOwl's URL is built from, so it has to come from the
    // kit rather than the request.
    let (quote, refused) = ask_every_source(sources, &normalized, &kit.name)?;
    let fetched_at = store_quote(pool, &normalized, &quote).await?;

    let row = row_from(
        kit,
        Some(&CachedQuote { quote, fetched_at }),
        chrono::Utc::now(),
    );
    Ok((row, refused))
}

/// Ask every source for one set, pausing briefly between them.
///
/// `Sources::quote` is the pure version (used by the probe and the unit tests);
/// this is the one a rescan uses, because a rescan is the path that can actually
/// get the app rate-limited. It also reports which sources refused, so a run can
/// say that a mean was taken over fewer figures than expected.
fn ask_every_source(
    sources: &Sources,
    normalized: &str,
    name: &str,
) -> ApiResult<(Quote, Vec<SourceId>)> {
    let mut combined = Quote::default();
    let mut first_error: Option<ServiceError> = None;
    let mut answered = 0usize;
    let mut refused: Vec<SourceId> = Vec::new();

    for (index, source) in [SourceId::Brickset, SourceId::BrickOwl, SourceId::BrickLink]
        .into_iter()
        .enumerate()
    {
        if index > 0 {
            std::thread::sleep(SOURCE_GAP);
        }
        match sources.ask_one(source, normalized, name) {
            Ok(quote) => {
                answered += 1;
                combined.absorb(quote);
            }
            Err(err) => {
                tracing::debug!(
                    source = source.as_str(),
                    %normalized,
                    code = err.code(),
                    "price source did not answer"
                );
                refused.push(source);
                if first_error.is_none() {
                    first_error = Some(err);
                }
            }
        }
    }

    if answered == 0 {
        return Err(first_error.unwrap_or_else(|| {
            ServiceError::domain(
                "price_unavailable",
                "No price source could be read for that set.",
                axum::http::StatusCode::BAD_GATEWAY,
            )
        }));
    }
    Ok((combined, refused))
}

/// How long to wait between two sets in a full rescan.
///
/// 400 ms is roughly what a person clicking through the catalog produces. The
/// point is to stay under the rate limiter that answers 429, not to be fast: the
/// run is explicit, and a minute for sixty sets is a fine trade for not having
/// the catalog throttle the app for everyone.
const RESCAN_GAP: std::time::Duration = std::time::Duration::from_millis(400);

/// How long to wait between two **sources** for the same set.
///
/// A mean needs every source asked, which tripled the requests a full rescan
/// makes, and three GETs to the same host in one millisecond is how a free page
/// starts answering 429. A short gap spreads them out without making a rescan of
/// sixty sets take appreciably longer (two extra pauses per set).
const SOURCE_GAP: std::time::Duration = std::time::Duration::from_millis(250);

/// What a full rescan did.
///
/// Counts rather than a bare "done": a collector rescanning sixty sets wants to
/// know that three did not update, and which three.
#[derive(Debug, serde::Serialize)]
pub struct RescanReport {
    /// Sets that now carry a market figure — at least one source answered.
    pub refreshed: i64,
    /// Sets that were read without error but produced **no** market figure: every
    /// source answered, none had a price. Counted separately from `refreshed`
    /// because "rescanned" and "now has a price" are different claims, and
    /// reporting the former as the latter is how a screen shows a total that the
    /// rows below it do not support.
    pub unpriced: i64,
    /// Sets whose page could not be read. Listed rather than counted away, so
    /// the UI can name them and a retry is targeted.
    pub failed: Vec<RescanFailure>,
    /// Every listed set, whether or not it needed a request.
    pub total: i64,
    /// Sources that refused at least one request during the run, and for how many
    /// sets. Empty is the normal case. This exists because a blocked source is
    /// otherwise invisible: it contributes nothing to the mean, and the screen
    /// would report an average taken over fewer figures than expected.
    pub refused: Vec<RefusedSource>,
}

/// A source that refused requests during a rescan.
#[derive(Debug, serde::Serialize)]
pub struct RefusedSource {
    pub id: &'static str,
    pub label: &'static str,
    /// How many sets this source refused to answer for.
    pub sets: i64,
}

#[derive(Debug, serde::Serialize)]
pub struct RescanFailure {
    pub set_number: String,
    /// The stable code from `ServiceError`, so the SPA can branch on it.
    pub code: String,
    pub message: String,
}

/// Re-read the catalog page for every set in the collection.
///
/// This is the one operation that spends a request per set, so it is explicit
/// and never triggered by a page load. Requests are sequential with a short gap:
/// the catalog is a free public page, and a parallel burst is how a scraper earns
/// a 429 for everybody.
///
/// A failure is recorded and the run continues. Aborting on the third of sixty
/// sets would leave the collection half-rescanned with no record of where it
/// stopped, which is worse than a complete run with three named failures.
pub async fn refresh_all(
    pool: &SqlitePool,
    sources: &Sources,
    owner_id: i64,
) -> ApiResult<RescanReport> {
    let numbers: Vec<String> = sqlx::query_scalar(
        "SELECT set_number FROM kits
          WHERE owner_id = ? AND is_deleted = 0
          ORDER BY set_number COLLATE NOCASE ASC",
    )
    .bind(owner_id)
    .fetch_all(pool)
    .await?;

    let total = numbers.len() as i64;
    let mut refreshed = 0i64;
    let mut unpriced = 0i64;
    let mut failed = Vec::new();
    // Which sources refused, and how often. A source that is silently walled off
    // would otherwise look identical to a source that simply had no figure, and
    // the collector would never learn that a mean was taken over fewer figures.
    let mut refused: Vec<(SourceId, usize)> = Vec::new();

    for (index, number) in numbers.iter().enumerate() {
        // One gap *between* requests, not after the last: a scan of a single set
        // should not leave the caller waiting for a pause it will never use.
        if index > 0 {
            tokio::time::sleep(RESCAN_GAP).await;
        }

        match refresh_tracked(pool, sources, owner_id, number).await {
            // A row read without error but with no figure is not "refreshed" in
            // the sense the report implies. It is its own outcome.
            Ok((row, refused_now)) => {
                if row.has_price {
                    refreshed += 1;
                } else {
                    unpriced += 1;
                }
                for id in refused_now {
                    match refused.iter_mut().find(|(seen, _)| *seen == id) {
                        Some((_, count)) => *count += 1,
                        None => refused.push((id, 1)),
                    }
                }
            }
            Err(err) => {
                tracing::warn!(set = %number, code = err.code(), "price rescan failed for a set");
                failed.push(RescanFailure {
                    set_number: number.clone(),
                    code: err.code().to_string(),
                    message: err.message(),
                });
            }
        }
    }

    Ok(RescanReport {
        refreshed,
        unpriced,
        failed,
        refused: refused_sources(refused),
        total,
    })
}

/// The sources that refused, as the report shows them.
fn refused_sources(counts: Vec<(SourceId, usize)>) -> Vec<RefusedSource> {
    let mut out: Vec<RefusedSource> = counts
        .into_iter()
        .map(|(id, sets)| RefusedSource {
            id: id.as_str(),
            label: id.label(),
            sets: sets as i64,
        })
        .collect();
    out.sort_by_key(|entry| entry.id);
    out
}

/// A quote as it sits in the cache: the figures, and when they were read.
///
/// There is no `source` field because a quote is now an aggregate: its own
/// `sealed_values` / `opened_values` each carry the source that gave them, which
/// is strictly more information than one label could hold.
struct CachedQuote {
    quote: Quote,
    fetched_at: String,
}

/// Write a quote and its provenance, replacing whatever was there.
///
/// `fetched_at` is written by this function and read back, so "as of <date>" is
/// the moment the sources answered rather than the moment the row was shaped.
/// The `source` column records the contributing sources as a comma-separated
/// list; it is for an operator reading the table, since the payload itself is
/// what every read path uses.
async fn store_quote(pool: &SqlitePool, set_number: &str, quote: &Quote) -> ApiResult<String> {
    let fetched_at = chrono::Utc::now().to_rfc3339();
    let payload = serde_json::to_string(quote).map_err(|err| {
        tracing::error!(error = %err, "could not serialise a price quote");
        ServiceError::Internal("The price could not be stored.".into())
    })?;
    let sources = quote
        .contributing_sources()
        .into_iter()
        .map(|id| id.as_str())
        .collect::<Vec<_>>()
        .join(",");

    sqlx::query(
        "INSERT INTO price_cache (set_number, source, payload, fetched_at)
         VALUES (?, ?, ?, ?)
         ON CONFLICT (set_number) DO UPDATE SET source = excluded.source,
                                                payload = excluded.payload,
                                                fetched_at = excluded.fetched_at",
    )
    .bind(set_number)
    .bind(&sources)
    .bind(&payload)
    .bind(&fetched_at)
    .execute(pool)
    .await?;

    Ok(fetched_at)
}

/// The cached quotes for the set numbers asked for.
///
/// Chunked because SQLite has a hard limit on bound parameters, and a collector
/// with a thousand sets would otherwise trip it. Every value is bound; only the
/// placeholder count varies.
async fn cached_quotes(
    pool: &SqlitePool,
    numbers: &[String],
) -> ApiResult<std::collections::HashMap<String, CachedQuote>> {
    const CHUNK: usize = 200;
    let mut out = std::collections::HashMap::with_capacity(numbers.len());

    for chunk in numbers.chunks(CHUNK) {
        if chunk.is_empty() {
            continue;
        }
        let placeholders = vec!["?"; chunk.len()].join(",");
        let sql = format!(
            "SELECT set_number, source, payload, fetched_at FROM price_cache
              WHERE set_number IN ({placeholders})"
        );
        let mut query = sqlx::query_as::<_, (String, String, String, String)>(&sql);
        for number in chunk {
            query = query.bind(number);
        }
        for (number, _sources, payload, fetched_at) in query.fetch_all(pool).await? {
            // A payload that no longer parses (the struct changed) is treated as
            // no quote rather than failing the whole screen.
            let Ok(quote) = serde_json::from_str::<Quote>(&payload) else {
                tracing::warn!(%number, "discarding unreadable price row");
                continue;
            };
            out.insert(number, CachedQuote { quote, fetched_at });
        }
    }
    Ok(out)
}

/// Parse a stored source name back into a `SourceId`.
///
/// Unknown names are rejected rather than defaulted: labelling a BrickOwl figure
/// as Brickset would be worse than showing nothing.
fn source_id_from(value: &str) -> Option<SourceId> {
    match value {
        "brickset" => Some(SourceId::Brickset),
        "brickowl" => Some(SourceId::BrickOwl),
        "bricklink" => Some(SourceId::BrickLink),
        _ => None,
    }
}

/// The sources that contributed the most rows, for the UI's summary line.
///
/// Counted from the rows rather than from a hard-coded chain: a source that
/// never actually answered should not be presented as a source of these figures.
fn source_usage(rows: &[PriceRow]) -> Vec<(SourceId, usize)> {
    let mut counts: Vec<(SourceId, usize)> = Vec::new();
    for row in rows {
        for name in &row.market_sources {
            let Some(id) = source_id_from(name) else {
                continue;
            };
            match counts.iter_mut().find(|(seen, _)| *seen == id) {
                Some((_, count)) => *count += 1,
                None => counts.push((id, 1)),
            }
        }
    }
    // Stable on the chain order rather than on discovery order, so the order
    // does not flip between two equally-used sources.
    counts.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| chain_rank(a.0).cmp(&chain_rank(b.0)))
    });
    counts
}

fn chain_rank(id: SourceId) -> u8 {
    match id {
        SourceId::Brickset => 0,
        SourceId::BrickOwl => 1,
        SourceId::BrickLink => 2,
    }
}

/// Shape one kit and its (optional) quote into a row.
///
/// Split out from the queries so the rules that need thought — which number is
/// the introduction price, what a missing field means, when a quote is stale —
/// are testable with no database.
fn row_from(
    kit: PriceKitRow,
    cached: Option<&CachedQuote>,
    now: chrono::DateTime<chrono::Utc>,
) -> PriceRow {
    let quote = cached.map(|c| &c.quote);

    // The source's own launch price is LEGO's shelf price, so it wins. The
    // retail price in the kit row is what you recorded (the form prefills it
    // from the same RRP), so it is the honest fallback rather than a blank.
    let (intro_cents, intro_source) = match quote.and_then(|q| q.intro_cents) {
        Some(cents) => (Some(cents), "catalog"),
        None if kit.retail_price_cents > 0 => (Some(kit.retail_price_cents), "recorded"),
        None => (None, "none"),
    };

    let fetched_at = cached.map(|c| c.fetched_at.clone());
    let is_stale = fetched_at
        .as_deref()
        .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
        .map(|at| (now - at.with_timezone(&chrono::Utc)).num_days() >= STALE_AFTER_DAYS)
        // An unreadable timestamp is not evidence of freshness.
        .unwrap_or(false);

    PriceRow {
        kit_id: kit.id,
        set_number: kit.set_number,
        name: kit.name,
        theme: kit.theme,
        owned_count: kit.owned_count,
        sealed_count: kit.sealed_count,
        opened_count: kit.opened_count,
        intro_cents,
        intro_source,
        intro_is_estimate: quote.is_some_and(|q| q.intro_is_estimate),
        unopened_cents: quote.and_then(|q| q.sealed_cents),
        opened_cents: quote.and_then(|q| q.opened_cents),
        // A cached row with no market figure is the same as no row: the UI must
        // offer a lookup rather than present a zero. The sources are the ones
        // that actually contributed a figure, in chain order.
        sealed_sources: quote.map(|q| q.sealed_values.clone()).unwrap_or_default(),
        opened_sources: quote.map(|q| q.opened_values.clone()).unwrap_or_default(),
        market_sources: quote
            .map(|q| {
                q.contributing_sources()
                    .into_iter()
                    .map(|id| id.as_str().to_string())
                    .collect()
            })
            .unwrap_or_default(),
        market_listings: quote.and_then(|q| q.listings),
        fetched_at,
        is_stale,
        has_price: quote.is_some_and(|q| q.has_market()),
    }
}

fn totals_of(rows: &[PriceRow]) -> PriceTotals {
    let mut totals = PriceTotals {
        copies: 0,
        sealed_boxes: 0,
        opened_boxes: 0,
        sealed_boxes_priced: 0,
        opened_boxes_priced: 0,
        sets: rows.len() as i64,
        sets_priced: 0,
        intro_cents: 0,
        unopened_cents: 0,
        opened_cents: 0,
        combined_cents: 0,
        combined_intro_cents: 0,
        compared_sets: 0,
        unopened_gain_cents: 0,
        opened_gain_cents: 0,
        unopened_gain_pct: None,
        opened_gain_pct: None,
        combined_gain_cents: 0,
        combined_gain_pct: None,
        sealed_sources: Vec::new(),
        opened_sources: Vec::new(),
    };

    // Bases for the percentages: the introduction price of the *same* boxes the
    // market figure covers. Dividing a market total by the whole collection's
    // introduction price would compare different boxes.
    let mut unopened_base = 0i64;
    let mut opened_base = 0i64;

    for row in rows {
        let copies = row.owned_count.max(0);
        let sealed_boxes = row.sealed_count.max(0);
        let opened_boxes = row.opened_count.max(0);
        totals.copies += copies;
        totals.sealed_boxes += sealed_boxes;
        totals.opened_boxes += opened_boxes;
        if row.has_price {
            totals.sets_priced += 1;
        }

        // Which sources priced this row, per condition. Counted for every set,
        // including one you own none of: the provenance line describes the
        // table, not the estimate.
        tally_sources(&mut totals.sealed_sources, &row.sealed_sources);
        tally_sources(&mut totals.opened_sources, &row.opened_sources);

        // Everything below is multiplied by the boxes you own **in that
        // condition**, so a set you own none of keeps its row but contributes
        // nothing to the estimate. Multiplying a sealed mean by every box would
        // count an opened copy as a sealed one and double the headline.
        if copies == 0 {
            continue;
        }

        if let Some(intro) = row.intro_cents {
            totals.intro_cents += intro * copies;
        }
        if let Some(unopened) = row.unopened_cents {
            totals.unopened_cents += unopened * sealed_boxes;
            totals.sealed_boxes_priced += sealed_boxes;
        }
        if let Some(opened) = row.opened_cents {
            totals.opened_cents += opened * opened_boxes;
            totals.opened_boxes_priced += opened_boxes;
        }

        // A gain is only meaningful where both numbers exist for the same boxes.
        if let (Some(intro), Some(unopened)) = (row.intro_cents, row.unopened_cents) {
            if sealed_boxes > 0 {
                totals.compared_sets += 1;
                totals.unopened_gain_cents += (unopened - intro) * sealed_boxes;
                unopened_base += intro * sealed_boxes;
            }
        }
        if let (Some(intro), Some(opened)) = (row.intro_cents, row.opened_cents) {
            if opened_boxes > 0 {
                totals.opened_gain_cents += (opened - intro) * opened_boxes;
                opened_base += intro * opened_boxes;
            }
        }
    }

    // Sealed + opened, and the same boxes valued at introduction. Computed from
    // the totals rather than summed per row so the two headline numbers can
    // never disagree with the figures printed beneath them. Every box is either
    // sealed or opened, so the two bases cover each box once.
    totals.combined_cents = totals.unopened_cents + totals.opened_cents;
    totals.combined_gain_cents = totals.unopened_gain_cents + totals.opened_gain_cents;
    // The base is the introduction price of the boxes the two market figures
    // actually cover — not the whole collection's, which would count sets that
    // have no market price and make the printed comparison a fiction. It is the
    // same denominator `combined_gain_pct` divides by, so the euro amount and the
    // percentage on the card always describe the same boxes.
    totals.combined_intro_cents = unopened_base + opened_base;

    totals.unopened_gain_pct = percent(totals.unopened_gain_cents, unopened_base);
    totals.opened_gain_pct = percent(totals.opened_gain_cents, opened_base);
    totals.combined_gain_pct = percent(totals.combined_gain_cents, unopened_base + opened_base);

    totals
}

/// Add one row's contributions to a per-condition source tally.
fn tally_sources(acc: &mut Vec<TotalSource>, values: &[SourceValue]) {
    for value in values {
        match acc
            .iter_mut()
            .find(|entry| entry.id == value.source.as_str())
        {
            Some(entry) => entry.sets += 1,
            None => acc.push(TotalSource {
                id: value.source.as_str(),
                label: value.source.label(),
                sets: 1,
            }),
        }
    }
    // Chain order, so the list does not shuffle between requests.
    acc.sort_by_key(|entry| entry.id);
}

/// A signed whole percentage, or `None` when the base is not a number you can
/// divide by. A zero base is not "0%" — it is "there is nothing to compare".
fn percent(gain_cents: i64, base_cents: i64) -> Option<i64> {
    if base_cents <= 0 {
        return None;
    }
    // Rounded half-away-from-zero so a small drop does not report as `0%`, which
    // would read as "unchanged". The rounding term takes the *gain's* sign: adding
    // half the base to a negative numerator would round towards zero and report
    // -9.5% as -9 instead of -10.
    let scaled = gain_cents.saturating_mul(100);
    let rounded = (scaled + gain_cents.signum() * (base_cents / 2)) / base_cents;
    Some(rounded)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(rfc3339: &str) -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::parse_from_rfc3339(rfc3339)
            .unwrap()
            .with_timezone(&chrono::Utc)
    }

    fn kit(retail: i64, owned: i64) -> PriceKitRow {
        kit_split(retail, owned, 0)
    }

    /// A kit with its boxes split by condition, which is what the two headline
    /// figures each cover.
    fn kit_split(retail: i64, sealed: i64, opened: i64) -> PriceKitRow {
        PriceKitRow {
            id: 1,
            set_number: "10305".into(),
            name: "Lion Knights' Castle".into(),
            theme: "Icons".into(),
            retail_price_cents: retail,
            owned_count: sealed + opened,
            sealed_count: sealed,
            opened_count: opened,
        }
    }

    /// A Brickset quote: both figures plus the RRP.
    fn brickset_quote() -> CachedQuote {
        let mut quote = Quote {
            intro_cents: Some(39_999),
            intro_is_estimate: false,
            ..Quote::default()
        };
        quote.add(SourceId::Brickset, Some(36_200), Some(38_700));
        CachedQuote {
            quote,
            fetched_at: "2026-12-01T10:00:00+00:00".into(),
        }
    }

    /// A BrickOwl quote: sealed only, no RRP, and a listing count.
    fn brickowl_quote() -> CachedQuote {
        let mut quote = Quote {
            listings: Some(39),
            ..Quote::default()
        };
        quote.add(SourceId::BrickOwl, Some(45_183), None);
        CachedQuote {
            quote,
            fetched_at: "2026-12-01T10:00:00+00:00".into(),
        }
    }

    /// The same set as two sources saw it: Brickset has both figures and the RRP,
    /// BrickOwl has its own sealed and opened.
    fn two_source_quote() -> CachedQuote {
        let mut quote = Quote {
            intro_cents: Some(39_999),
            intro_is_estimate: false,
            ..Quote::default()
        };
        quote.add(SourceId::Brickset, Some(35_900), Some(38_800));
        quote.add(SourceId::BrickOwl, Some(45_183), Some(39_159));
        quote.listings = Some(20);
        CachedQuote {
            quote,
            fetched_at: "2026-12-01T10:00:00+00:00".into(),
        }
    }

    #[test]
    fn a_priced_set_reports_all_three_numbers() {
        let cached = brickset_quote();
        let row = row_from(
            kit(39_999, 2),
            Some(&cached),
            at("2026-12-02T00:00:00+00:00"),
        );
        assert_eq!(row.intro_cents, Some(39_999));
        assert_eq!(row.intro_source, "catalog");
        assert_eq!(row.unopened_cents, Some(36_200));
        assert_eq!(row.opened_cents, Some(38_700));
        assert!(row.has_price);
        assert_eq!(row.owned_count, 2);
        // One day old is not stale.
        assert!(!row.is_stale);
    }

    /// The provenance is the point of the multi-source work: a row must name
    /// every source that contributed, and it must be their own names — never a
    /// generic "catalog".
    #[test]
    fn a_row_names_every_source_that_contributed() {
        let cached = two_source_quote();
        let row = row_from(kit(0, 1), Some(&cached), at("2026-12-02T00:00:00+00:00"));
        assert_eq!(row.market_sources, vec!["brickset", "brickowl"]);
        // The workings travel with the row, one figure per source per condition.
        assert_eq!(row.sealed_sources.len(), 2);
        assert_eq!(row.opened_sources.len(), 2);
        assert_eq!(row.sealed_sources[0].source, SourceId::Brickset);
        assert_eq!(row.sealed_sources[0].cents, 35_900);
        assert_eq!(row.sealed_sources[1].cents, 45_183);
    }

    /// The figure shown is the **mean** of every value discovered, not the first
    /// source's. (35,900 + 45,183) / 2 = 40,541.5 -> 40,542 (rounded half-up).
    #[test]
    fn the_shown_price_is_the_mean_of_every_source() {
        let cached = two_source_quote();
        let row = row_from(kit(0, 1), Some(&cached), at("2026-12-02T00:00:00+00:00"));
        assert_eq!(row.unopened_cents, Some(40_542));
        // (38,800 + 39,159) / 2 = 38,979.5 -> 38,980
        assert_eq!(row.opened_cents, Some(38_980));
    }

    /// One source answering means the "mean" is just its figure — no silent
    /// halving or doubling from averaging a single value.
    #[test]
    fn a_single_source_mean_is_that_source_figure() {
        let row = row_from(
            kit(0, 1),
            Some(&brickset_quote()),
            at("2026-12-02T00:00:00+00:00"),
        );
        assert_eq!(row.unopened_cents, Some(36_200));
        assert_eq!(row.opened_cents, Some(38_700));
        assert_eq!(row.market_sources, vec!["brickset"]);
    }

    /// A condition only one source priced is that source's figure, and the other
    /// condition's mean is unaffected — the two are averaged independently.
    #[test]
    fn the_two_conditions_are_averaged_independently() {
        let mut quote = Quote {
            intro_cents: Some(39_999),
            ..Quote::default()
        };
        quote.add(SourceId::Brickset, Some(35_900), None);
        quote.add(SourceId::BrickOwl, Some(45_183), Some(39_159));
        let cached = CachedQuote {
            quote,
            fetched_at: "2026-12-01T10:00:00+00:00".into(),
        };
        let row = row_from(
            kit(39_999, 1),
            Some(&cached),
            at("2026-12-02T00:00:00+00:00"),
        );

        assert_eq!(
            row.unopened_cents,
            Some(40_542),
            "mean of two sealed figures"
        );
        assert_eq!(row.opened_cents, Some(39_159), "BrickOwl alone had opened");
        assert_eq!(row.opened_sources.len(), 1);
    }

    /// A BrickOwl quote carries a sealed price and no RRP, so the introduction
    /// price has to come from the kit — and the listing count has to survive.
    #[test]
    fn a_brickowl_quote_keeps_its_listing_count_and_borrows_the_intro_price() {
        let cached = brickowl_quote();
        let row = row_from(
            kit(39_999, 1),
            Some(&cached),
            at("2026-12-02T00:00:00+00:00"),
        );
        assert_eq!(row.unopened_cents, Some(45_183));
        assert_eq!(row.opened_cents, None, "BrickOwl had no complete lots");
        assert_eq!(row.market_listings, Some(39));
        // No RRP from BrickOwl, so the recorded retail price is used.
        assert_eq!(row.intro_cents, Some(39_999));
        assert_eq!(row.intro_source, "recorded");
    }

    /// A set nobody has looked up yet has no market figure at all. It must not
    /// read as €0.00, and it must say so rather than inventing a timestamp.
    #[test]
    fn an_unlooked_up_set_has_no_price_rather_than_zero() {
        let row = row_from(kit(0, 1), None, at("2026-12-02T00:00:00+00:00"));
        assert_eq!(row.intro_cents, None);
        assert_eq!(row.intro_source, "none");
        assert_eq!(row.unopened_cents, None);
        assert_eq!(row.opened_cents, None);
        assert_eq!(row.fetched_at, None);
        assert!(row.market_sources.is_empty());
        assert!(row.sealed_sources.is_empty());
        assert!(!row.has_price);
        assert!(!row.is_stale);
    }

    /// A cached row that carries an RRP but no market figure is not a price.
    /// It must not claim a source, and it must not count as priced.
    #[test]
    fn a_quote_without_a_market_figure_is_not_priced() {
        let cached = CachedQuote {
            quote: Quote {
                intro_cents: Some(39_999),
                intro_is_estimate: false,
                ..Quote::default()
            },
            fetched_at: "2026-12-01T10:00:00+00:00".into(),
        };
        let row = row_from(kit(0, 1), Some(&cached), at("2026-12-02T00:00:00+00:00"));
        assert_eq!(row.intro_cents, Some(39_999));
        assert!(!row.has_price, "no market figure means not priced");
        assert!(
            row.market_sources.is_empty(),
            "an RRP-only row must not claim a market source"
        );
    }

    /// The collector's own retail price is the introduction price when no source
    /// publishes an RRP (a gift-with-purchase, a regional exclusive).
    #[test]
    fn a_recorded_retail_price_is_the_fallback_introduction_price() {
        let cached = brickowl_quote();
        let row = row_from(
            kit(12_500, 1),
            Some(&cached),
            at("2026-12-02T00:00:00+00:00"),
        );
        assert_eq!(row.intro_cents, Some(12_500));
        assert_eq!(row.intro_source, "recorded");
        // The market figure still comes from the source.
        assert_eq!(row.unopened_cents, Some(45_183));
    }

    #[test]
    fn a_quote_older_than_the_stale_window_is_flagged() {
        let cached = CachedQuote {
            fetched_at: "2026-01-01T00:00:00+00:00".into(),
            ..brickset_quote()
        };
        let row = row_from(kit(0, 1), Some(&cached), at("2026-12-02T00:00:00+00:00"));
        assert!(row.is_stale);
        // Staleness never hides the numbers: the last quote is still the best
        // answer available offline.
        assert_eq!(row.unopened_cents, Some(36_200));
    }

    /// A source flags an "inflated" RRP for a retired set it never sold, so the
    /// introduction price is an aftermarket guess. Surfaced, not hidden.
    #[test]
    fn an_estimated_introduction_price_is_flagged_on_the_row() {
        let cached = CachedQuote {
            quote: Quote {
                intro_is_estimate: true,
                ..brickset_quote().quote
            },
            ..brickset_quote()
        };
        let row = row_from(kit(0, 1), Some(&cached), at("2026-12-02T00:00:00+00:00"));
        assert!(row.intro_is_estimate);
        assert_eq!(row.intro_cents, Some(39_999));
    }

    /// The header figures: sealed total, opened total, combined total, each with
    /// the signal and percentage against the same boxes at introduction.
    #[test]
    fn totals_carry_gains_percentages_and_a_combined_total() {
        let cached = brickset_quote();
        // Two sealed boxes and one opened one: each headline covers its own boxes,
        // so a set held both ways is not counted twice in the same figure.
        let priced = row_from(
            kit_split(39_999, 2, 1),
            Some(&cached),
            at("2026-12-02T00:00:00+00:00"),
        );
        let unpriced = row_from(kit(0, 0), None, at("2026-12-02T00:00:00+00:00"));
        let totals = totals_of(&[priced, unpriced]);

        assert_eq!(totals.sets, 2);
        assert_eq!(totals.sets_priced, 1);
        assert_eq!(totals.copies, 3);
        assert_eq!(totals.sealed_boxes, 2);
        assert_eq!(totals.opened_boxes, 1);
        assert_eq!(totals.sealed_boxes_priced, 2);
        assert_eq!(totals.opened_boxes_priced, 1);
        assert_eq!(totals.intro_cents, 119_997, "three boxes at 399.99");
        // The sealed mean (362.00) x 2 sealed boxes; the opened mean (387.00) x 1
        // opened box. Using `copies` for both would report 149,800 instead.
        assert_eq!(totals.unopened_cents, 72_400);
        assert_eq!(totals.opened_cents, 38_700);
        assert_eq!(totals.compared_sets, 1);
        // (362.00 - 399.99) x 2 and (387.00 - 399.99) x 1.
        assert_eq!(totals.unopened_gain_cents, -7_598);
        assert_eq!(totals.opened_gain_cents, -1_299);

        // The combined line is sealed + opened, and its launch base is the same
        // three boxes once — not the collection counted both ways.
        assert_eq!(totals.combined_cents, 111_100);
        assert_eq!(totals.combined_intro_cents, 119_997);
        assert_eq!(totals.combined_gain_cents, -8_897);

        // Percentages are whole and signed, against the same boxes.
        // -7,598 / 79,998 = -9.5% -> -9%; -1,299 / 39,999 = -3.2% -> -3%.
        // -8,897 / 119,997 = -7.4% -> -7%.
        assert_eq!(totals.unopened_gain_pct, Some(-9));
        assert_eq!(totals.opened_gain_pct, Some(-3));
        assert_eq!(totals.combined_gain_pct, Some(-7));
    }

    /// The combined card prints an introduction base, and that base has to
    /// describe the same boxes the combined figure covers — not the whole
    /// collection, which would include sets no source could price.
    #[test]
    fn the_combined_base_covers_only_the_boxes_with_a_market_price() {
        let cached = brickset_quote();
        let priced = row_from(
            kit_split(39_999, 1, 1),
            Some(&cached),
            at("2026-12-02T00:00:00+00:00"),
        );
        // A second set you own, with an introduction price but no quote at all.
        let mut unpriced_kit = kit(24_999, 1);
        unpriced_kit.id = 2;
        unpriced_kit.set_number = "21318".into();
        let unpriced = row_from(unpriced_kit, None, at("2026-12-02T00:00:00+00:00"));

        let totals = totals_of(&[priced, unpriced]);

        // The unpriced set's box is owned and sealed, but no figure covers it, so
        // the cards must not caption it as priced.
        assert_eq!(totals.sealed_boxes, 2);
        assert_eq!(totals.opened_boxes, 1);
        assert_eq!(totals.sealed_boxes_priced, 1);
        assert_eq!(totals.opened_boxes_priced, 1);

        // 399.99 for the priced set's two boxes; the unpriced set's 249.99 is in
        // `intro_cents` (the whole collection) but not in the combined base.
        assert_eq!(totals.intro_cents, 39_999 * 2 + 24_999);
        assert_eq!(totals.combined_intro_cents, 39_999 * 2);
        assert_eq!(totals.combined_cents, 36_200 + 38_700);
        // The percentage divides by the same base the card prints.
        assert_eq!(totals.combined_gain_cents, 36_200 + 38_700 - 39_999 * 2);
        assert_eq!(
            totals.combined_gain_pct,
            percent(totals.combined_gain_cents, totals.combined_intro_cents)
        );
    }

    /// A set you own sealed but never opened must not claim an opened value: the
    /// opened headline covers the opened boxes, and there are none.
    #[test]
    fn a_sealed_only_set_contributes_nothing_to_the_opened_total() {
        let cached = brickset_quote();
        let sealed_only = row_from(
            kit_split(39_999, 2, 0),
            Some(&cached),
            at("2026-12-02T00:00:00+00:00"),
        );
        let totals = totals_of(&[sealed_only]);

        assert_eq!(totals.sealed_boxes, 2);
        assert_eq!(totals.opened_boxes, 0);
        assert_eq!(totals.unopened_cents, 72_400);
        assert_eq!(totals.opened_cents, 0, "no opened boxes to value");
        assert_eq!(totals.combined_cents, 72_400);
        assert_eq!(totals.combined_intro_cents, 79_998);
        // No opened comparison is possible, so it is absent rather than 0%.
        assert_eq!(totals.opened_gain_pct, None);
        assert_eq!(totals.combined_gain_pct, Some(-9));
    }

    /// A small loss must not round to `0%`, which reads as "unchanged". The
    /// rounding term has to follow the sign of the gain, not of the base.
    #[test]
    fn a_small_loss_does_not_round_to_flat() {
        assert_eq!(percent(-400, 79_998), Some(-1));
        assert_eq!(percent(400, 79_998), Some(1));
        // A genuine zero is still flat.
        assert_eq!(percent(0, 79_998), Some(0));
        // And a half percent rounds away from zero in both directions.
        assert_eq!(percent(-39_999, 79_998), Some(-50));
    }

    /// A set with no introduction price cannot produce a percentage: dividing by
    /// zero is not "0%". The signal and total are still reported.
    #[test]
    fn a_missing_intro_price_yields_no_percentage() {
        let cached = brickowl_quote();
        let owned = row_from(kit(0, 1), Some(&cached), at("2026-12-02T00:00:00+00:00"));
        let totals = totals_of(&[owned]);
        assert_eq!(totals.unopened_cents, 45_183);
        assert_eq!(totals.unopened_gain_pct, None);
        assert_eq!(totals.combined_gain_pct, None);
    }

    /// The header must be able to say which sources priced sealed and which
    /// priced opened, because the two conditions are averaged independently.
    #[test]
    fn totals_report_which_source_priced_each_condition() {
        let cached = two_source_quote();
        let row = row_from(
            kit(39_999, 1),
            Some(&cached),
            at("2026-12-02T00:00:00+00:00"),
        );
        let totals = totals_of(&[row]);

        let sealed: Vec<&str> = totals.sealed_sources.iter().map(|s| s.id).collect();
        let opened: Vec<&str> = totals.opened_sources.iter().map(|s| s.id).collect();
        assert_eq!(sealed, vec!["brickowl", "brickset"]);
        assert_eq!(opened, vec!["brickowl", "brickset"]);
        // Both sources priced the single set, once per condition.
        assert!(totals.sealed_sources.iter().all(|s| s.sets == 1));
    }

    /// A source that priced only one condition is counted only for that one.
    #[test]
    fn a_source_pricing_one_condition_is_not_counted_for_the_other() {
        let mut quote = Quote {
            intro_cents: Some(39_999),
            ..Quote::default()
        };
        quote.add(SourceId::Brickset, Some(35_900), None);
        quote.add(SourceId::BrickOwl, Some(45_183), Some(39_159));
        let cached = CachedQuote {
            quote,
            fetched_at: "2026-12-01T10:00:00+00:00".into(),
        };
        let row = row_from(
            kit(39_999, 1),
            Some(&cached),
            at("2026-12-02T00:00:00+00:00"),
        );
        let totals = totals_of(&[row]);

        let sealed: Vec<&str> = totals.sealed_sources.iter().map(|s| s.id).collect();
        let opened: Vec<&str> = totals.opened_sources.iter().map(|s| s.id).collect();
        assert_eq!(sealed, vec!["brickowl", "brickset"]);
        assert_eq!(opened, vec!["brickowl"], "Brickset priced no opened figure");
    }

    /// Owning none of a set keeps it in the table but out of the estimate: "what
    /// my collection would sell for" must not count boxes that are not in the
    /// collection.
    #[test]
    fn a_set_you_own_none_of_does_not_inflate_the_totals() {
        let cached = brickset_quote();
        let unowned = row_from(
            kit(39_999, 0),
            Some(&cached),
            at("2026-12-02T00:00:00+00:00"),
        );
        let totals = totals_of(&[unowned]);
        assert_eq!(totals.sets_priced, 1);
        assert_eq!(totals.copies, 0);
        assert_eq!(totals.intro_cents, 0);
        assert_eq!(totals.unopened_cents, 0);
        assert_eq!(totals.combined_cents, 0);
        assert_eq!(totals.compared_sets, 0);
    }

    // ------------------------------------------------------- source labels

    #[test]
    fn stored_source_names_round_trip() {
        for id in [SourceId::Brickset, SourceId::BrickOwl, SourceId::BrickLink] {
            assert_eq!(source_id_from(id.as_str()), Some(id));
        }
        // An unknown name is rejected rather than defaulted: labelling a
        // BrickOwl figure as Brickset would be worse than showing nothing.
        assert_eq!(source_id_from("ebay"), None);
        assert_eq!(source_id_from(""), None);
    }

    /// The summary order reflects what actually contributed, most-used first,
    /// and an empty collection claims no source at all.
    #[test]
    fn source_usage_ranks_the_sources_that_contributed() {
        let rows = vec![
            row_from(
                kit(0, 1),
                Some(&brickowl_quote()),
                at("2026-12-02T00:00:00+00:00"),
            ),
            row_from(
                kit(0, 1),
                Some(&brickowl_quote()),
                at("2026-12-02T00:00:00+00:00"),
            ),
            row_from(
                kit(0, 1),
                Some(&brickset_quote()),
                at("2026-12-02T00:00:00+00:00"),
            ),
        ];
        let usage = source_usage(&rows);
        assert_eq!(usage.first().map(|(id, _)| *id), Some(SourceId::BrickOwl));
        assert_eq!(usage.first().map(|(_, count)| *count), Some(2));
    }

    /// Unpriced rows must not vote, or an empty collection would claim a source.
    #[test]
    fn unpriced_rows_do_not_vote_for_a_source() {
        let rows = vec![
            row_from(kit(0, 1), None, at("2026-12-02T00:00:00+00:00")),
            row_from(
                kit(0, 1),
                Some(&brickset_quote()),
                at("2026-12-02T00:00:00+00:00"),
            ),
        ];
        let usage = source_usage(&rows);
        assert_eq!(usage, vec![(SourceId::Brickset, 1)]);
        assert!(
            source_usage(&[]).is_empty(),
            "an empty collection has no source"
        );
    }

    /// A tie is broken by the chain order, so the order cannot flip between two
    /// equally-used sources from one request to the next.
    #[test]
    fn a_tie_follows_the_chain_order() {
        let rows = vec![
            row_from(
                kit(0, 1),
                Some(&brickowl_quote()),
                at("2026-12-02T00:00:00+00:00"),
            ),
            row_from(
                kit(0, 1),
                Some(&brickset_quote()),
                at("2026-12-02T00:00:00+00:00"),
            ),
        ];
        let usage = source_usage(&rows);
        assert_eq!(usage.first().map(|(id, _)| *id), Some(SourceId::Brickset));
    }
}
