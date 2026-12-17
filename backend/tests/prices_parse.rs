//! Public price parser and aggregation tests.
use lego_tracker::integrations::bricklink::public::parse_bricklink;
use lego_tracker::integrations::brickowl::public::{
    bare_set_number, collapse_markup, parse_brickowl, slugify,
};
use lego_tracker::integrations::model::{
    Quote, SourceId, SourceValue, mean_cents, parse_euro_cents,
};

#[test]
fn a_name_becomes_a_brickowl_slug() {
    assert_eq!(slugify("Lion Knights' Castle"), "lion-knights-castle");
    assert_eq!(slugify("Millennium Falcon"), "millennium-falcon");
    assert_eq!(slugify("Tree House"), "tree-house");
    // Punctuation and runs of separators collapse rather than doubling.
    assert_eq!(slugify("LEGO 2 x 4 Brick -- Red!"), "lego-2-x-4-brick-red");
    // Nothing path-traversable survives.
    assert_eq!(slugify("../../etc/passwd"), "etc-passwd");
    assert_eq!(slugify(""), "");
    assert_eq!(slugify("!!!"), "");
}

#[test]
fn euro_amounts_become_integer_cents() {
    assert_eq!(parse_euro_cents("€391.82"), Some(39_182));
    assert_eq!(parse_euro_cents("€465.00&nbsp;"), Some(46_500));
    assert_eq!(parse_euro_cents("€1,234.56"), Some(123_456));
    // A thousands separator as a space, as some pages render it.
    assert_eq!(parse_euro_cents("€1 234.56"), Some(123_456));
    // A bare euro figure with no cents is whole euros, not a parse failure.
    assert_eq!(parse_euro_cents("€400"), Some(40_000));
    // No euro figure at all: None, never zero.
    assert_eq!(parse_euro_cents("$399.99"), None);
    assert_eq!(parse_euro_cents("£344.99"), None);
    assert_eq!(parse_euro_cents(""), None);
    assert_eq!(parse_euro_cents("€"), None);
}

/// The EU form is ambiguous against the en-GB one, so it is refused rather
/// than guessed at — a wrong number is worse than a missing one.
#[test]
fn an_european_formatted_amount_is_refused_rather_than_misread() {
    // Read as en-GB this would be 109 euros and 2 cents, off by a thousand.
    assert_eq!(parse_euro_cents("€1.092,50"), None);
}

/// The contract this parser depends on: a lot row carries its condition and
/// its price next to each other, and the condition is split by a `<br/>`.
///
/// Taken from the live page, because a fixture that matches a shape the site
/// does not serve is how a parser passes its tests and finds nothing real.
fn brickowl_page() -> String {
    r#"
    <tr class="odd"><td><a href="https://indiabrix.brickowl.com/store/lego-set-10305#1">img</a></td>
      <td><div>New<br/>(Complete)</div></td><td>LEGO Set</td><td>1</td>
      <td><div><span class='price'>€391.59</span></div></td></tr>
    <tr class="even"><td><a href="https://indiabrix.brickowl.com/store/lego-set-10305#2">img</a></td>
      <td><div>New<br/>(Sealed)</div></td><td>LEGO Set</td><td>1</td>
      <td><div><span class='price'>€451.83</span></div></td></tr>
    <tr class="odd"><td><a href="https://orthanc.brickowl.com/store/lego-set-10305#3">img</a></td>
      <td><div>New<br/>(Sealed)</div></td><td>LEGO Set</td><td>1</td>
      <td><div><span class='price'>€465.00&nbsp;</span></div></td></tr>
    <tr class="even"><td><a href="https://other.brickowl.com/store/lego-set-10305#4">img</a></td>
      <td><div>New<br/>(Complete)</div></td><td>LEGO Set</td><td>1</td>
      <td><div><span class='price'>€399.00</span></div></td></tr>
    "#
    .to_string()
}

/// The cheapest lot of each condition is the honest answer: it is what a
/// buyer pays today, not an average of optimistic asking prices.
#[test]
fn brickowl_takes_the_cheapest_lot_per_condition() {
    let quote = parse_brickowl(&brickowl_page());
    assert_eq!(quote.sealed_cents, Some(45_183), "cheapest sealed");
    assert_eq!(quote.opened_cents, Some(39_159), "cheapest complete");
    assert_eq!(quote.listings, Some(4));
    // BrickOwl publishes no RRP; that is Brickset's job.
    assert_eq!(quote.intro_cents, None);
    assert!(quote.has_market());
}

#[test]
fn a_brickowl_page_with_no_lots_is_not_a_quote() {
    let quote = parse_brickowl("<html><body>No listings</body></html>");
    assert_eq!(quote.sealed_cents, None);
    assert_eq!(quote.opened_cents, None);
    assert_eq!(quote.listings, Some(0));
    assert!(!quote.has_market(), "a page with no prices is not a quote");
}

/// A page that lists lots but only of one condition still answers for that
/// condition, and leaves the other unknown rather than guessing.
#[test]
fn a_single_condition_is_answered_alone() {
    let html = r#"<tr class="odd"><td><div>New<br/>(Sealed)</div></td>
        <td><span class='price'>€451.83</span></td>
        <a href="https://x.brickowl.com/store/lego-set-1">x</a></tr>"#;
    let quote = parse_brickowl(html);
    assert_eq!(quote.sealed_cents, Some(45_183));
    assert_eq!(quote.opened_cents, None);
}

