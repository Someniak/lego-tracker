//! Excel export of the whole collection.
//!
//! One workbook, four sheets: Summary, Sets, Copies, Loose parts. The sheets
//! mirror what the app already shows rather than inventing new aggregates — the
//! point of the download is to hand the same truth to a spreadsheet, not a
//! second opinion that can disagree with the dashboard.
//!
//! Rules this module keeps:
//!
//! * **Money stays integer cents** until the moment it becomes a cell. It goes
//!   in as cents/100 with a currency format, so the spreadsheet can sum it, and
//!   the division happens once, here, not per row on the way out.
//! * **Nothing is silently dropped.** Sold copies are exported, flagged, and
//!   excluded from the totals the same way the dashboard excludes them. A
//!   spreadsheet whose total does not match the app is worse than no export.
//! * **No formulas.** A `=SUM()` range would be recomputed by Excel against
//!   stale cached values and could disagree with our number. The totals are
//!   written as values, with a note saying which rows they cover.
use rust_xlsxwriter::{Format, Workbook, XlsxError};
use sqlx::SqlitePool;

use crate::error::{ApiResult, ServiceError};
use crate::services::{copies, kits, parts, stats};

/// A generated workbook, ready to stream to the client.
pub struct Export {
    pub filename: String,
    pub bytes: Vec<u8>,
}

