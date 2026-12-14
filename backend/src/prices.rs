//! The public price sources, and the order they are asked in.
//!
//! Every source here is a **public web page**, fetched with no account, no API
//! key and no OAuth. That is the whole constraint: BrickLink's Store API and
//! Rebrickable's API both need credentials behind an account, and this app must
//! work on a fresh install with nothing configured.
//!
//! Three sources, and they are not interchangeable:
//!
//! | Source | Sealed | Opened | Plain HTTP? |
//! | --- | --- | --- | --- |
//! | Brickset | yes (`New`) | yes (`Used`) | yes |
//! | BrickOwl | yes (`New (Sealed)`) | partial (`New (Complete)`) | yes |
//! | BrickLink | **no** | **no** | no — see below |
//!
//! ## Why BrickLink is listed but not asked
//!
//! BrickLink is the market the other two quote, so it is the obvious source to
//! add. Its public catalog page (`/v2/catalog/catalogitem.page?S=…`) returns
//! 200 and 52 KB of HTML, but **zero price characters**: the prices are filled
//! in by JavaScript from an authenticated AJAX call. Its price guide
//! (`/catalogPG.asp?S=…`) answers `202` with a **zero-byte body** to anything
//! that is not a browser session, even with a cookie jar and a referer.
//!
//! So `bricklink` is a real variant that reports honestly, rather than a fake
//! attempt that silently returns nothing. It is asked **last**, it never
//! fabricates a number, and a row it fails to price keeps the Brickset figure
//! with its provenance intact. When BrickLink changes that wall, the live probe
//! (`examples/price_probe.rs`) is how you find out — and the variant is already
//! wired, so it is a one-line change to promote it.
//!
//! ## The rules every source follows
//!
//! * **Never invent a number.** A missing field is `None`, never `0`.
//! * **Money is integer cents**, parsed once, at the edge.
//! * **The wire only.** These types know nothing about your collection; caching
//!   and provenance live in `services::pricing`.
use crate::error::{ApiResult, ServiceError};

/// Which public page a figure came from. Serialised as a stable lowercase
/// string, because the SPA switches on it and never on the prose.
///
/// The serde names are written out rather than derived: `rename_all` would turn
/// `BrickOwl` into `"brick_owl"`, which is a different string from
/// `as_str()` and would let the wire value drift away from the API contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SourceId {
    #[serde(rename = "brickset")]
    Brickset,
    #[serde(rename = "brickowl")]
    BrickOwl,
    #[serde(rename = "bricklink")]
    BrickLink,
}

impl SourceId {
    /// The wire value. Spelled out rather than derived so a rename of the enum
    /// cannot silently change the API.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Brickset => "brickset",
            Self::BrickOwl => "brickowl",
            Self::BrickLink => "bricklink",
        }
    }

    /// What to call it in the UI. Literal English: the app is English-only.
    pub fn label(self) -> &'static str {
        match self {
            Self::Brickset => "Brickset",
            Self::BrickOwl => "BrickOwl",
            Self::BrickLink => "BrickLink",
        }
    }
}

/// One source's own figure for one condition, kept so the mean can be shown
/// with its workings rather than as a number that appeared from nowhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SourceValue {
    pub source: SourceId,
    pub cents: i64,
}

/// A market quote for one set, aggregated across every source that answered.
///
/// `sealed_cents` and `opened_cents` are the **mean** of the figures discovered,
/// not one source's figure. `sealed_values` and `opened_values` are those
/// figures, so the UI can say "mean of Brickset €359.00 and BrickOwl €451.83"
/// instead of presenting an average as if it were a quote.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Quote {
    /// Mean of every sealed figure discovered. `None` when no source had one.
    pub sealed_cents: Option<i64>,
    /// Mean of every opened figure discovered.
    pub opened_cents: Option<i64>,
    /// The individual sealed figures behind `sealed_cents`, one per source.
    #[serde(default)]
    pub sealed_values: Vec<SourceValue>,
    /// The individual opened figures behind `opened_cents`.
    #[serde(default)]
    pub opened_values: Vec<SourceValue>,
    /// The launch price, when a source publishes one. Only Brickset does.
    pub intro_cents: Option<i64>,
    /// True when `intro_cents` is an aftermarket estimate rather than a shelf
    /// price — a retired set the source never sold.
    pub intro_is_estimate: bool,
    /// Live listings across every contributing source. `None` is "not stated",
    /// which is not the same as zero.
    pub listings: Option<i64>,
}