/// The two sources want different forms of the same set: Brickset needs the
/// `-1` variant, BrickOwl answers a 404 to it.
#[test]
fn a_brickowl_url_uses_the_bare_set_number() {
    assert_eq!(bare_set_number("10305-1"), "10305");
    assert_eq!(bare_set_number("375-2"), "375");
    assert_eq!(bare_set_number("10305"), "10305");
    // Not a form that can occur after normalisation, but it must not panic
    // or produce an empty path.
    assert_eq!(bare_set_number("-1"), "-1");
}

/// A condition split by markup still reads as one label. Without this the
/// live page matches nothing and every BrickOwl answer looks empty.
#[test]
fn a_condition_split_by_markup_is_still_recognised() {
    assert_eq!(
        collapse_markup("<div>New<br/>(Sealed)</div>"),
        "New (Sealed)"
    );
    assert_eq!(collapse_markup("New<br/>(Complete)"), "New (Complete)");
    // Whitespace runs collapse too, so the label cannot drift on layout.
    assert_eq!(collapse_markup("New\n  (Sealed)"), "New (Sealed)");
}

/// BrickLink's page has no prices today. The parser must say so rather than
/// returning a zero, which would read as "worthless".
#[test]
fn bricklink_reports_no_prices_rather_than_zero() {
    let html = "<html><body>227 Lots For Sale [%mDisplaySalePrice%]</body></html>";
    let quote = parse_bricklink(html);
    assert_eq!(quote.sealed_cents, None);
    assert_eq!(quote.opened_cents, None);
    assert!(!quote.has_market());
}

/// If BrickLink ever server-renders a guide table, this is already able to
/// read it — which is what makes promoting the source a one-line change.
#[test]
fn bricklink_reads_a_guide_table_if_one_appears() {
    let html = r#"
        <table><tr><th>Used</th><td>€388.00</td></tr>
               <tr><th>New</th><td>€359.00</td></tr></table>"#;
    let quote = parse_bricklink(html);
    assert_eq!(quote.opened_cents, Some(38_800));
    assert_eq!(quote.sealed_cents, Some(35_900));
    assert!(quote.has_market());
}

// ----------------------------------------------------- mean aggregation

/// The mean is over every figure discovered, rounded half-up. This is the
/// number the screen shows, so it must not truncate a cent away.
#[test]
fn the_mean_is_rounded_half_up_over_every_figure() {
    let values = vec![
        SourceValue {
            source: SourceId::new("brickset"),
            label: "Brickset".into(),
            cents: 35_900,
        },
        SourceValue {
            source: SourceId::new("brickowl"),
            label: "BrickOwl".into(),
            cents: 45_183,
        },
    ];
    // 81,083 / 2 = 40,541.5 -> 40,542
    assert_eq!(mean_cents(&values), Some(40_542));

    // An odd count, three figures: 300 / 3 stays exact.
    let three = vec![
        SourceValue {
            source: SourceId::new("brickset"),
            label: "Brickset".into(),
            cents: 100,
        },
        SourceValue {
            source: SourceId::new("brickowl"),
            label: "BrickOwl".into(),
            cents: 100,
        },
        SourceValue {
            source: SourceId::new("bricklink"),
            label: "BrickLink".into(),
            cents: 100,
        },
    ];
    assert_eq!(mean_cents(&three), Some(100));

    // No figures is None, never 0: "unknown" is not "worthless".
    assert_eq!(mean_cents(&[]), None);
}

/// Two sources disagreeing is information: the aggregate keeps both figures
/// and reports their mean, rather than silently taking the first.
#[test]
fn a_quote_averages_every_source_it_absorbs() {
    let mut brickset = Quote {
        intro_cents: Some(39_999),
        ..Quote::default()
    };
    brickset.add("brickset", "Brickset", Some(35_900), Some(38_800));

    let mut brickowl = Quote::default();
    brickowl.add("brickowl", "BrickOwl", Some(45_183), Some(39_159));

    let mut combined = brickset.clone();
    combined.absorb(brickowl);

    assert_eq!(combined.sealed_cents, Some(40_542));
    assert_eq!(combined.opened_cents, Some(38_980));
    // The workings survive, so the UI can show where the mean came from.
    assert_eq!(combined.sealed_values.len(), 2);
    assert_eq!(
        combined.contributing_sources(),
        vec![SourceId::new("brickset"), SourceId::new("brickowl")]
    );
    // The introduction price is a fact, so the first source's is kept — a
    // later source must not be able to overwrite the shelf price.
    assert_eq!(combined.intro_cents, Some(39_999));
}

/// Listing counts add up across sources, because each one is counting its own
/// live lots. A source that states no count contributes nothing rather than
/// resetting the total.
#[test]
fn listing_counts_accumulate_across_sources() {
    let mut first = Quote {
        listings: Some(20),
        ..Quote::default()
    };
    first.add("brickowl", "BrickOwl", Some(45_183), None);

    let mut second = Quote::default();
    second.add("brickset", "Brickset", Some(35_900), None);

    let mut combined = first.clone();
    combined.absorb(second);
    assert_eq!(combined.listings, Some(20), "a silent source adds nothing");
}

#[test]
fn source_ids_serialise_as_transparent_dynamic_strings() {
    for id in ["brickset", "brickowl", "bricklink", "custom-source"] {
        let source = SourceId::new(id);
        assert_eq!(source.as_str(), id);
        // The serialised form must agree with `as_str()`, so the SPA and the
        // stored cache see the exact provider-supplied identity.
        assert_eq!(serde_json::to_string(&source).unwrap(), format!("\"{id}\""));
        let round_trip: SourceId = serde_json::from_str(&format!("\"{id}\"")).unwrap();
        assert_eq!(round_trip, source);
    }
}
