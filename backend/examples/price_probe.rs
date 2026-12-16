//! Live probe against the real price sources.
//!
//! Not part of `cargo test`: it needs the network. Two uses:
//!
//!   * confirm a source still answers, and that its markup still parses;
//!   * see each source's own figure behind the mean — which is how you find out
//!     that BrickLink has started server-rendering its price guide, or that a
//!     site has put up a bot wall that the app's client cannot get past.
//!
//! ```text
//! cargo run --example price_probe -- 10305
//! cargo run --example price_probe -- 10305 "Lion Knights' Castle"
//! ```
//!
//! The name matters: BrickOwl's URL is built from it, so a wrong name is a 404
//! that looks like a broken source.
use lego_tracker::integrations::{Registry, model::SourceValue};

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let number = args.next().unwrap_or_else(|| "10305".into());
    let name = args.next().unwrap_or_else(|| "Lion Knights' Castle".into());

    let registry = Registry::from_env();
    let sources = registry.prices();
    println!("set {number} — {name}");
    let brickset_base = std::env::var("CATALOG_BASE_URL")
        .unwrap_or_else(|_| "https://brickset.com/sets".to_string());
    println!("brickset: {brickset_base}\n");

    // The aggregate first: what the app would actually show, mean and provenance.
    match sources.quote(&number, &name) {
        Ok(quote) => {
            println!(
                "mean: sealed={:?} opened={:?} intro={:?} listings={:?}",
                quote.sealed_cents, quote.opened_cents, quote.intro_cents, quote.listings
            );
            println!("  sealed figures: {}", workings(&quote.sealed_values));
            println!("  opened figures: {}\n", workings(&quote.opened_values));
        }
        Err(err) => println!("mean: ERR [{}] {}\n", err.code(), err.message()),
    }

    // Then every source on its own, so each contribution to the mean is visible
    // rather than inferred from the total. Identities come from discovery, not
    // from a fixed list.
    let price_sources: Vec<(&str, &str)> = sources
        .providers()
        .iter()
        .filter(|provider| provider.configured() && provider.supports_prices())
        .map(|provider| (provider.id(), provider.label()))
        .collect();
    for (id, label) in price_sources {
        match sources.ask_one(id, &number, &name) {
            Ok(quote) => {
                println!(
                    "{label}: sealed={:?} opened={:?} intro={:?} estimate={} listings={:?} market={}",
                    quote.sealed_cents,
                    quote.opened_cents,
                    quote.intro_cents,
                    quote.intro_is_estimate,
                    quote.listings,
                    quote.has_market()
                );
            }
            Err(err) => println!("{label}: ERR [{}] {}", err.code(), err.message()),
        }
    }
}

/// The individual figures behind a mean, for printing.
fn workings(values: &[SourceValue]) -> String {
    if values.is_empty() {
        return "none".to_string();
    }
    values
        .iter()
        .map(|v| format!("{}={}", v.label_text(), v.cents))
        .collect::<Vec<_>>()
        .join(" ")
}