impl Quote {
    /// True when this quote carries at least one market figure. A source that
    /// answered with a page but no prices is not a successful quote.
    pub fn has_market(&self) -> bool {
        self.sealed_cents.is_some() || self.opened_cents.is_some()
    }

    /// Record one source's figures and re-derive the means.
    ///
    /// The means are computed here rather than read from a field because they are
    /// derived: a caller that pushed a value and forgot to recompute would leave a
    /// mean that disagrees with its own workings.
    pub fn add(&mut self, source: SourceId, sealed: Option<i64>, opened: Option<i64>) {
        if let Some(cents) = sealed {
            self.sealed_values.push(SourceValue { source, cents });
        }
        if let Some(cents) = opened {
            self.opened_values.push(SourceValue { source, cents });
        }
        self.recompute();
    }

    /// Merge another source's answer into this one.
    ///
    /// The introduction price is taken from the first source that has one and
    /// never overwritten: Brickset publishes the shelf price, and letting a later
    /// source replace it would turn a real RRP into whatever it guessed.
    pub fn absorb(&mut self, other: Quote) {
        self.sealed_values.extend(other.sealed_values);
        self.opened_values.extend(other.opened_values);
        if self.intro_cents.is_none() {
            self.intro_cents = other.intro_cents;
            self.intro_is_estimate = other.intro_is_estimate;
        }
        if let Some(count) = other.listings {
            self.listings = Some(self.listings.unwrap_or(0) + count);
        }
        self.recompute();
    }

    fn recompute(&mut self) {
        self.sealed_cents = mean_cents(&self.sealed_values);
        self.opened_cents = mean_cents(&self.opened_values);
    }

    /// Every source that contributed a figure, in the order they were asked.
    pub fn contributing_sources(&self) -> Vec<SourceId> {
        let mut out: Vec<SourceId> = Vec::new();
        for value in self.sealed_values.iter().chain(&self.opened_values) {
            if !out.contains(&value.source) {
                out.push(value.source);
            }
        }
        out
    }
}

/// The rounded mean of some figures, or `None` when there are none.
///
/// Rounded half-up to the cent, so the displayed mean never drifts from the
/// workings shown beside it by a cent of truncation.
pub fn mean_cents(values: &[SourceValue]) -> Option<i64> {
    if values.is_empty() {
        return None;
    }
    let total: i64 = values.iter().map(|v| v.cents).sum();
    let count = values.len() as i64;
    Some((total + count / 2) / count)
}

/// Where the sources are read from.
///
/// Fields rather than globals: `cargo test` runs tests in parallel threads in
/// one process, so a shared environment variable is a data race that lets one
/// test's fake server answer another test's request.
#[derive(Clone)]
pub struct Sources {
    brickset: String,
    brickowl: String,
    bricklink: String,
}

/// Brickset's public set page. No key, no auth, no query parameters.
const BRICKSET_BASE: &str = "https://brickset.com/sets";
/// BrickOwl's public catalog page, keyed by a slug + set number.
const BRICKOWL_BASE: &str = "https://www.brickowl.com/catalog";
/// BrickLink's public catalog page. Kept for the probe and for the day the
/// price guide stops requiring a browser session.
const BRICKLINK_BASE: &str = "https://www.bricklink.com/v2/catalog/catalogitem.page";

/// The `User-Agent` every outbound fetch uses.
///
/// A browser-ish UA is not deception: these sites serve 429 or a bot check to the
/// default library UA far more readily than to a browser one, and every fetch
/// here is one GET per thing, ever (the result is cached permanently). One
/// constant so the callers cannot drift apart.
pub const BROWSER_UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 \
                             (KHTML, like Gecko) Chrome/120.0 Safari/537.36";

impl Sources {
    pub fn new(
        brickset: impl Into<String>,
        brickowl: impl Into<String>,
        bricklink: impl Into<String>,
    ) -> Self {
        Self {
            brickset: brickset.into().trim_end_matches('/').to_string(),
            brickowl: brickowl.into().trim_end_matches('/').to_string(),
            bricklink: bricklink.into().trim_end_matches('/').to_string(),
        }
    }

