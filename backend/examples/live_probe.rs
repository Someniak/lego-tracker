//! Live probe against a BrickLink-compatible endpoint.
//!
//! Not part of `cargo test`: it needs the network. Two uses:
//!
//!   * against the real API with real credentials, to confirm a set comes back;
//!   * against a fake server (`BRICKLINK_BASE_URL`), to prove the whole path
//!     without spending a rate-limited request.
//!
//! ```text
//! BRICKLINK_CONSUMER_KEY=... BRICKLINK_CONSUMER_SECRET=... \
//! BRICKLINK_TOKEN_VALUE=...  BRICKLINK_TOKEN_SECRET=... \
//! cargo run --example live_probe -- 10305
//! ```
use lego_tracker::integrations::bricklink::keyed::BrickLink;

#[tokio::main]
async fn main() {
    let number = std::env::args().nth(1).unwrap_or_else(|| "10305".into());
    let client = BrickLink::from_env();
    println!("configured: {}", client.is_configured());

    // Migrations, so the cache table the client writes to exists.
    let pool = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();

    // First call populates the cache, second reads it back: printing both makes
    // the cache visible rather than assumed.
    for pass in ["live", "cached"] {
        match client.fetch_set(&pool, &number, pass == "live").await {
            Ok(info) => {
                println!("[{pass}] OK {} — {}", info.set_number, info.name);
                println!(
                    "        pieces={} minifigs={} lines={} category={} from_cache={}",
                    info.piece_count,
                    info.minifig_count,
                    info.distinct_parts,
                    info.category_name,
                    info.from_cache
                );
                for p in info.subsets.iter().take(5) {
                    println!("        {} x {} {}", p.quantity, p.item_name, p.color_name);
                }
            }
            Err(e) => println!("[{pass}] ERR [{}] {}", e.code(), e.message()),
        }
    }
}
