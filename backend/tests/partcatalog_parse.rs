//! Rebrickable CSV parser tests.
use flate2::Compression;
use flate2::write::GzEncoder;
use lego_tracker::integrations::model::normalize_part_number;
use lego_tracker::integrations::rebrickable::public::parts::{inflate, lookup};
use std::io::Write;

const FIXTURE: &str = "part_num,name,part_cat_id,part_material\n\
003381,Sticker Sheet for Set 663-1,58,Plastic\n\
003383,\"Sticker Sheet for Sets 618-1, 628-2\",58,Plastic\n\
3001,Brick 2 x 4,11,Plastic\n\
3062b,Brick 1 x 1 Round with Hollow Stud,11,Plastic\n";

#[test]
fn a_part_is_found_by_its_exact_number() {
    let found = lookup(FIXTURE, "3001").expect("3001 is in the fixture");
    assert_eq!(found.name, "Brick 2 x 4");
    assert_eq!(found.material, "Plastic");
}

#[test]
fn a_comma_inside_a_quoted_name_does_not_split_the_row() {
    let found = lookup(FIXTURE, "003383").expect("row present");
    assert_eq!(found.name, "Sticker Sheet for Sets 618-1, 628-2");
    assert_eq!(found.material, "Plastic");
}

#[test]
fn the_lookup_is_case_sensitive_because_the_file_is() {
    assert!(lookup(FIXTURE, "3062b").is_some());
    assert!(lookup(FIXTURE, "3062B").is_none());
}

#[test]
fn an_unknown_part_is_none_rather_than_an_error() {
    assert!(lookup(FIXTURE, "99999").is_none());
}

#[test]
fn a_part_number_is_validated_before_it_is_used() {
    assert_eq!(normalize_part_number(" 3001 ").as_deref(), Some("3001"));
    assert_eq!(
        normalize_part_number("973c26h01pr0391").as_deref(),
        Some("973c26h01pr0391")
    );
    assert!(normalize_part_number("").is_none());
    assert!(normalize_part_number("3001/../x").is_none());
    assert!(normalize_part_number("3001?x=1").is_none());
    assert!(normalize_part_number(&"9".repeat(80)).is_none());
}

#[test]
fn columns_are_read_from_the_header_not_assumed() {
    let reordered = "name,part_num,part_material\nBrick 2 x 4,3001,Plastic\n";
    let found = lookup(reordered, "3001").expect("present");
    assert_eq!(found.name, "Brick 2 x 4");
    assert_eq!(found.material, "Plastic");
}

#[test]
fn escaped_quotes_in_a_field_are_unescaped() {
    let csv = "part_num,name,part_cat_id,part_material\n3001,\"Brick 2 x 4 \"\"Special\"\"\",11,Plastic\n";
    let found = lookup(csv, "3001").expect("present");
    assert_eq!(found.name, "Brick 2 x 4 \"Special\"");
    assert_eq!(found.material, "Plastic");
}

#[test]
fn a_gzip_body_is_inflated() {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(FIXTURE.as_bytes()).expect("write");
    let gz = encoder.finish().expect("finish");
    assert_eq!(&gz[..2], &[0x1f, 0x8b]);
    let plain = inflate(gz).expect("inflate");
    assert_eq!(String::from_utf8(plain).expect("utf8"), FIXTURE);
}

#[test]
fn a_plain_body_passes_through_inflate() {
    let plain = inflate(FIXTURE.as_bytes().to_vec()).expect("pass through");
    assert_eq!(String::from_utf8(plain).expect("utf8"), FIXTURE);
}
