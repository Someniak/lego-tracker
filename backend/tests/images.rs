//! Image source URLs, key normalisation and colour table tests.
use lego_tracker::images::{
    COLOURS, Kind, Sources, colour_id, image_key, normalize_image_key, normalize_part_number,
};

#[test]
fn a_colour_name_resolves_in_the_ldraw_namespace_only() {
    assert_eq!(colour_id("Red"), Some("4"));
    assert_eq!(colour_id("red"), Some("4"));
    assert_eq!(colour_id("  Red  "), Some("4"));
    assert_eq!(colour_id("Light Bluish Gray"), Some("71"));
    assert_eq!(colour_id("Black"), Some("0"));
    assert_eq!(colour_id("White"), Some("15"));
}

#[test]
fn grey_and_gray_are_the_same_colour() {
    assert_eq!(
        colour_id("Light Bluish Grey"),
        colour_id("Light Bluish Gray")
    );
    assert_eq!(colour_id("light bluish grey"), Some("71"));
}

#[test]
fn an_unknown_colour_resolves_to_nothing_rather_than_a_guess() {
    assert_eq!(colour_id(""), None);
    assert_eq!(colour_id("   "), None);
    assert_eq!(colour_id("Not A Real Colour"), None);
}

#[test]
fn the_table_is_the_complete_colour_list() {
    assert_eq!(COLOURS.len(), 273);
    assert!(
        COLOURS.windows(2).all(|w| w[0].0 < w[1].0),
        "COLOURS must stay sorted for binary search"
    );
    let mut names: Vec<&str> = COLOURS.iter().map(|(n, _)| *n).collect();
    names.sort_unstable();
    let before = names.len();
    names.dedup();
    assert_eq!(names.len(), before, "duplicate colour name in COLOURS");
    assert!(
        COLOURS
            .iter()
            .all(|(_, id)| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
    );
}

#[test]
fn a_rare_colour_resolves_as_well_as_a_common_one() {
    assert_eq!(colour_id("Dark Turquoise"), Some("3"));
    assert_eq!(colour_id("Sand Blue"), Some("379"));
    assert_eq!(colour_id("Medium Lavender"), Some("30"));
    assert_eq!(colour_id("Vibrant Yellow"), Some("1062"));
    assert_eq!(colour_id("Reddish Orange"), Some("1136"));
}

#[test]
fn a_part_number_is_validated_before_it_reaches_a_url() {
    assert_eq!(normalize_part_number("3001").as_deref(), Some("3001"));
    assert_eq!(normalize_part_number("3062B").as_deref(), Some("3062b"));
    assert!(normalize_part_number("").is_none());
    assert!(normalize_part_number("../../etc/passwd").is_none());
    assert!(normalize_part_number("3001/x").is_none());
    assert!(normalize_part_number("3001?x=1").is_none());
    assert!(normalize_part_number(&"9".repeat(40)).is_none());
}

#[test]
fn part_urls_use_the_colour_name_and_never_bricklink_ids() {
    let urls = Sources::live().urls(Kind::Part, "3001:Red");
    assert_eq!(
        urls,
        vec![
            "https://cdn.rebrickable.com/media/parts/ldraw/4/3001.png",
            "https://cdn.rebrickable.com/media/parts/ldraw/9999/3001.png",
        ]
    );
    assert!(urls.iter().all(|u| !u.contains("bricklink")));
}

#[test]
fn an_unresolvable_colour_still_gets_the_neutral_render() {
    let urls = Sources::live().urls(Kind::Part, "3001:Sparkle");
    assert_eq!(
        urls,
        vec!["https://cdn.rebrickable.com/media/parts/ldraw/9999/3001.png"]
    );
}

#[test]
fn a_part_key_is_normalised_so_one_colour_is_one_cache_row() {
    let a = image_key(Kind::Part, "3062B:Red");
    let b = image_key(Kind::Part, " 3062b :RED ");
    assert_eq!(a, b);
    assert_eq!(a, "part:3062b:red");
    assert_ne!(a, image_key(Kind::Part, "3062b:blue"));
    assert_eq!(image_key(Kind::Set, "10305-1"), "set:10305-1");
}

#[test]
fn unknown_colours_share_one_cache_key() {
    assert_eq!(image_key(Kind::Part, "3001:Sparkle"), "part:3001:9999");
    assert_eq!(image_key(Kind::Part, "3001:Glitter"), "part:3001:9999");
    assert_eq!(
        image_key(Kind::Part, "3001:Light Bluish Grey"),
        image_key(Kind::Part, "3001:Light Bluish Gray")
    );
}

#[test]
fn invalid_image_keys_are_rejected_before_a_url() {
    assert_eq!(
        normalize_image_key(Kind::Set, " 10305 "),
        Some("10305-1".into())
    );
    assert_eq!(normalize_image_key(Kind::Set, "../etc"), None);
    assert_eq!(normalize_image_key(Kind::Part, "../../x:Red"), None);
    assert!(Sources::live().urls(Kind::Set, "../etc").is_empty());
    assert!(Sources::live().urls(Kind::Part, "../../x:Red").is_empty());
}