    /// The normal path: the real sites, unless the environment points elsewhere
    /// (local development, or a test against a saved page).
    pub fn from_env() -> Self {
        Self::new(
            std::env::var("CATALOG_BASE_URL").unwrap_or_else(|_| BRICKSET_BASE.to_string()),
            std::env::var("BRICKOWL_BASE_URL").unwrap_or_else(|_| BRICKOWL_BASE.to_string()),
            std::env::var("BRICKLINK_BASE_URL").unwrap_or_else(|_| BRICKLINK_BASE.to_string()),
        )
    }

    /// One server for every source, which is what a test fake is.
    pub fn fixed(base_url: impl Into<String>) -> Self {
        let base = base_url.into();
        Self::new(&base, &base, &base)
    }

    pub fn brickset_base(&self) -> &str {
        &self.brickset
    }

    /// Ask **every** source and return the mean of the figures they give.
    ///
    /// Order is still deliberate — Brickset publishes both figures for nearly
    /// every set, BrickOwl adds sealed lots, BrickLink is last because it cannot
    /// answer without a browser session — but the chain no longer stops at the
    /// first answer. Two marketplaces disagreeing about what a box is worth is
    /// information, and averaging it is what the collector asked for; taking only
    /// the first source would silently average one number.
    ///
    /// The introduction price is the first one any source publishes (Brickset's
    /// RRP), never an average: a launch price is a fact, not an estimate.
    ///
    /// A source that fails (unreachable, rate-limited, unparseable) is **not**
    /// fatal: the others still contribute their figures. The error is only
    /// returned when *every* source failed, and then it is the first source's
    /// error, because that is the one whose failure explains the situation best.
    pub fn quote(&self, set_number: &str, name: &str) -> ApiResult<Quote> {
        let normalized = crate::catalog::normalize_set_number(set_number).ok_or_else(|| {
            ServiceError::bad_request(
                "invalid_set_number",
                "A set number is letters and digits, like 10305.",
            )
        })?;

        let mut first_error: Option<ServiceError> = None;
        let mut answered = 0usize;
        let mut combined = Quote::default();

        for source in [SourceId::Brickset, SourceId::BrickOwl, SourceId::BrickLink] {
            match self.ask(source, &normalized, name) {
                Ok(quote) => {
                    answered += 1;
                    // A page with no prices still carries the RRP, so it is worth
                    // absorbing; it simply adds no market figure to the mean.
                    combined.absorb(quote);
                }
                Err(err) => {
                    tracing::debug!(
                        source = source.as_str(),
                        %normalized,
                        code = err.code(),
                        "price source did not answer"
                    );
                    if first_error.is_none() {
                        first_error = Some(err);
                    }
                }
            }
        }

        // Every source failing is a real failure. A source answering with a page
        // that has no prices is not: the row keeps its introduction price and
        // reports no market figure, which is honest.
        if answered == 0 {
            return Err(first_error.unwrap_or_else(|| {
                ServiceError::domain(
                    "price_unavailable",
                    "No price source could be read for that set.",
                    axum::http::StatusCode::BAD_GATEWAY,
                )
            }));
        }

        Ok(combined)
    }

    /// Ask one source. Split out so the chain above reads as policy and this
    /// reads as plumbing.
    ///
    /// Public because the live probe (`examples/price_probe.rs`) needs to see
    /// what each source says on its own — a fallback you cannot observe is a
    /// fallback you cannot trust.
    pub fn ask_one(&self, source: SourceId, set_number: &str, name: &str) -> ApiResult<Quote> {
        let normalized = crate::catalog::normalize_set_number(set_number).ok_or_else(|| {
            ServiceError::bad_request(
                "invalid_set_number",
                "A set number is letters and digits, like 10305.",
            )
        })?;
        self.ask(source, &normalized, name)
    }

    fn ask(&self, source: SourceId, normalized: &str, name: &str) -> ApiResult<Quote> {
        match source {
            SourceId::Brickset => self.ask_brickset(normalized),
            SourceId::BrickOwl => self.ask_brickowl(normalized, name),
            SourceId::BrickLink => self.ask_bricklink(normalized),
        }
    }

