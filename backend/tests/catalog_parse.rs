//! Public Brickset page parser tests.
use lego_tracker::integrations::brickset::public::{
    normalize_set_number, parse_eur_cents, parse_labelled_eur, parse_set_page,
};

#[test]
fn a_bare_number_gains_the_variant_suffix() {
    assert_eq!(normalize_set_number("10305").as_deref(), Some("10305-1"));
    assert_eq!(normalize_set_number(" 10305 ").as_deref(), Some("10305-1"));
    assert_eq!(normalize_set_number("375-2").as_deref(), Some("375-2"));
    assert_eq!(normalize_set_number("3062").as_deref(), Some("3062-1"));
}

#[test]
fn junk_set_numbers_are_refused_before_a_request() {
    assert!(normalize_set_number("").is_none());
    assert!(normalize_set_number("   ").is_none());
    assert!(normalize_set_number("../../etc/passwd").is_none());
    assert!(normalize_set_number("10305/../x").is_none());
    assert!(normalize_set_number("10305?x=1").is_none());
    assert!(normalize_set_number(&"9".repeat(40)).is_none());
}

#[test]
fn euro_amounts_become_integer_cents() {
    assert_eq!(parse_eur_cents("£344.99, $399.99, €399.99"), Some(39_999));
    assert_eq!(parse_eur_cents("€49.99"), Some(4_999));
    assert_eq!(parse_eur_cents("€1,092"), Some(109_200));
    assert_eq!(parse_eur_cents("€362"), Some(36_200));
    assert_eq!(parse_eur_cents("€9.5"), Some(950));
    assert_eq!(parse_eur_cents("£344.99, $399.99"), None);
    assert_eq!(parse_eur_cents(""), None);
    assert_eq!(parse_eur_cents("€"), None);
}

#[test]
fn current_value_reads_new_and_used_separately() {
    let cv = "New: ~€362 Used: ~€387";
    assert_eq!(parse_labelled_eur(cv, "New"), Some(36_200));
    assert_eq!(parse_labelled_eur(cv, "Used"), Some(38_700));
    assert_eq!(
        parse_labelled_eur("New: ~€1,092 Used: ~€500", "New"),
        Some(109_200)
    );
    assert_eq!(parse_labelled_eur("", "New"), None);
}

fn fixture() -> String {
    r#"
    <dl class="setinfo">
        <dt>Number</dt><dd>10305-1</dd>
        <dt>Name</dt><dd>Lion Knights' Castle</dd>
        <dt>Theme</dt><dd><a href='/sets/theme-Icons'>Icons</a></dd>
        <dt>Theme group</dt><dd>Model making</dd>
        <dt>Subtheme</dt><dd>Castle System</dd>
        <dt>Year released</dt><dd>2022</dd>
        <dt>Pieces</dt><dd><a class='plain' href='/inventories/10305-1'>4514</a></dd>
        <dt>Minifigs</dt><dd><a class='plain' href='/minifigs/in-10305-1'>22</a>, 19 unique to this set</dd>
        <dt>RRP</dt><dd>£344.99, $399.99, €399.99</dd>
        <dt>Current value</dt><dd>
            New: <a class='plain' href='#'>~€362</a><br />
            Used: <a class='plain' href='#'>~€387</a>
        </dd>
        <dt>Price per piece</dt><dd>7.6p, 8.9c, 8.9c</dd>
    </dl>
    <img src="https://images.brickset.com/sets/images/10305-1.jpg" />
    "#
    .to_string()
}

#[test]
fn a_set_page_parses_into_every_field() {
    let page = parse_set_page("10305-1", &fixture()).expect("should parse");
    assert_eq!(page.name, "Lion Knights' Castle");
    assert_eq!(page.theme, "Icons");
    assert_eq!(page.theme_group, "Model making");
    assert_eq!(page.subtheme, "Castle System");
    assert_eq!(page.year_released, Some(2022));
    assert_eq!(page.piece_count, Some(4514));
    assert_eq!(page.minifig_count, Some(22));
    assert_eq!(page.retail_price_cents, Some(39_999));
    assert_eq!(page.value_new_cents, Some(36_200));
    assert_eq!(page.value_used_cents, Some(38_700));
    assert!(!page.retail_is_estimate);
    assert_eq!(
        page.image_url.as_deref(),
        Some("https://images.brickset.com/sets/images/10305-1.jpg")
    );
}

#[test]
fn an_inflated_rrp_is_flagged_not_hidden() {
    let html = fixture().replace(
        "<dd>£344.99, $399.99, €399.99</dd>",
        "<dd>(inflated) £735, $850, €850</dd>",
    );
    let page = parse_set_page("10305-1", &html).expect("should parse");
    assert!(page.retail_is_estimate);
    assert_eq!(page.retail_price_cents, Some(85_000));
}

#[test]
fn an_inflated_rrp_heading_is_used_only_as_an_estimate() {
    let html = fixture().replace(
        "<dt>RRP</dt><dd>£344.99, $399.99, €399.99</dd>",
        "<dt>RRP (inflated)</dt><dd>£735, $850, €850</dd>",
    );
    let page = parse_set_page("10305-1", &html).expect("should parse");
    assert!(page.retail_is_estimate);
    assert_eq!(page.retail_price_cents, Some(85_000));
}

#[test]
fn a_set_without_a_price_reports_none_not_zero() {
    let html = fixture()
        .replace("<dd>£344.99, $399.99, €399.99</dd>", "<dd></dd>")
        .replace("New: <a class='plain' href='#'>~€362</a>", "")
        .replace("Used: <a class='plain' href='#'>~€387</a>", "");
    let page = parse_set_page("10305-1", &html).expect("should parse");
    assert_eq!(page.retail_price_cents, None);
    assert_eq!(page.value_new_cents, None);
    assert_eq!(page.value_used_cents, None);
    assert_eq!(page.piece_count, Some(4514));
}

#[test]
fn a_page_with_no_set_details_is_an_error_not_an_empty_set() {
    let err = parse_set_page("10305-1", "<html><body>Not found</body></html>").unwrap_err();
    assert_eq!(err.code(), "catalog_bad_response");
}

#[test]
fn an_unknown_number_is_not_found_not_a_parse_failure() {
    let html = "<html><body><p>Sorry, we don't have a set with that number in our database.</p></body></html>";
    let err = parse_set_page("99999-1", html).unwrap_err();
    assert_eq!(err.code(), "set_not_found");
    assert_eq!(err.status(), axum::http::StatusCode::NOT_FOUND);
    assert!(err.message().contains("not in the catalog"));
}

#[test]
fn html_entities_in_a_name_are_decoded() {
    let html = fixture().replace("Lion Knights' Castle", "Brick &amp; Mortar");
    let page = parse_set_page("10305-1", &html).expect("should parse");
    assert_eq!(page.name, "Brick & Mortar");
}
