/** Row types: what SQLite returns and what the SPA receives.
 *
 * The API types are `serde` structs with camelCase-free snake_case names, matching
 * the column names so a schema change has one place to land. They are separate
 * from the row types only where the wire shape genuinely differs (computed
 * totals, joined kit fields).
 */
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------- ids

/// The authenticated collector's id, taken from the session.
///
/// A bare `i64` can be passed as either an owner or a record id; the newtype
/// makes the ownership boundary visible in every service and repository call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OwnerId(i64);

impl OwnerId {
    pub const fn new(value: i64) -> Self {
        Self(value)
    }

    pub const fn get(self) -> i64 {
        self.0
    }
}

/// A kit row's id, always paired with an [`OwnerId`] when it is used for a
/// collection query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KitId(i64);

impl KitId {
    pub const fn new(value: i64) -> Self {
        Self(value)
    }

    pub const fn get(self) -> i64 {
        self.0
    }
}

// ---------------------------------------------------------------- auth

#[derive(Debug, Serialize)]
pub struct UserOut {
    pub id: i64,
    pub email: String,
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct RegisterIn {
    pub email: String,
    pub name: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct LoginIn {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct ChangePasswordIn {
    pub current_password: String,
    pub new_password: String,
}

// ---------------------------------------------------------------- kits

/// A catalog entry: what a set IS. Piece count and retail price live here
/// because they are properties of the set, not of your particular box.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct KitRow {
    pub id: i64,
    pub set_number: String,
    pub name: String,
    pub theme: String,
    pub release_year: Option<i64>,
    pub piece_count: i64,
    pub minifig_count: i64,
    pub retail_price_cents: i64,
    pub notes: String,
    pub created_at: String,
    pub updated_at: String,
}

/// The newest market figures collected for one set, and when they were read.
///
/// Written from a catalog lookup or an explicit price rescan, and used as the
/// fallback worth for copies when they have no manual appraisal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarketSnapshot {
    /// What a sealed copy is worth now (catalog `New` / rescan sealed mean).
    pub new_cents: Option<i64>,
    /// What an opened copy is worth now (catalog `Used` / rescan opened mean).
    pub used_cents: Option<i64>,
    pub fetched_at: String,
}

/// One condition bucket on a kit card: how many live boxes of that condition.
#[derive(Debug, Clone, Serialize)]
pub struct ConditionCount {
    pub condition: String,
    pub copies: i64,
}

/// A kit as the collection screen sees it: the catalog row plus the aggregates
/// over the copies you own.
#[derive(Debug, Serialize)]
pub struct KitOut {
    #[serde(flatten)]
    pub kit: KitRow,
    /// Live (unsold, unremoved) copies of this set.
    pub owned_count: i64,
    /// Owned pieces = piece_count × owned copies. This is what "total pieces"
    /// counts, so a sealed duplicate contributes its full piece count.
    pub owned_pieces: i64,
    /// Live worth of every owned copy (appraised value, else retail).
    pub owned_value_cents: i64,
    /// What the owned copies cost to acquire: recorded purchase prices, with
    /// unrecorded copies falling back to the set's retail price.
    pub spent_cents: i64,
    /// True when a live copy has a known paid amount (recorded or RRP fallback).
    pub paid_known: bool,
    /// Preferred condition kept for single-label consumers such as the export.
    pub condition: String,
    /// Live boxes of this set split by condition, in display order.
    pub conditions: Vec<ConditionCount>,
    /// Newest collected market estimate for a sealed copy, when known.
    pub market_new_cents: Option<i64>,
    /// Newest collected market estimate for an opened copy, when known.
    pub market_used_cents: Option<i64>,
    /// When the market snapshot above was collected.
    pub market_fetched_at: Option<String>,
    /// True when `market_fetched_at` is older than the stale window.
    pub market_is_stale: bool,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct KitIn {
    pub set_number: String,
    pub name: String,
    #[serde(default)]
    pub theme: String,
    #[serde(default)]
    pub release_year: Option<i64>,
    #[serde(default)]
    pub piece_count: i64,
    #[serde(default)]
    pub minifig_count: i64,
    #[serde(default)]
    pub retail_price_cents: i64,
    #[serde(default)]
    pub notes: String,
}

// ---------------------------------------------------------------- copies

/// One physical box. `quantity` covers identical duplicates.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct CopyRow {
    pub id: i64,
    pub kit_id: i64,
    pub condition: String,
    pub quantity: i64,
    pub purchase_price_cents: i64,
    /// True when `purchase_price_cents` was explicitly entered (`0` is valid).
    pub purchase_price_recorded: bool,
    /// True when this copy was received as a gift. Gifts use the set's retail
    /// price as their cost basis for gain instead of an explicit €0 paid.
    pub is_gift: bool,
    pub purchase_date: Option<String>,
    pub value_cents: Option<i64>,
    pub storage_location: String,
    pub notes: String,
    pub sold_at: Option<String>,
    pub sold_price_cents: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

/// A copy joined with just enough kit context to render it outside the kit
/// detail screen (the storage overview, the sold ledger).
#[derive(Debug, Serialize)]
pub struct CopyOut {
    #[serde(flatten)]
    pub copy: CopyRow,
    pub kit_name: String,
    pub set_number: String,
    /// Value of the whole row: `quantity × effective_value_cents`, or `None`
    /// when no market value, appraisal or retail price is known.
    pub total_value_cents: Option<i64>,
    /// Per-copy value: manual appraisal, else the latest collected market
    /// estimate for the copy's condition, else the set's retail price.
    pub effective_value_cents: Option<i64>,
    /// Per-copy cost basis: the set's retail price for a gift, otherwise the
    /// recorded purchase price, else the set's RRP when none was recorded.
    pub effective_paid_cents: Option<i64>,
    /// Where `effective_paid_cents` came from: `"gift"`, `"recorded"`,
    /// `"retail"` or `"none"`.
    pub paid_source: String,
    /// Where `effective_value_cents` came from: `"manual"`, `"market"`,
    /// `"retail"` or `"none"`.
    pub value_source: String,
    /// When the market snapshot behind a `"market"` value was collected.
    pub value_fetched_at: Option<String>,
    /// True when that market snapshot is older than the stale window.
    pub value_is_stale: bool,
    pub is_sold: bool,
}

#[derive(Debug, Deserialize)]
pub struct CopyIn {
    #[serde(default = "default_condition")]
    pub condition: String,
    #[serde(default = "default_quantity")]
    pub quantity: i64,
    /// `None` means no purchase price was entered (fall back to RRP); `Some(0)`
    /// is an explicit "paid nothing".
    #[serde(default)]
    pub purchase_price_cents: Option<i64>,
    /// True when the copy is a gift: the set's retail price is used as its
    /// cost basis for gain instead of a purchase price.
    #[serde(default)]
    pub is_gift: bool,
    #[serde(default)]
    pub purchase_date: Option<String>,
    #[serde(default)]
    pub value_cents: Option<i64>,
    #[serde(default)]
    pub storage_location: String,
    #[serde(default)]
    pub notes: String,
}

fn default_condition() -> String {
    "complete".to_string()
}

fn default_quantity() -> i64 {
    1
}

/// Selling a copy: it leaves the live worth but keeps its ledger row.
#[derive(Debug, Deserialize)]
pub struct SellIn {
    pub sold_price_cents: i64,
    #[serde(default)]
    pub sold_at: Option<String>,
}

// ---------------------------------------------------------------- stats

/// Everything the dashboard renders, computed in one round trip.
#[derive(Debug, Serialize)]
pub struct StatsOut {
    pub kits: i64,
    pub copies: i64,
    /// Pieces inside owned (live) kits, multiplied by copy quantity.
    pub kit_pieces: i64,
    /// Overall pieces collection (kits only).
    pub total_pieces: i64,
    /// Live worth of owned kits.
    pub kits_value_cents: i64,
    pub total_value_cents: i64,
    /// What the live collection cost to acquire: recorded purchase prices,
    /// with unrecorded copies falling back to each set's retail price.
    pub total_spent_cents: i64,
    /// True when any live copy has a known paid amount.
    pub total_spent_known: bool,
    /// Sold copies: count and what they fetched.
    pub sold_count: i64,
    pub sold_value_cents: i64,
    /// Distinct themes, for the breakdown chart.
    pub themes: Vec<ThemeStat>,
    /// Value per theme, highest first.
    pub by_condition: Vec<ConditionStat>,
}

#[derive(Debug, Serialize)]
pub struct ThemeStat {
    pub theme: String,
    pub kits: i64,
    pub pieces: i64,
    pub value_cents: i64,
}

#[derive(Debug, Serialize)]
pub struct ConditionStat {
    pub condition: String,
    pub copies: i64,
    pub value_cents: i64,
    pub spent_cents: i64,
    pub spent_known: bool,
}
