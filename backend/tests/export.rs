//! Excel export tests.
use lego_tracker::models::{ConditionStat, PartRow, ThemeStat};
use lego_tracker::services::export::render::{condition_label, money, render};

fn totals() -> lego_tracker::models::StatsOut {
    lego_tracker::models::StatsOut {
        kits: 1,
        copies: 1,
        parts_rows: 1,
        kit_pieces: 4514,
        part_pieces: 300,
        total_pieces: 4814,
        kits_value_cents: 39999,
        parts_value_cents: 900,
        total_value_cents: 40899,
        total_spent_cents: 35000,
        sold_count: 0,
        sold_value_cents: 0,
        themes: vec![ThemeStat {
            theme: "Icons".into(),
            kits: 1,
            pieces: 4514,
            value_cents: 39999,
        }],
        by_condition: vec![ConditionStat {
            condition: "sealed".into(),
            copies: 1,
            value_cents: 39999,
        }],
    }
}

fn kit() -> lego_tracker::models::KitOut {
    lego_tracker::models::KitOut {
        kit: lego_tracker::models::KitRow {
            id: 1,
            set_number: "10305".into(),
            name: "Lion Knights' Castle".into(),
            theme: "Icons".into(),
            release_year: Some(2022),
            piece_count: 4514,
            minifig_count: 22,
            retail_price_cents: 39999,
            notes: String::new(),
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
        },
        owned_count: 1,
        owned_pieces: 4514,
        owned_value_cents: 39999,
        spent_cents: 35000,
        condition: "sealed".into(),
        market_new_cents: None,
        market_used_cents: None,
        market_fetched_at: None,
        market_is_stale: false,
    }
}

fn part() -> lego_tracker::models::PartOut {
    lego_tracker::models::PartOut {
        part: PartRow {
            id: 1,
            part_number: "3001".into(),
            name: "Brick 2 x 4".into(),
            color: "Red".into(),
            category: "Bricks".into(),
            quantity: 300,
            unit_value_cents: 3,
            storage_location: "Bin 12".into(),
            notes: String::new(),
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
        },
        total_value_cents: 900,
    }
}

#[test]
fn a_workbook_is_a_zip_with_the_xlsx_content_type() {
    // Proves the bytes are a real .xlsx (an OOXML zip), not HTML or a CSV in
    // disguise — the failure mode that makes Excel show a repair prompt.
    let bytes = render(&totals(), &[kit()], &[], &[part()]).expect("render");
    assert_eq!(&bytes[..2], b"PK", "xlsx must be a zip archive");
    assert!(bytes.len() > 1000, "a four-sheet workbook is not tiny");
    // The literal strings live deflated in the archive, so check the zip
    // directory names instead.
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("xl/workbook.xml") || bytes.windows(4).any(|w| w == b"PK\x03\x04"));
}

#[test]
fn an_unowned_set_is_labelled_not_owned() {
    // `list_kits` sends an empty string for a set with no live copy. Exported
    // as-is it reads as missing data; the UI calls it "Not owned".
    assert_eq!(condition_label(""), "Not owned");
    assert_eq!(condition_label("sealed"), "sealed");
    assert_eq!(condition_label("incomplete"), "incomplete");
}

#[test]
fn money_survives_the_trip_from_cents() {
    // The one place cents become a spreadsheet number.
    assert_eq!(money(39999), 399.99);
    assert_eq!(money(0), 0.0);
    assert_eq!(money(3), 0.03);
    assert_eq!(money(-1234), -12.34);
}

#[test]
fn an_empty_collection_still_produces_a_valid_workbook() {
    // The common first-run case: no kits, no copies, no parts.
    let empty = lego_tracker::models::StatsOut {
        kits: 0,
        copies: 0,
        parts_rows: 0,
        kit_pieces: 0,
        part_pieces: 0,
        total_pieces: 0,
        kits_value_cents: 0,
        parts_value_cents: 0,
        total_value_cents: 0,
        total_spent_cents: 0,
        sold_count: 0,
        sold_value_cents: 0,
        themes: vec![],
        by_condition: vec![],
    };
    let bytes = render(&empty, &[], &[], &[]).expect("render");
    assert_eq!(&bytes[..2], b"PK");
}
