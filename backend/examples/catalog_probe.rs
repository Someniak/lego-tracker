//! Live probe against the real catalog.
//!
//! Not part of `cargo test`: it needs the network. Two uses:
//!
//!   * confirm the keyless parser still matches the live markup;
//!   * see what the images actually are, and how big.
//!
//! ```text
//! cargo run --example catalog_probe -- 10305
//! cargo run --example catalog_probe -- 75192 10276 42115
//! ```
use lego_tracker::images;
use lego_tracker::integrations::brickset::public::BricksetPublic;

#[tokio::main]
async fn main() {
    let numbers: Vec<String> = {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if args.is_empty() {
            vec!["10305".to_string()]
        } else {
            args
        }
    };

    let source = BricksetPublic::from_env();
    println!("source: {}\n", source.base_url());

    for number in numbers {
        match source.fetch_set_page(&number) {
            Ok(page) => {
                println!("{} — {}", page.set_number, page.name);
                println!(
                    "  theme={} / {} / {}",
                    page.theme, page.theme_group, page.subtheme
                );
                println!(
                    "  year={:?} pieces={:?} minifigs={:?}",
                    page.year_released, page.piece_count, page.minifig_count
                );
                println!(
                    "  RRP={:?}c estimate={} new={:?}c used={:?}c",
                    page.retail_price_cents,
                    page.retail_is_estimate,
                    page.value_new_cents,
                    page.value_used_cents
                );
                println!("  image={:?}", page.image_url);
            }
            Err(err) => println!("{number}: ERR [{}] {}", err.code(), err.message()),
        }
        println!();
    }

    // Images, straight to the real CDNs.
    let pool = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    let sources = images::Sources::live();

    for key in ["10305-1", "75192-1"] {
        match images::fetch_and_store(&pool, &sources, images::Kind::Set, key).await {
            Ok(Some(img)) => println!(
                "set image {key}: {} bytes, {}",
                img.bytes.len(),
                img.content_type
            ),
            Ok(None) => println!("set image {key}: none found"),
            Err(err) => println!("set image {key}: ERR [{}] {}", err.code(), err.message()),
        }
    }
    // Part images, by colour *name*: only the LDraw namespace is used, because
    // BrickLink's colour ids are a different namespace (see `images::colour_id`).
    for key in [
        "3001:Red",
        "4073:Red",
        "99999:Red",
        "3062b:Light Bluish Gray",
    ] {
        match images::fetch_and_store(&pool, &sources, images::Kind::Part, key).await {
            Ok(Some(img)) => println!(
                "part image {key}: {} bytes, {}",
                img.bytes.len(),
                img.content_type
            ),
            Ok(None) => println!("part image {key}: none found"),
            Err(err) => println!("part image {key}: ERR [{}] {}", err.code(), err.message()),
        }
    }
    let (count, bytes) = images::stats(&pool).await.unwrap();
    println!("\ncached {count} images, {bytes} bytes");
}
