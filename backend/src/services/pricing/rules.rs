//! Price row and total calculations.
use super::models::{
    CachedQuote, PriceKitRow, PriceRow, PriceTotals, STALE_AFTER_DAYS, TotalSource,
};
use crate::integrations::model::{SourceId, SourceValue};

/// A provider id in the pricing cache. Every non-empty provider id is valid:
/// the registry supplies the identity dynamically, so there is no fixed list
/// to reject unknown names against.
pub fn source_id_from(value: &str) -> Option<SourceId> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return None;
    }
    let valid = trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    valid.then(|| SourceId::new(trimmed))
}

/// The sources that contributed the most rows, for the UI's summary line.
///
/// Counted from the rows rather than from a hard-coded chain: a source that
/// never actually answered should not be presented as a source of these figures.
/// Ties follow the dynamic provider order supplied by the registry.
pub fn source_usage(rows: &[PriceRow], chain: &[&str]) -> Vec<(SourceId, usize)> {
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
    counts.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| chain_rank(a.0.as_str(), chain).cmp(&chain_rank(b.0.as_str(), chain)))
            .then_with(|| a.0.as_str().cmp(b.0.as_str()))
    });
    counts
}

fn chain_rank(id: &str, chain: &[&str]) -> usize {
    chain
        .iter()
        .position(|entry| *entry == id)
        .unwrap_or(usize::MAX)
}

/// Shape one kit and its (optional) quote into a row.
///
/// Split out from the queries so the rules that need thought — which number is
/// the introduction price, what a missing field means, when a quote is stale —
/// are testable with no database.
pub fn row_from(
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
        refused_sources: Vec::new(),
    }
}

pub fn totals_of(rows: &[PriceRow]) -> PriceTotals {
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
        totals.copies = totals.copies.saturating_add(copies);
        totals.sealed_boxes = totals.sealed_boxes.saturating_add(sealed_boxes);
        totals.opened_boxes = totals.opened_boxes.saturating_add(opened_boxes);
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
            totals.intro_cents = totals
                .intro_cents
                .saturating_add(intro.saturating_mul(copies));
        }
        if let Some(unopened) = row.unopened_cents {
            totals.unopened_cents = totals
                .unopened_cents
                .saturating_add(unopened.saturating_mul(sealed_boxes));
            totals.sealed_boxes_priced = totals.sealed_boxes_priced.saturating_add(sealed_boxes);
        }
        if let Some(opened) = row.opened_cents {
            totals.opened_cents = totals
                .opened_cents
                .saturating_add(opened.saturating_mul(opened_boxes));
            totals.opened_boxes_priced = totals.opened_boxes_priced.saturating_add(opened_boxes);
        }

        // A gain is only meaningful where both numbers exist for the same boxes.
        if let (Some(intro), Some(unopened)) = (row.intro_cents, row.unopened_cents)
            && sealed_boxes > 0
        {
            totals.compared_sets = totals.compared_sets.saturating_add(1);
            totals.unopened_gain_cents = totals
                .unopened_gain_cents
                .saturating_add(unopened.saturating_sub(intro).saturating_mul(sealed_boxes));
            unopened_base = unopened_base.saturating_add(intro.saturating_mul(sealed_boxes));
        }
        if let (Some(intro), Some(opened)) = (row.intro_cents, row.opened_cents)
            && opened_boxes > 0
        {
            totals.opened_gain_cents = totals
                .opened_gain_cents
                .saturating_add(opened.saturating_sub(intro).saturating_mul(opened_boxes));
            opened_base = opened_base.saturating_add(intro.saturating_mul(opened_boxes));
        }
    }

    // Sealed + opened, and the same boxes valued at introduction. Computed from
    // the totals rather than summed per row so the two headline numbers can
    // never disagree with the figures printed beneath them. Every box is either
    // sealed or opened, so the two bases cover each box once.
    totals.combined_cents = totals.unopened_cents.saturating_add(totals.opened_cents);
    totals.combined_gain_cents = totals
        .unopened_gain_cents
        .saturating_add(totals.opened_gain_cents);
    // The base is the introduction price of the boxes the two market figures
    // actually cover — not the whole collection's, which would count sets that
    // have no market price and make the printed comparison a fiction. It is the
    // same denominator `combined_gain_pct` divides by, so the euro amount and the
    // percentage on the card always describe the same boxes.
    let combined_base = unopened_base.saturating_add(opened_base);
    totals.combined_intro_cents = combined_base;

    totals.unopened_gain_pct = percent(totals.unopened_gain_cents, unopened_base);
    totals.opened_gain_pct = percent(totals.opened_gain_cents, opened_base);
    totals.combined_gain_pct = percent(totals.combined_gain_cents, combined_base);

    totals
}

/// Add one row's contributions to a per-condition source tally.
pub fn tally_sources(acc: &mut Vec<TotalSource>, values: &[SourceValue]) {
    for value in values {
        let id = value.source.as_str();
        match acc.iter_mut().find(|entry| entry.id == id) {
            Some(entry) => entry.sets += 1,
            None => acc.push(TotalSource {
                id: id.to_string(),
                label: value.label_text().to_string(),
                sets: 1,
            }),
        }
    }
    // Stable order, so the list does not shuffle between requests.
    acc.sort_by(|left, right| left.id.cmp(&right.id));
}

/// A signed whole percentage, or `None` when the base is not a number you can
/// divide by. A zero base is not "0%" — it is "there is nothing to compare".
pub fn percent(gain_cents: i64, base_cents: i64) -> Option<i64> {
    if base_cents <= 0 {
        return None;
    }
    // Rounded half-away-from-zero so a small drop does not report as `0%`, which
    // would read as "unchanged". The rounding term takes the *gain's* sign: adding
    // half the base to a negative numerator would round towards zero and report
    // -9.5% as -9 instead of -10.
    let scaled = gain_cents.saturating_mul(100);
    let rounding = gain_cents.signum().saturating_mul(base_cents / 2);
    let rounded = scaled.saturating_add(rounding) / base_cents;
    Some(rounded)
}