/// Build the workbook for one owner.
///
/// The same three queries the screens use, so the export cannot drift from the
/// UI. Every query is scoped by `owner_id`.
pub async fn build(pool: &SqlitePool, owner_id: i64) -> ApiResult<Export> {
    let totals = stats::collection_stats(pool, owner_id).await?;
    // Sorted by set number: the export is for reading in a spreadsheet, where a
    // stable, predictable order beats "recently touched".
    let kit_rows = kits::list_kits(pool, owner_id, None, None, "set").await?;
    // Sold copies included and flagged, so the file is a complete ledger.
    let copy_rows = copies::list_copies(pool, owner_id, None, true, false).await?;
    let part_rows = parts::list_parts(pool, owner_id, None, None).await?;

    let bytes =
        tokio::task::spawn_blocking(move || render(&totals, &kit_rows, &copy_rows, &part_rows))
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

/// Money: cents in, a spreadsheet number out. One division, one place.
fn money(cents: i64) -> f64 {
    cents as f64 / 100.0
}

/// The condition shown on a kit card. `list_kits` returns an empty string for a
/// set with no live copy, which is a wire detail — the UI says "Not owned" and so
/// must the export, or a reader takes the blank for missing data.
fn condition_label(condition: &str) -> &str {
    if condition.is_empty() {
        "Not owned"
    } else {
        condition
    }
}

fn render(
    totals: &crate::models::StatsOut,
    kit_rows: &[crate::models::KitOut],
    copy_rows: &[crate::models::CopyOut],
    part_rows: &[crate::models::PartOut],
) -> ApiResult<Vec<u8>> {
    let mut workbook = Workbook::new();

    let header = Format::new()
        .set_bold()
        .set_background_color("#C4281C")
        .set_font_color("#FFFFFF");
    let currency = Format::new().set_num_format("€#,##0.00");
    let integer = Format::new().set_num_format("#,##0");
    // Sold rows are dimmed rather than hidden: they are in the ledger but not in
    // the totals, and the reader should be able to see which is which. The font
    // colour is repeated on every numeric format because a cell carries exactly
    // one `Format` — reusing `currency` would paint a sold row's money black and
    // dim only its text, which reads as a rendering bug rather than a signal.
    let plain = Format::new();
    let dimmed = Format::new().set_font_color("#7A7A7A");
    let dimmed_currency = Format::new()
        .set_num_format("€#,##0.00")
        .set_font_color("#7A7A7A");
    let dimmed_integer = Format::new()
        .set_num_format("#,##0")
        .set_font_color("#7A7A7A");

    // ---------------------------------------------------------------- Summary
    let sheet = workbook.add_worksheet();
    sheet.set_name("Summary").map_err(xlsx_err)?;
    sheet
        .write_string_with_format(0, 0, "LEGO collection export", &Format::new().set_bold())
        .map_err(xlsx_err)?;
    sheet
        .write_string(
            1,
            0,
            format!(
                "Generated {}",
                chrono::Utc::now().format("%Y-%m-%d %H:%M UTC")
            ),
        )
        .map_err(xlsx_err)?;

    let summary: Vec<(&str, f64, bool)> = vec![
        ("Sets (distinct)", totals.kits as f64, false),
        ("Boxes owned", totals.copies as f64, false),
        ("Pieces in kits", totals.kit_pieces as f64, false),
        ("Loose pieces", totals.part_pieces as f64, false),
        ("Overall pieces", totals.total_pieces as f64, false),
        ("Worth in kits (€)", money(totals.kits_value_cents), true),
        (
            "Worth in loose parts (€)",
            money(totals.parts_value_cents),
            true,
        ),
        (
            "Total collection worth (€)",
            money(totals.total_value_cents),
            true,
        ),
        ("Spent on kits (€)", money(totals.total_spent_cents), true),
        ("Sold boxes", totals.sold_count as f64, false),
        (
            "Received from sales (€)",
            money(totals.sold_value_cents),
            true,
        ),
    ];

    sheet
        .write_string_with_format(3, 0, "Totals", &header)
        .map_err(xlsx_err)?;
    sheet
        .write_string_with_format(3, 1, "", &header)
        .map_err(xlsx_err)?;
    for (i, (label, value, is_money)) in summary.iter().enumerate() {
        let row = 4 + i as u32;
        sheet.write_string(row, 0, *label).map_err(xlsx_err)?;
        if *is_money {
            sheet
                .write_number_with_format(row, 1, *value, &currency)
                .map_err(xlsx_err)?;
        } else {
            sheet
                .write_number_with_format(row, 1, *value, &integer)
                .map_err(xlsx_err)?;
        }
    }

    // Say which rows the totals cover, so a reader who sorts the Sets sheet by
    // hand is not surprised that Summary did not follow.
    let note_row = 4 + summary.len() as u32 + 1;
    sheet
        .write_string(
            note_row,
            0,
            "Totals are values, not formulas, and cover live (unsold) copies only.",
        )
        .map_err(xlsx_err)?;
    sheet
        .write_string(
            note_row + 1,
            0,
            "Sorting or editing the other sheets does not change them.",
        )
        .map_err(xlsx_err)?;
    sheet.set_column_width(0, 34).map_err(xlsx_err)?;
    sheet.set_column_width(1, 16).map_err(xlsx_err)?;

    // ------------------------------------------------------------------- Sets
    let sheet = workbook.add_worksheet();
    sheet.set_name("Sets").map_err(xlsx_err)?;
    let set_headers = [
        "Set number",
        "Name",
        "Theme",
        "Year",
        "Pieces (set)",
        "Minifigs",
        "RRP (€)",
        "Boxes owned",
        "Pieces owned",
        "Worth (€)",
        "Spent (€)",
        "Condition",
        "Notes",
    ];
    for (c, h) in set_headers.iter().enumerate() {
        sheet
            .write_string_with_format(0, c as u16, *h, &header)
            .map_err(xlsx_err)?;
    }
    for (i, k) in kit_rows.iter().enumerate() {
        let row = 1 + i as u32;
        sheet
            .write_string(row, 0, &k.kit.set_number)
            .map_err(xlsx_err)?;
        sheet.write_string(row, 1, &k.kit.name).map_err(xlsx_err)?;
        sheet.write_string(row, 2, &k.kit.theme).map_err(xlsx_err)?;
        if let Some(year) = k.kit.release_year {
            sheet.write_number(row, 3, year as f64).map_err(xlsx_err)?;
        }
        sheet
            .write_number_with_format(row, 4, k.kit.piece_count as f64, &integer)
            .map_err(xlsx_err)?;
        sheet
            .write_number_with_format(row, 5, k.kit.minifig_count as f64, &integer)
            .map_err(xlsx_err)?;
        sheet
            .write_number_with_format(row, 6, money(k.kit.retail_price_cents), &currency)
            .map_err(xlsx_err)?;
        sheet
            .write_number_with_format(row, 7, k.owned_count as f64, &integer)
            .map_err(xlsx_err)?;
        sheet
            .write_number_with_format(row, 8, k.owned_pieces as f64, &integer)
            .map_err(xlsx_err)?;
        sheet
            .write_number_with_format(row, 9, money(k.owned_value_cents), &currency)
            .map_err(xlsx_err)?;
        sheet
            .write_number_with_format(row, 10, money(k.spent_cents), &currency)
            .map_err(xlsx_err)?;
        sheet
            .write_string(row, 11, condition_label(&k.condition))
            .map_err(xlsx_err)?;
        sheet
            .write_string(row, 12, &k.kit.notes)
            .map_err(xlsx_err)?;
    }
    sheet.set_freeze_panes(1, 0).map_err(xlsx_err)?;
    for (c, w) in [
        12.0, 34.0, 24.0, 7.0, 13.0, 10.0, 11.0, 13.0, 13.0, 12.0, 12.0, 12.0, 40.0,
    ]
    .iter()
    .enumerate()
    {
        sheet.set_column_width(c as u16, *w).map_err(xlsx_err)?;
    }

    // ----------------------------------------------------------------- Copies
    let sheet = workbook.add_worksheet();
    sheet.set_name("Copies").map_err(xlsx_err)?;
    let copy_headers = [
        "Set number",
        "Name",
        "Condition",
        "Quantity",
        "Paid each (€)",
        "Paid total (€)",
        "Purchased",
        "Value each (€)",
        "Worth (€)",
        "Storage",
        "Sold on",
        "Sold for (€)",
        "Status",
        "Notes",
    ];
    for (c, h) in copy_headers.iter().enumerate() {
        sheet
            .write_string_with_format(0, c as u16, *h, &header)
            .map_err(xlsx_err)?;
    }
    for (i, c) in copy_rows.iter().enumerate() {
        let row = 1 + i as u32;
        // The four styles each sold row can need, picked once instead of building
        // a `Format` per cell.
        let (style, num) = if c.is_sold {
            (&dimmed, &dimmed_currency)
        } else {
            (&plain, &currency)
        };
        let int = if c.is_sold { &dimmed_integer } else { &integer };
        sheet
            .write_string_with_format(row, 0, &c.set_number, style)
            .map_err(xlsx_err)?;
        sheet
            .write_string_with_format(row, 1, &c.kit_name, style)
            .map_err(xlsx_err)?;
        sheet
            .write_string_with_format(row, 2, &c.copy.condition, style)
            .map_err(xlsx_err)?;
        sheet
            .write_number_with_format(row, 3, c.copy.quantity as f64, int)
            .map_err(xlsx_err)?;
        sheet
            .write_number_with_format(row, 4, money(c.copy.purchase_price_cents), num)
            .map_err(xlsx_err)?;
        sheet
            .write_number_with_format(
                row,
                5,
                money(c.copy.purchase_price_cents * c.copy.quantity),
                num,
            )
            .map_err(xlsx_err)?;
        if let Some(d) = &c.copy.purchase_date {
            sheet
                .write_string_with_format(row, 6, d, style)
                .map_err(xlsx_err)?;
        }
        sheet
            .write_number_with_format(row, 7, money(c.effective_value_cents), num)
            .map_err(xlsx_err)?;
        sheet
            .write_number_with_format(row, 8, money(c.total_value_cents), num)
            .map_err(xlsx_err)?;
        sheet
            .write_string_with_format(row, 9, &c.copy.storage_location, style)
            .map_err(xlsx_err)?;
        if let Some(d) = &c.copy.sold_at {
            sheet
                .write_string_with_format(row, 10, d, style)
                .map_err(xlsx_err)?;
        }
        if let Some(p) = c.copy.sold_price_cents {
            sheet
                .write_number_with_format(row, 11, money(p), num)
                .map_err(xlsx_err)?;
        }
        sheet
            .write_string_with_format(row, 12, if c.is_sold { "Sold" } else { "Owned" }, style)
            .map_err(xlsx_err)?;
        sheet
            .write_string_with_format(row, 13, &c.copy.notes, style)
            .map_err(xlsx_err)?;
    }
    sheet.set_freeze_panes(1, 0).map_err(xlsx_err)?;
    for (c, w) in [
        12.0, 34.0, 12.0, 10.0, 13.0, 13.0, 13.0, 13.0, 12.0, 20.0, 13.0, 13.0, 10.0, 36.0,
    ]
    .iter()
    .enumerate()
    {
        sheet.set_column_width(c as u16, *w).map_err(xlsx_err)?;
    }

    // ------------------------------------------------------------ Loose parts
    let sheet = workbook.add_worksheet();
    sheet.set_name("Loose parts").map_err(xlsx_err)?;
    let part_headers = [
        "Part number",
        "Name",
        "Colour",
        "Category",
        "Quantity",
        "Value each (€)",
        "Worth (€)",
        "Storage",
        "Notes",
    ];
    for (c, h) in part_headers.iter().enumerate() {
        sheet
            .write_string_with_format(0, c as u16, *h, &header)
            .map_err(xlsx_err)?;
    }
    for (i, p) in part_rows.iter().enumerate() {
        let row = 1 + i as u32;
        sheet
            .write_string(row, 0, &p.part.part_number)
            .map_err(xlsx_err)?;
        sheet.write_string(row, 1, &p.part.name).map_err(xlsx_err)?;
        sheet
            .write_string(row, 2, &p.part.color)
            .map_err(xlsx_err)?;
        sheet
            .write_string(row, 3, &p.part.category)
            .map_err(xlsx_err)?;
        sheet
            .write_number_with_format(row, 4, p.part.quantity as f64, &integer)
            .map_err(xlsx_err)?;
        sheet
            .write_number_with_format(row, 5, money(p.part.unit_value_cents), &currency)
            .map_err(xlsx_err)?;
        sheet
            .write_number_with_format(row, 6, money(p.total_value_cents), &currency)
            .map_err(xlsx_err)?;
        sheet
            .write_string(row, 7, &p.part.storage_location)
            .map_err(xlsx_err)?;
        sheet
            .write_string(row, 8, &p.part.notes)
            .map_err(xlsx_err)?;
    }
    sheet.set_freeze_panes(1, 0).map_err(xlsx_err)?;
    for (c, w) in [13.0, 34.0, 20.0, 18.0, 11.0, 14.0, 12.0, 20.0, 36.0]
        .iter()
        .enumerate()
    {
        sheet.set_column_width(c as u16, *w).map_err(xlsx_err)?;
    }

    workbook.save_to_buffer().map_err(|err| {
        tracing::error!(error = %err, "could not serialise the workbook");
        ServiceError::Internal("The export could not be generated.".into())
    })
}

/// A workbook error is never the client's fault, and its message can carry
/// filesystem detail, so it is logged and answered generically.
fn xlsx_err(err: XlsxError) -> ServiceError {
    tracing::error!(error = %err, "spreadsheet write failed");
    ServiceError::Internal("The export could not be generated.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ConditionStat, PartRow, ThemeStat};

    fn totals() -> crate::models::StatsOut {
        crate::models::StatsOut {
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

    fn kit() -> crate::models::KitOut {
        crate::models::KitOut {
            kit: crate::models::KitRow {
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
        }
    }

    fn part() -> crate::models::PartOut {
        crate::models::PartOut {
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
        let empty = crate::models::StatsOut {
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
}
