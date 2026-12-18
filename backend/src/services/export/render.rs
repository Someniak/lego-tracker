//! Workbook rendering: the four sheets and their cell formats.
use rust_xlsxwriter::{Format, Workbook, Worksheet, XlsxError};

use crate::error::{ApiResult, ServiceError};
use crate::models::{CopyOut, KitOut, PartOut, StatsOut};

/// Money: cents in, a spreadsheet number out. One division, one place.
pub fn money(cents: i64) -> f64 {
    cents as f64 / 100.0
}

/// The condition shown on a kit card. `list_kits` returns an empty string for a
/// set with no live copy, which is a wire detail — the UI says "Not owned" and so
/// must the export, or a reader takes the blank for missing data.
pub fn condition_label(condition: &str) -> &str {
    if condition.is_empty() {
        "Not owned"
    } else {
        condition
    }
}

struct Formats {
    header: Format,
    currency: Format,
    integer: Format,
    plain: Format,
    dimmed: Format,
    dimmed_currency: Format,
    dimmed_integer: Format,
}

pub fn render(
    totals: &StatsOut,
    kit_rows: &[KitOut],
    copy_rows: &[CopyOut],
    part_rows: &[PartOut],
) -> ApiResult<Vec<u8>> {
    let mut workbook = Workbook::new();
    let formats = Formats {
        header: Format::new()
            .set_bold()
            .set_background_color("#C4281C")
            .set_font_color("#FFFFFF"),
        currency: Format::new().set_num_format("€#,##0.00"),
        integer: Format::new().set_num_format("#,##0"),
        // Sold rows are dimmed rather than hidden: they are in the ledger but not
        // in the totals, and the reader should be able to see which is which. The
        // font colour is repeated on every numeric format because a cell carries
        // exactly one `Format` — reusing `currency` would paint a sold row's money
        // black and dim only its text, which reads as a rendering bug rather than
        // a signal.
        plain: Format::new(),
        dimmed: Format::new().set_font_color("#7A7A7A"),
        dimmed_currency: Format::new()
            .set_num_format("€#,##0.00")
            .set_font_color("#7A7A7A"),
        dimmed_integer: Format::new()
            .set_num_format("#,##0")
            .set_font_color("#7A7A7A"),
    };

    write_summary(&mut workbook, totals, &formats)?;
    write_sets(&mut workbook, kit_rows, &formats)?;
    write_copies(&mut workbook, copy_rows, &formats)?;
    write_parts(&mut workbook, part_rows, &formats)?;

    workbook.save_to_buffer().map_err(|err| {
        tracing::error!(error = %err, "could not serialise the workbook");
        ServiceError::Internal("The export could not be generated.".into())
    })
}

fn write_summary(workbook: &mut Workbook, totals: &StatsOut, formats: &Formats) -> ApiResult<()> {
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
        .write_string_with_format(3, 0, "Totals", &formats.header)
        .map_err(xlsx_err)?;
    sheet
        .write_string_with_format(3, 1, "", &formats.header)
        .map_err(xlsx_err)?;
    for (i, (label, value, is_money)) in summary.iter().enumerate() {
        let row = 4 + i as u32;
        sheet.write_string(row, 0, *label).map_err(xlsx_err)?;
        if *is_money {
            sheet
                .write_number_with_format(row, 1, *value, &formats.currency)
                .map_err(xlsx_err)?;
        } else {
            sheet
                .write_number_with_format(row, 1, *value, &formats.integer)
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
    Ok(())
}

fn write_sets(workbook: &mut Workbook, kit_rows: &[KitOut], formats: &Formats) -> ApiResult<()> {
    let sheet = workbook.add_worksheet();
    sheet.set_name("Sets").map_err(xlsx_err)?;
    let headers = [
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
    for (c, h) in headers.iter().enumerate() {
        sheet
            .write_string_with_format(0, c as u16, *h, &formats.header)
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
            .write_number_with_format(row, 4, k.kit.piece_count as f64, &formats.integer)
            .map_err(xlsx_err)?;
        sheet
            .write_number_with_format(row, 5, k.kit.minifig_count as f64, &formats.integer)
            .map_err(xlsx_err)?;
        sheet
            .write_number_with_format(row, 6, money(k.kit.retail_price_cents), &formats.currency)
            .map_err(xlsx_err)?;
        sheet
            .write_number_with_format(row, 7, k.owned_count as f64, &formats.integer)
            .map_err(xlsx_err)?;
        sheet
            .write_number_with_format(row, 8, k.owned_pieces as f64, &formats.integer)
            .map_err(xlsx_err)?;
        sheet
            .write_number_with_format(row, 9, money(k.owned_value_cents), &formats.currency)
            .map_err(xlsx_err)?;
        sheet
            .write_number_with_format(row, 10, money(k.spent_cents), &formats.currency)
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
    Ok(())
}

fn write_copies(
    workbook: &mut Workbook,
    copy_rows: &[CopyOut],
    formats: &Formats,
) -> ApiResult<()> {
    let sheet = workbook.add_worksheet();
    sheet.set_name("Copies").map_err(xlsx_err)?;
    let headers = [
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
    for (c, h) in headers.iter().enumerate() {
        sheet
            .write_string_with_format(0, c as u16, *h, &formats.header)
            .map_err(xlsx_err)?;
    }
    for (i, copy) in copy_rows.iter().enumerate() {
        write_copy_row(sheet, 1 + i as u32, copy, formats)?;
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
    Ok(())
}

fn write_copy_row(
    sheet: &mut Worksheet,
    row: u32,
    c: &CopyOut,
    formats: &Formats,
) -> ApiResult<()> {
    // The four styles each sold row can need, picked once instead of building
    // a `Format` per cell.
    let (style, num) = if c.is_sold {
        (&formats.dimmed, &formats.dimmed_currency)
    } else {
        (&formats.plain, &formats.currency)
    };
    let int = if c.is_sold {
        &formats.dimmed_integer
    } else {
        &formats.integer
    };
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
    match c.effective_value_cents {
        Some(cents) => sheet
            .write_number_with_format(row, 7, money(cents), num)
            .map_err(xlsx_err)?,
        None => sheet
            .write_string_with_format(row, 7, "—", style)
            .map_err(xlsx_err)?,
    };
    match c.total_value_cents {
        Some(cents) => sheet
            .write_number_with_format(row, 8, money(cents), num)
            .map_err(xlsx_err)?,
        None => sheet
            .write_string_with_format(row, 8, "—", style)
            .map_err(xlsx_err)?,
    };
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
    Ok(())
}

fn write_parts(workbook: &mut Workbook, part_rows: &[PartOut], formats: &Formats) -> ApiResult<()> {
    let sheet = workbook.add_worksheet();
    sheet.set_name("Loose parts").map_err(xlsx_err)?;
    let headers = [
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
    for (c, h) in headers.iter().enumerate() {
        sheet
            .write_string_with_format(0, c as u16, *h, &formats.header)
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
            .write_number_with_format(row, 4, p.part.quantity as f64, &formats.integer)
            .map_err(xlsx_err)?;
        sheet
            .write_number_with_format(row, 5, money(p.part.unit_value_cents), &formats.currency)
            .map_err(xlsx_err)?;
        sheet
            .write_number_with_format(row, 6, money(p.total_value_cents), &formats.currency)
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
    Ok(())
}

/// A workbook error is never the client's fault, and its message can carry
/// filesystem detail, so it is logged and answered generically.
pub fn xlsx_err(err: XlsxError) -> ServiceError {
    tracing::error!(error = %err, "spreadsheet write failed");
    ServiceError::Internal("The export could not be generated.".into())
}