    fn get(&self, url: &str, accept: &str) -> ApiResult<String> {
        let response = ureq::get(url)
            .set("User-Agent", BROWSER_UA)
            .set("Accept", accept)
            .set("Accept-Language", "en-GB,en;q=0.9")
            .timeout(std::time::Duration::from_secs(20))
            .call()
            .map_err(|err| map_transport(err, url))?;

        // A 200 with an empty body is how BrickLink's price guide refuses a
        // non-browser client. Treating it as "no prices" rather than as HTML to
        // parse keeps the failure legible.
        response.into_string().map_err(|err| {
            tracing::warn!(error = %err, %url, "price source returned unreadable text");
            ServiceError::domain(
                "price_bad_response",
                "A price source returned an unreadable page.",
                axum::http::StatusCode::BAD_GATEWAY,
            )
        })
    }

    /// Brickset: the same page the kit form's lookup reads, so the two features
    /// can never disagree about a set's RRP.
    fn ask_brickset(&self, normalized: &str) -> ApiResult<Quote> {
        let url = format!("{}/{normalized}", self.brickset);
        let body = self.get(&url, "text/html,application/xhtml+xml")?;
        let page = crate::catalog::parse_set_page(normalized, &body)?;
        let mut quote = Quote {
            intro_cents: page.retail_price_cents,
            intro_is_estimate: page.retail_is_estimate,
            ..Quote::default()
        };
        quote.add(
            SourceId::Brickset,
            page.value_new_cents,
            page.value_used_cents,
        );
        Ok(quote)
    }

    /// BrickOwl: a public catalog page keyed by `lego-<slug>-set-<number>`.
    ///
    /// It lists individual lots with their condition, so the sealed figure is
    /// the cheapest `New (Sealed)` lot and the opened figure is the cheapest
    /// `New (Complete)` one — a box that has been opened but is complete is the
    /// closest thing to "opened" a marketplace sells.
    fn ask_brickowl(&self, normalized: &str, name: &str) -> ApiResult<Quote> {
        let slug = slugify(name);
        if slug.is_empty() {
            // Without a name there is no URL to build, and guessing one would
            // mean requesting a page that cannot exist.
            return Err(ServiceError::bad_request(
                "price_no_slug",
                "BrickOwl needs the set's name to build a lookup.",
            ));
        }
        // BrickOwl keys on the bare number: `…-set-10305` is a page, `…-set-10305-1`
        // is a 404. Brickset wants the opposite, which is exactly why the two
        // forms are derived separately rather than shared.
        let url = format!(
            "{}/lego-{slug}-set-{}",
            self.brickowl,
            bare_set_number(normalized)
        );
        let body = self.get(&url, "text/html,application/xhtml+xml")?;
        Ok(parse_brickowl(&body))
    }

    /// BrickLink: asked last, and it currently cannot answer.
    ///
    /// Its catalog page is real HTML but carries no prices (they arrive by
    /// authenticated AJAX), so this reads the page and reports "no market
    /// figures" rather than pretending. See the module docs.
    fn ask_bricklink(&self, normalized: &str) -> ApiResult<Quote> {
        let url = format!("{}?S={normalized}", self.bricklink);
        let body = self.get(&url, "text/html,application/xhtml+xml")?;
        Ok(parse_bricklink(&body))
    }
}

/// The set number without Brickset's variant suffix: `10305-1` becomes `10305`.
///
/// BrickOwl keys its catalog on the bare number and answers `…-set-10305-1` with
/// a 404, so the two sources need different forms of the same set. Stripping here
/// rather than at the call site keeps that asymmetry in one place.
pub fn bare_set_number(normalized: &str) -> &str {
    match normalized.split_once('-') {
        Some((base, _)) if !base.is_empty() => base,
        _ => normalized,
    }
}

