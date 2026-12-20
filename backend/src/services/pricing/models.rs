//! Price response models.
use crate::integrations::model::SourceValue;

pub use crate::repositories::pricing::{CachedQuote, PriceKitRow};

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
    /// Sources that refused during an explicit refresh of this set. Empty for
    /// rows read from the cached list.
    pub refused_sources: Vec<RefusedSource>,
}

/// One historical price snapshot kept for a set.
#[derive(Debug, serde::Serialize)]
pub struct PriceHistoryPoint {
    pub fetched_at: String,
    pub intro_cents: Option<i64>,
    pub unopened_cents: Option<i64>,
    pub opened_cents: Option<i64>,
    pub sealed_sources: Vec<SourceValue>,
    pub opened_sources: Vec<SourceValue>,
    pub market_sources: Vec<String>,
    pub market_listings: Option<i64>,
    /// True when this historical snapshot is older than `STALE_AFTER_DAYS`.
    pub is_stale: bool,
}

/// A set's retained price history, newest first, for its individual page.
#[derive(Debug, serde::Serialize)]
pub struct KitPriceHistory {
    pub kit_id: i64,
    pub set_number: String,
    pub history: Vec<PriceHistoryPoint>,
}

/// The whole screen in one response, totals included, so the table and its
/// headline can never disagree.
#[derive(Debug, serde::Serialize)]
pub struct PriceList {
    pub rows: Vec<PriceRow>,
    /// Shown in the UI so a collector knows where the numbers come from.
    pub source: String,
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
    pub id: String,
    pub label: String,
    /// How many sets this source contributed a figure for. One source can price
    /// both conditions, so the two lists are counted independently.
    pub sets: i64,
}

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

/// Live activity for one price source during a full rescan.
#[derive(Debug, serde::Serialize)]
pub struct SourceProgress {
    pub id: &'static str,
    pub label: &'static str,
    /// Set lookups querying this source right now.
    pub active: i64,
    /// Set-source lookups started for this source in the current run.
    pub queried: i64,
}

/// One set currently being queried in a full rescan.
#[derive(Debug, serde::Serialize)]
pub struct ActiveSetProgress {
    pub set_number: String,
    pub name: String,
}

/// A full rescan's live progress for the owner that started it.
///
/// Idle status is all zeros with empty lists; while running, `total` is the
/// number of owned sets to walk and `completed` is how many already have an
/// outcome (so `refreshed + unpriced + failed == completed`). `active_sets`
/// carries each in-flight set's code and title, and `sources` shows which APIs
/// were queried with how many lookups are active.
#[derive(Debug, serde::Serialize)]
pub struct RefreshStatus {
    pub running: bool,
    pub total: i64,
    pub completed: i64,
    pub refreshed: i64,
    pub unpriced: i64,
    pub failed: i64,
    pub current_set: Option<String>,
    pub active_sets: Vec<ActiveSetProgress>,
    pub sources: Vec<SourceProgress>,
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
