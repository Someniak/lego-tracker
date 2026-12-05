//! Applying catalog data from BrickLink onto a kit you are creating or editing.
//!
//! The lookup itself lives in `crate::bricklink`; this module owns the rule about
//! what happens to *your* collection when you accept it. Keeping them apart means
//! the client can be tested against a fixed signature and this against a fixed
//! `SetInfo`, with no network in either.
use sqlx::SqlitePool;

use crate::bricklink::{BrickLink, SetInfo};
use crate::error::ApiResult;
use crate::models::{KitIn, KitOut};
use crate::services::kits;

/// What the app knows about the integration, for the UI to decide what to offer.
#[derive(Debug, serde::Serialize)]
pub struct CatalogStatus {
    pub configured: bool,
    /// Shown in the UI so a collector knows where the numbers come from.
    pub source: &'static str,
}

pub fn status(client: &BrickLink) -> CatalogStatus {
    CatalogStatus {
        configured: client.is_configured(),
        source: "BrickLink",
    }
}

/// Look a set up, preferring your stored pricing.
///
/// `kit_id` is the kit being edited, if any. When present, the result carries
/// this kit's retail price and notes rather than BrickLink's (which has no such
/// fields anyway) — so importing never silently wipes what you typed.
pub async fn lookup(
    pool: &SqlitePool,
    client: &BrickLink,
    owner_id: i64,
    set_number: &str,
    kit_id: Option<i64>,
    force: bool,
) -> ApiResult<ImportedKit> {
    let info = client.fetch_set(pool, set_number, force).await?;
    let existing = match kit_id {
        Some(id) => Some(kits::get_kit(pool, owner_id, id).await?),
        None => None,
    };
    Ok(to_import(info, existing))
}

/// The catalog result shaped as a kit the form can populate.
#[derive(Debug, serde::Serialize)]
pub struct ImportedKit {
    /// Fields matching `KitIn`, ready to prefill the form.
    pub kit: KitIn,
    /// BrickLink's own category, offered as the theme when you have none.
    pub suggested_theme: String,
    pub piece_count: i64,
    pub minifig_count: i64,
    pub distinct_parts: i64,
    pub category_name: String,
    /// The parts breakdown, biggest first — what the set is made of.
    pub parts: Vec<PartLine>,
    /// True when the numbers came from the cache rather than a live request.
    pub from_cache: bool,
}

#[derive(Debug, serde::Serialize)]
pub struct PartLine {
    pub part_number: String,
    pub name: String,
    pub color: String,
    pub quantity: i64,
    pub kind: String,
}

fn to_import(info: SetInfo, existing: Option<KitOut>) -> ImportedKit {
    let mut parts: Vec<PartLine> = info
        .subsets
        .iter()
        .map(|row| PartLine {
            part_number: row.item_no.clone(),
            name: row.item_name.clone(),
            color: row.color_name.clone(),
            quantity: row.quantity,
            kind: row.item_type.clone(),
        })
        .collect();
    // Biggest lines first: a set is mostly bricks, and the long tail of single
    // 1x1 plates is not what anyone is scanning for.
    parts.sort_by(|a, b| b.quantity.cmp(&a.quantity).then(a.name.cmp(&b.name)));

    // Editing an existing kit: keep the collector's own retail price and notes.
    // They are the two fields BrickLink cannot know.
    let (retail_price_cents, notes) = match &existing {
        Some(kit) => (kit.kit.retail_price_cents, kit.kit.notes.clone()),
        None => (0, String::new()),
    };
    // Read before `info` is partially moved into the fields below.
    let from_cache = info.from_cache;

    ImportedKit {
        kit: KitIn {
            set_number: info.set_number.clone(),
            name: info.name.clone(),
            theme: info.category_name.clone(),
            release_year: info.year_released,
            piece_count: info.piece_count,
            minifig_count: info.minifig_count,
            retail_price_cents,
            notes,
        },
        suggested_theme: info.category_name.clone(),
        piece_count: info.piece_count,
        minifig_count: info.minifig_count,
        distinct_parts: info.distinct_parts,
        category_name: info.category_name,
        parts,
        // The client reports whether a request was actually needed; the UI badges
        // a cached answer rather than implying a live lookup.
        from_cache,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bricklink::SubsetRow;
    use crate::models::{KitOut, KitRow};

    fn info() -> SetInfo {
        SetInfo {
            set_number: "10305".into(),
            // Deliberately a *different* name from the stored kit, so the test
            // proves the catalog's value is the one that lands.
            name: "Lion Knights' Castle".into(),
            category_id: 65,
            category_name: "Castle".into(),
            year_released: Some(2022),
            piece_count: 4514,
            minifig_count: 11,
            distinct_parts: 1,
            subsets: vec![SubsetRow {
                item_type: "PART".into(),
                item_no: "3001".into(),
                item_name: "Brick 2 x 4".into(),
                color_name: "Red".into(),
                quantity: 320,
                is_counterpart: false,
            }],
            from_cache: false,
        }
    }

    fn stored() -> KitOut {
        KitOut {
            kit: KitRow {
                id: 7,
                set_number: "10305".into(),
                name: "my typo".into(),
                theme: "Mine".into(),
                release_year: None,
                piece_count: 0,
                minifig_count: 0,
                // The two fields BrickLink cannot know.
                retail_price_cents: 39_999,
                notes: "Bought at LEGO House".into(),
                created_at: String::new(),
                updated_at: String::new(),
            },
            owned_count: 0,
            owned_pieces: 0,
            owned_value_cents: 0,
            spent_cents: 0,
            condition: String::new(),
        }
    }

    /// The promise the UI makes: applying a lookup fills in the set's facts and
    /// leaves your money and your notes alone.
    #[test]
    fn editing_keeps_the_collectors_price_and_notes() {
        let imported = to_import(info(), Some(stored()));
        assert_eq!(
            imported.kit.retail_price_cents, 39_999,
            "price must survive"
        );
        assert_eq!(
            imported.kit.notes, "Bought at LEGO House",
            "notes must survive"
        );
        // Everything else comes from the catalog, including correcting a typo.
        assert_eq!(imported.kit.name, "Lion Knights' Castle");
        assert_eq!(imported.kit.piece_count, 4514);
        assert_eq!(imported.kit.theme, "Castle");
        assert_eq!(imported.kit.release_year, Some(2022));
        assert_eq!(imported.parts.len(), 1);
    }

    /// A brand-new kit has nothing to preserve, so both fields start empty rather
    /// than inheriting a previous kit's values.
    #[test]
    fn a_new_kit_starts_without_a_price_or_notes() {
        let imported = to_import(info(), None);
        assert_eq!(imported.kit.retail_price_cents, 0);
        assert_eq!(imported.kit.notes, "");
        assert_eq!(imported.kit.name, "Lion Knights' Castle");
    }

    /// A cached lookup must say so, or the UI's badge never appears.
    #[test]
    fn cache_state_is_carried_to_the_ui() {
        let mut source = info();
        source.from_cache = true;
        assert!(to_import(source, None).from_cache);
        assert!(!to_import(info(), None).from_cache);
    }
}
