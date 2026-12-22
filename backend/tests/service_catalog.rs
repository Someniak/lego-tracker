//! Catalog mapping tests.
use lego_tracker::integrations::brickset::public::SetPage;
use lego_tracker::models::{KitOut, KitRow};
use lego_tracker::services::catalog::to_import;

fn page() -> SetPage {
    SetPage {
        set_number: "10305-1".into(),
        // Deliberately different from the stored kit's name, so the test
        // proves the catalog's value is the one that lands.
        name: "Lion Knights' Castle".into(),
        theme: "Icons".into(),
        theme_group: "Model making".into(),
        subtheme: "Castle System".into(),
        year_released: Some(2022),
        piece_count: Some(4514),
        minifig_count: Some(22),
        retail_price_cents: Some(39_999),
        retail_currency: "EUR".into(),
        value_new_cents: Some(36_200),
        value_used_cents: Some(38_700),
        retail_is_estimate: false,
        image_url: Some("https://images.brickset.com/sets/images/10305-1.jpg".into()),
    }
}

fn stored(retail: i64, notes: &str) -> KitOut {
    KitOut {
        kit: KitRow {
            id: 7,
            set_number: "10305-1".into(),
            name: "my typo".into(),
            theme: "Mine".into(),
            release_year: None,
            piece_count: 0,
            minifig_count: 0,
            retail_price_cents: retail,
            notes: notes.into(),
            created_at: String::new(),
            updated_at: String::new(),
        },
        owned_count: 0,
        owned_pieces: 0,
        owned_value_cents: 0,
        spent_cents: 0,
        paid_known: false,
        condition: String::new(),
        conditions: vec![],
        market_new_cents: None,
        market_used_cents: None,
        market_fetched_at: None,
        market_is_stale: false,
    }
}

/// The promise the UI makes: a lookup fills in the set's facts and leaves
/// your money and your notes alone.
#[test]
fn editing_keeps_the_collectors_price_and_notes() {
    let imported = to_import(page(), Some(stored(29_999, "Bought at LEGO House")));
    assert_eq!(
        imported.kit.retail_price_cents, 29_999,
        "price must survive"
    );
    assert_eq!(
        imported.kit.notes, "Bought at LEGO House",
        "notes must survive"
    );
    // Everything else comes from the catalog, including fixing a typo.
    assert_eq!(imported.kit.name, "Lion Knights' Castle");
    assert_eq!(imported.kit.piece_count, 4514);
    assert_eq!(imported.kit.release_year, Some(2022));
    // The catalog's own figure is still offered separately.
    assert_eq!(imported.suggested_retail_cents, Some(39_999));
}

/// A new kit has nothing to preserve, so the catalog's RRP is offered as a
/// prefill — otherwise the copy's value would fall back to zero.
#[test]
fn a_new_kit_is_offered_the_catalog_price() {
    let imported = to_import(page(), None);
    assert_eq!(imported.kit.retail_price_cents, 39_999);
    assert_eq!(imported.kit.notes, "");
}

/// An existing kit with no price recorded may take the catalog's, since
/// there is nothing to overwrite.
#[test]
fn an_existing_kit_with_no_price_may_take_the_catalogs() {
    let imported = to_import(page(), Some(stored(0, "")));
    assert_eq!(imported.kit.retail_price_cents, 39_999);
}

#[test]
fn a_set_with_no_catalog_price_does_not_become_free() {
    let mut source = page();
    source.retail_price_cents = None;
    let imported = to_import(source, None);
    assert_eq!(imported.kit.retail_price_cents, 0);
    assert_eq!(imported.suggested_retail_cents, None);
}

/// Theme should be specific enough to group by: "Icons · Castle System"
/// beats a bare "Icons" when you own several Icons sets.
#[test]
fn theme_combines_theme_and_subtheme() {
    assert_eq!(to_import(page(), None).kit.theme, "Icons · Castle System");
    let mut source = page();
    source.subtheme = String::new();
    assert_eq!(to_import(source, None).kit.theme, "Icons");
}

#[test]
fn market_value_and_estimate_flag_reach_the_ui() {
    let mut source = page();
    source.retail_is_estimate = true;
    let imported = to_import(source, None);
    assert_eq!(imported.market_value_new_cents, Some(36_200));
    assert_eq!(imported.market_value_used_cents, Some(38_700));
    assert!(imported.retail_is_estimate);
}
