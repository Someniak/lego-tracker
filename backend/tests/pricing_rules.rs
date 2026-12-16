//! Pricing rule (pure calculation) tests.
use lego_tracker::integrations::model::{Quote, SourceId};
use lego_tracker::services::pricing::models::{CachedQuote, PriceKitRow};
use lego_tracker::services::pricing::rules::*;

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
    quote.add("brickset", "Brickset", Some(36_200), Some(38_700));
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
    quote.add("brickowl", "BrickOwl", Some(45_183), None);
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
    quote.add("brickset", "Brickset", Some(35_900), Some(38_800));
    quote.add("brickowl", "BrickOwl", Some(45_183), Some(39_159));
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
    assert_eq!(row.sealed_sources[0].source, SourceId::new("brickset"));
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
    quote.add("brickset", "Brickset", Some(35_900), None);
    quote.add("brickowl", "BrickOwl", Some(45_183), Some(39_159));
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

    let sealed: Vec<&str> = totals
        .sealed_sources
        .iter()
        .map(|s| s.id.as_str())
        .collect();
    let opened: Vec<&str> = totals
        .opened_sources
        .iter()
        .map(|s| s.id.as_str())
        .collect();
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
    quote.add("brickset", "Brickset", Some(35_900), None);
    quote.add("brickowl", "BrickOwl", Some(45_183), Some(39_159));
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

    let sealed: Vec<&str> = totals
        .sealed_sources
        .iter()
        .map(|s| s.id.as_str())
        .collect();
    let opened: Vec<&str> = totals
        .opened_sources
        .iter()
        .map(|s| s.id.as_str())
        .collect();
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
fn stored_source_names_accept_dynamic_provider_ids() {
    for id in ["brickset", "brickowl", "bricklink", "custom-source"] {
        assert_eq!(source_id_from(id), Some(SourceId::new(id)));
    }
    // Any well-formed provider id is valid — there is no fixed integration list.
    assert_eq!(source_id_from("ebay"), Some(SourceId::new("ebay")));
    assert_eq!(source_id_from(""), None);
    assert_eq!(source_id_from("../bad"), None);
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
    let usage = source_usage(&rows, &["brickset", "brickowl", "bricklink"]);
    assert_eq!(
        usage.first().map(|(id, _)| id.clone()),
        Some(SourceId::new("brickowl"))
    );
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
    let usage = source_usage(&rows, &["brickset", "brickowl", "bricklink"]);
    assert_eq!(usage, vec![(SourceId::new("brickset"), 1)]);
    assert!(
        source_usage(&[], &["brickset", "brickowl", "bricklink"]).is_empty(),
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
    let usage = source_usage(&rows, &["brickset", "brickowl", "bricklink"]);
    assert_eq!(
        usage.first().map(|(id, _)| id.clone()),
        Some(SourceId::new("brickset"))
    );
}