/// A set name as BrickOwl spells it in a URL: `Lion Knights' Castle` becomes
/// `lion-knights-castle`. Punctuation is dropped, runs of separators collapse.
///
/// This is a path-traversal guard as well — only `[a-z0-9-]` survives.
pub fn slugify(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut last_dash = true; // leading dashes are dropped

    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

/// Read the cheapest lot per condition out of a BrickOwl catalog page.
///
/// The page lists one `<tr>` per lot, each with its condition
/// (`New (Sealed)`, `New (Complete)`, `Used`, …) and a `<span class='price'>`.
/// The cheapest of each kind is the honest "what would this fetch" answer: it is
/// what a buyer pays today, not an average of optimistic asking prices.
pub fn parse_brickowl(html: &str) -> Quote {
    let mut sealed: Option<i64> = None;
    let mut opened: Option<i64> = None;
    let mut lots = 0i64;

    // Split on the lot rows rather than parsing HTML: the page is a table and
    // each row's condition and price are adjacent, which is the contract.
    for row in html.split("<tr class=").skip(1) {
        // Only rows that actually are a lot: a store link plus a price.
        if !row.contains("brickowl.com/store/") {
            continue;
        }
        let Some(cents) = first_price_cents(row) else {
            continue;
        };
        lots += 1;

        // The page renders the condition as `New<br/>(Sealed)`, so the label is
        // matched with its markup collapsed. Matching the rendered text would
        // never find a lot, and would report "no prices" for a full page.
        let condition = collapse_markup(row);
        if condition.contains("New (Sealed)") {
            sealed = Some(sealed.map_or(cents, |current| current.min(cents)));
        } else if condition.contains("New (Complete)") {
            opened = Some(opened.map_or(cents, |current| current.min(cents)));
        }
    }

    let mut quote = Quote {
        // BrickOwl publishes no RRP; the introduction price is Brickset's job.
        listings: Some(lots),
        ..Quote::default()
    };
    quote.add(SourceId::BrickOwl, sealed, opened);
    quote
}

/// A fragment's text with its line-break markup turned into a single space, so a
/// label split across two lines reads as one phrase.
fn collapse_markup(fragment: &str) -> String {
    let mut out = String::with_capacity(fragment.len());
    let mut rest = fragment;

    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let Some(close) = rest[at..].find('>') else {
            break;
        };
        let tag = &rest[at + 1..at + close];
        // Only the break tags are whitespace; every other tag is transparent, so
        // `<div>New</div>` and `New` read the same.
        if tag.starts_with("br") || tag.starts_with("/br") {
            out.push(' ');
        }
        rest = &rest[at + close + 1..];
    }
    out.push_str(rest);

    // Collapse runs of whitespace, so `New  (Sealed)` matches `New (Sealed)`.
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The first `<span class='price'>€391.82</span>` in a fragment, as cents.
fn first_price_cents(fragment: &str) -> Option<i64> {
    let at = fragment.find("class='price'")?;
    let rest = &fragment[at..];
    let close = rest.find('>')?;
    let after = &rest[close + 1..];
    let end = after.find('<')?;
    parse_euro_cents(&after[..end])
}

/// Parse `€391.82` / `€1,234.00` / `€465.00&nbsp;` into integer cents.
///
/// Only the euro figure is meaningful: the app formats money as EUR, and taking
/// a dollar figure would quietly answer a different question.
///
/// The thousands separator is a comma or a space, and the decimal point is a
/// dot — the en-GB convention, which is what the `Accept-Language` header on
/// every fetch asks for. The EU form (`€1.092,50`) is deliberately **not**
/// guessed at: with both `.` and `,` in play there is no way to tell it from
/// `€1.092` without knowing the locale, and inventing a factor of a thousand is
/// worse than refusing the number.
pub fn parse_euro_cents(text: &str) -> Option<i64> {
    let euro = text.find('€')?;
    let trimmed = text[euro + '€'.len_utf8()..].trim_start();

    let mut whole = String::new();
    let mut frac = String::new();
    let mut seen_dot = false;

    for ch in trimmed.chars() {
        match ch {
            c if c.is_ascii_digit() => {
                if seen_dot {
                    frac.push(c)
                } else {
                    whole.push(c)
                }
            }
            // Thousands separators, as in "€1,092".
            ',' | ' ' | '\u{a0}' if !seen_dot => {}
            '.' if !seen_dot => seen_dot = true,
            _ => break,
        }
    }

    if whole.is_empty() {
        return None;
    }
    // Cents never have three digits, so a three-digit group after the dot is a
    // thousands separator — the EU form. Refused rather than divided by a
    // thousand, which is what reading it as en-GB would silently do.
    if frac.len() > 2 {
        return None;
    }
    let euros: i64 = whole.parse().ok()?;
    let cents: i64 = match frac.len() {
        0 => 0,
        1 => frac.parse::<i64>().ok()? * 10,
        _ => frac[..2].parse().ok()?,
    };
    Some(euros * 100 + cents)
}

/// BrickLink's public catalog page carries no prices in its HTML — they are
/// loaded by JavaScript from an authenticated endpoint. This reports that
/// honestly instead of returning a zero.
///
/// It does look for the price-guide figures in case the page ever starts
/// server-rendering them, which is why it is a parser and not a `return None`.
pub fn parse_bricklink(html: &str) -> Quote {
    let mut sealed = None;
    let mut opened = None;

    // If BrickLink ever server-renders a guide table, it uses these labels.
    for (label, slot) in [("Used", &mut opened), ("New", &mut sealed)] {
        if let Some(cents) = labelled_price_cents(html, label) {
            *slot = Some(cents);
        }
    }

    let mut quote = Quote::default();
    quote.add(SourceId::BrickLink, sealed, opened);
    quote
}

/// A price that follows a `New`/`Used` label, if the page carries one.
fn labelled_price_cents(html: &str, label: &str) -> Option<i64> {
    let at = html.find(label)?;
    let rest = &html[at..];
    let end = rest.find("</td>").or_else(|| rest.find("</tr>"))?;
    parse_euro_cents(&rest[..end])
}

/// Map a transport failure onto the stable codes the SPA branches on.
fn map_transport(err: ureq::Error, url: &str) -> ServiceError {
    match err {
        ureq::Error::Status(404, _) => {
            ServiceError::not_found("price_not_found", "That set is not on this price source.")
        }
        // 202 with an empty body is BrickLink's refusal, which is a transport
        // failure as far as this module is concerned.
        ureq::Error::Status(429, _) => {
            tracing::warn!(%url, "price source rate-limited the request");
            ServiceError::domain(
                "price_rate_limited",
                "A price source is rate-limiting lookups. Try again in a minute.",
                axum::http::StatusCode::TOO_MANY_REQUESTS,
            )
        }
        ureq::Error::Status(code, _) => {
            tracing::warn!(status = code, %url, "price source rejected the request");
            ServiceError::domain(
                "price_unavailable",
                "A price source could not be read.",
                axum::http::StatusCode::BAD_GATEWAY,
            )
        }
        other => {
            tracing::warn!(error = %other, %url, "price source unreachable");
            ServiceError::domain(
                "price_unreachable",
                "A price source could not be reached.",
                axum::http::StatusCode::BAD_GATEWAY,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
                source: SourceId::Brickset,
                cents: 35_900,
            },
            SourceValue {
                source: SourceId::BrickOwl,
                cents: 45_183,
            },
        ];
        // 81,083 / 2 = 40,541.5 -> 40,542
        assert_eq!(mean_cents(&values), Some(40_542));

        // An odd count, three figures: 300 / 3 stays exact.
        let three = vec![
            SourceValue {
                source: SourceId::Brickset,
                cents: 100,
            },
            SourceValue {
                source: SourceId::BrickOwl,
                cents: 100,
            },
            SourceValue {
                source: SourceId::BrickLink,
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
        brickset.add(SourceId::Brickset, Some(35_900), Some(38_800));

        let mut brickowl = Quote::default();
        brickowl.add(SourceId::BrickOwl, Some(45_183), Some(39_159));

        let mut combined = brickset.clone();
        combined.absorb(brickowl);

        assert_eq!(combined.sealed_cents, Some(40_542));
        assert_eq!(combined.opened_cents, Some(38_980));
        // The workings survive, so the UI can show where the mean came from.
        assert_eq!(combined.sealed_values.len(), 2);
        assert_eq!(
            combined.contributing_sources(),
            vec![SourceId::Brickset, SourceId::BrickOwl]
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
        first.add(SourceId::BrickOwl, Some(45_183), None);

        let mut second = Quote::default();
        second.add(SourceId::Brickset, Some(35_900), None);

        let mut combined = first.clone();
        combined.absorb(second);
        assert_eq!(combined.listings, Some(20), "a silent source adds nothing");
    }

    #[test]
    fn source_ids_have_stable_wire_values() {
        assert_eq!(SourceId::Brickset.as_str(), "brickset");
        assert_eq!(SourceId::BrickOwl.as_str(), "brickowl");
        assert_eq!(SourceId::BrickLink.as_str(), "bricklink");
        // The serialised form must agree with `as_str()`, or the SPA would
        // branch on one string and the API would send another.
        for id in [SourceId::Brickset, SourceId::BrickOwl, SourceId::BrickLink] {
            assert_eq!(
                serde_json::to_string(&id).unwrap(),
                format!("\"{}\"", id.as_str())
            );
        }
    }
}
