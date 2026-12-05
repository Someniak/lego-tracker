//! Keyless set lookup: parse the public Brickset set page.
//!
//! Why not an API: BrickLink needs OAuth credentials behind a LEGO ID account,
//! and Rebrickable's docs themselves say their API is "severely overloaded" and
//! point you at CSV downloads. Brickset's **public set page** needs nothing — no
//! key, no account — and carries more pricing than BrickLink's Store API did:
//! RRP in three currencies plus a current New/Used market value.
//!
//! The page is well-structured: the details block is a `<dl>` of `<dt>`/`<dd>`
//! pairs, so this reads pairs rather than matching prose. That is the whole
//! reason this parser is maintainable — a regex over "RRP £344.99" would break
//! on the next layout tweak, but `RRP` → `£344.99, $399.99, €399.99` is a
//! contract the site has kept for years.
//!
//! Two rules this module enforces:
//!
//! * **Never invent a number.** A missing field is `None`, not `0`. A set with
//!   no RRP must not report a price of €0.00.
//! * **Money is integer cents**, like everywhere else. Parsing "€344.99" here is
//!   the one place a string becomes cents.
use std::collections::BTreeMap;

use crate::error::{ApiResult, ServiceError};

/// Brickset's public set page. No key, no auth, no query parameters.
const BASE_URL: &str = "https://brickset.com/sets";

/// The `User-Agent` every outbound fetch uses.
///
/// A browser-ish UA is not deception: these sites serve 429 to the default
/// library UA far more readily than to a browser one, and every fetch here is
/// one GET per thing, ever (the result is cached permanently). One constant so
/// the three callers cannot drift apart.
pub const BROWSER_UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 \
                             (KHTML, like Gecko) Chrome/120.0 Safari/537.36";

/// Overridable so tests can serve a fixture instead of hitting the network.
const BASE_URL_ENV: &str = "CATALOG_BASE_URL";

/// Where set pages are read from.
///
/// A field rather than a global read at request time: `cargo test` runs tests in
/// parallel threads in one process, so a shared environment variable is a data
/// race that lets one test's fake server leak into another's client.
#[derive(Clone)]
pub struct Source {
    base_url: String,
}

impl Source {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
        }
    }

    /// The normal path: the real site, unless `CATALOG_BASE_URL` points elsewhere
    /// (local development against a saved page).
    pub fn from_env() -> Self {
        Self::new(std::env::var(BASE_URL_ENV).unwrap_or_else(|_| BASE_URL.to_string()))
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Fetch and parse one set page.
    pub fn fetch_set_page(&self, set_number: &str) -> ApiResult<SetPage> {
        let number = normalize_set_number(set_number).ok_or_else(|| {
            ServiceError::bad_request(
                "invalid_set_number",
                "A set number is letters and digits, like 10305.",
            )
        })?;

        let url = format!("{}/{number}", self.base_url);
        let body = ureq::get(&url)
            .set("User-Agent", BROWSER_UA)
            .set("Accept", "text/html,application/xhtml+xml")
            .set("Accept-Language", "en-GB,en;q=0.9")
            .timeout(std::time::Duration::from_secs(20))
            .call()
            .map_err(|err| match err {
                ureq::Error::Status(404, _) => ServiceError::not_found(
                    "set_not_found",
                    "That set number is not in the catalog.",
                ),
                // 429 is the one failure a collector can act on, and the advice
                // is "wait", not "type it in by hand".
                ureq::Error::Status(429, _) => {
                    tracing::warn!(%number, "catalog rate-limited the request");
                    ServiceError::domain(
                        "catalog_rate_limited",
                        "The catalog is rate-limiting lookups. Try again in a minute.",
                        axum::http::StatusCode::TOO_MANY_REQUESTS,
                    )
                }
                ureq::Error::Status(code, _) => {
                    tracing::warn!(status = code, %number, "catalog page rejected the request");
                    ServiceError::domain(
                        "catalog_unavailable",
                        "The catalog could not be reached; enter the details by hand.",
                        axum::http::StatusCode::BAD_GATEWAY,
                    )
                }
                other => {
                    tracing::warn!(error = %other, %number, "catalog unreachable");
                    ServiceError::domain(
                        "catalog_unreachable",
                        "The catalog could not be reached; enter the details by hand.",
                        axum::http::StatusCode::BAD_GATEWAY,
                    )
                }
            })?
            .into_string()
            .map_err(|err| {
                tracing::warn!(error = %err, "catalog page was not readable text");
                ServiceError::domain(
                    "catalog_bad_response",
                    "The catalog returned an unreadable page.",
                    axum::http::StatusCode::BAD_GATEWAY,
                )
            })?;

        parse_set_page(&number, &body)
    }
}

/// A set as the public page describes it.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SetPage {
    /// Normalised to Brickset's `10305-1` form.
    pub set_number: String,
    pub name: String,
    pub theme: String,
    /// Brickset's coarser grouping ("Model making"), useful when `theme` is thin.
    pub theme_group: String,
    pub subtheme: String,
    pub year_released: Option<i64>,
    pub piece_count: Option<i64>,
    pub minifig_count: Option<i64>,
    /// Retail price at launch, in cents. `None` when the set has no RRP (promos,
    /// gift-with-purchase, and some regional exclusives have none).
    pub retail_price_cents: Option<i64>,
    /// The currency the retail price is in. Brickset lists GBP/USD/EUR; we keep
    /// EUR because the app formats money as EUR.
    pub retail_currency: String,
    /// Current market value, new, in cents.
    pub value_new_cents: Option<i64>,
    /// Current market value, used, in cents.
    pub value_used_cents: Option<i64>,
    /// True when Brickset flags the RRP as "(inflated)" — a retired set whose
    /// "RRP" is an aftermarket estimate rather than a shelf price. Worth
    /// surfacing, because it is not what you paid at the till.
    pub retail_is_estimate: bool,
    /// The image URL the page advertises, so the caller does not have to guess
    /// the CDN pattern. Present only when the page has one.
    pub image_url: Option<String>,
}

/// Normalise user input to Brickset's numbering.
///
/// Brickset identifies a set as `10305-1`; the trailing `-1` is the variant
/// (re-release, regional packaging). A collector types `10305`. Both image CDNs
/// return 404 for the bare form, so this is not cosmetic — it is what makes the
/// lookup work at all.
///
/// `375-2` is left alone: an explicit variant is honoured, not overwritten.
pub fn normalize_set_number(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 32 {
        return None;
    }
    // Reject anything that cannot be a set number before it reaches a URL. The
    // set number is user input and ends up in a path.
    let ok = trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !ok {
        return None;
    }
    if trimmed.contains('-') {
        Some(trimmed.to_string())
    } else {
        Some(format!("{trimmed}-1"))
    }
}

/// Fetch and parse one set page, against the real site.
pub fn fetch_set_page(set_number: &str) -> ApiResult<SetPage> {
    Source::from_env().fetch_set_page(set_number)
}

/// Parse a set page. Split out from the fetch so it can be tested against a
/// fixture with no network.
pub fn parse_set_page(number: &str, html: &str) -> ApiResult<SetPage> {
    // An unknown set number is served as a 200 with a friendly apology rather
    // than a 404, so this has to be recognised explicitly — otherwise it reads
    // as "the page did not parse", which is the wrong advice entirely.
    if html.contains("we don't have a set with that number")
        || html.contains("we don&#39;t have a set with that number")
    {
        return Err(ServiceError::not_found(
            "set_not_found",
            "That set number is not in the catalog.",
        ));
    }

    let fields = detail_pairs(html);

    // No name means this is not a set page at all — a captcha, a rate-limit
    // interstitial, or a layout change. Answering a half-empty set would be
    // worse than failing.
    let name = fields.get("Name").cloned().unwrap_or_default();
    if name.is_empty() {
        return Err(ServiceError::domain(
            "catalog_bad_response",
            "The catalog page did not look like a set. Try again later.",
            axum::http::StatusCode::BAD_GATEWAY,
        ));
    }

    let rrp = fields.get("RRP").cloned().unwrap_or_default();
    let value = fields.get("Current value").cloned().unwrap_or_default();

    Ok(SetPage {
        set_number: number.to_string(),
        name,
        theme: fields.get("Theme").cloned().unwrap_or_default(),
        theme_group: fields.get("Theme group").cloned().unwrap_or_default(),
        subtheme: fields.get("Subtheme").cloned().unwrap_or_default(),
        year_released: parse_int(fields.get("Year released")),
        piece_count: parse_int(fields.get("Pieces")),
        // "22, 19 unique to this set" — only the leading number matters.
        minifig_count: parse_int(fields.get("Minifigs")),
        retail_price_cents: parse_eur_cents(&rrp),
        retail_currency: "EUR".to_string(),
        value_new_cents: parse_labelled_eur(&value, "New"),
        value_used_cents: parse_labelled_eur(&value, "Used"),
        retail_is_estimate: rrp.to_ascii_lowercase().contains("inflated"),
        image_url: find_image_url(html, number),
    })
}

/// Read the details block as `<dt>` → `<dd>` pairs.
///
/// `setdefault` semantics: the first occurrence of a key wins, because the
/// details list is the authoritative block and later matches are navigation.
fn detail_pairs(html: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let lower = html.to_ascii_lowercase();
    let mut cursor = 0usize;

    while let Some(dt_at) = lower[cursor..].find("<dt>") {
        let dt_start = cursor + dt_at + 4;
        let Some(dt_end_rel) = lower[dt_start..].find("</dt>") else {
            break;
        };
        let dt_end = dt_start + dt_end_rel;

        // The value is the next <dd>...</dd> after this </dt>.
        let Some(dd_open_rel) = lower[dt_end..].find("<dd>") else {
            break;
        };
        let dd_start = dt_end + dd_open_rel + 4;
        let Some(dd_end_rel) = lower[dd_start..].find("</dd>") else {
            break;
        };
        let dd_end = dd_start + dd_end_rel;

        let key = collapse(&strip_tags(&html[dt_start..dt_end]));
        let value = collapse(&strip_tags(&html[dd_start..dd_end]));
        if !key.is_empty() {
            out.entry(key).or_insert(value);
        }
        cursor = dd_end;
    }
    out
}

/// Drop tags, keeping their text. Good enough for these values: they contain
/// links (`<a class='plain'>4514</a>`) and `<br>` separators, nothing nested.
fn strip_tags(fragment: &str) -> String {
    let mut out = String::with_capacity(fragment.len());
    let mut depth = 0usize;
    for ch in fragment.chars() {
        match ch {
            '<' => depth += 1,
            '>' => depth = depth.saturating_sub(1),
            c if depth == 0 => out.push(c),
            _ => {}
        }
    }
    decode_entities(&out)
}

/// The entities these values actually contain, plus numeric references.
///
/// `&amp;` matters — a set name with "&" would otherwise be stored as "&amp;".
/// Numeric references matter because the euro sign is often encoded as `&euro;`
/// or `&#8364;`, and a price that fails to decode reads as "no price".
fn decode_entities(s: &str) -> String {
    let named = s
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&euro;", "€")
        .replace("&pound;", "£")
        .replace("&dollar;", "$");

    // `&#8364;` / `&#x20AC;` — decode the numeric forms too, since the euro sign
    // appears both ways across the site's templates.
    let mut out = String::with_capacity(named.len());
    let mut rest = named.as_str();
    while let Some(at) = rest.find("&#") {
        out.push_str(&rest[..at]);
        let tail = &rest[at + 2..];
        let Some(end) = tail.find(';') else {
            out.push_str(&rest[at..]);
            return out;
        };
        let body = &tail[..end];
        let code = if let Some(hex) = body.strip_prefix('x').or_else(|| body.strip_prefix('X')) {
            u32::from_str_radix(hex, 16).ok()
        } else {
            body.parse::<u32>().ok()
        };
        match code.and_then(char::from_u32) {
            Some(ch) => out.push(ch),
            // An unparseable reference is kept verbatim rather than dropped.
            None => out.push_str(&rest[at..at + 2 + end + 1]),
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Leading integer of a field like "4514" or "22, 19 unique to this set".
fn parse_int(value: Option<&String>) -> Option<i64> {
    let raw = value?;
    let digits: String = raw
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse().ok()
    }
}

/// Pull the EUR amount out of "£344.99, $399.99, €399.99" and turn it into cents.
///
/// Returns `None` rather than `Some(0)` when there is no euro figure: a set with
/// no RRP must not read as free.
fn parse_eur_cents(text: &str) -> Option<i64> {
    let idx = text.find('€')?;
    cents_from(&text[idx + '€'.len_utf8()..])
}

/// Parse a "New: ~€362" / "Used: ~€387" pair.
fn parse_labelled_eur(text: &str, label: &str) -> Option<i64> {
    let lower = text.to_ascii_lowercase();
    let at = lower.find(&label.to_ascii_lowercase())?;
    let rest = &text[at..];
    let euro = rest.find('€')?;
    cents_from(&rest[euro + '€'.len_utf8()..])
}

/// Read a decimal amount like "362", "1,092", "344.99" as integer cents.
fn cents_from(after_euro: &str) -> Option<i64> {
    let trimmed = after_euro.trim_start();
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
            // Thousands separators, as in "~€1,092".
            ',' | ' ' | '\u{a0}' if !seen_dot => {}
            '.' if !seen_dot => seen_dot = true,
            _ => break,
        }
    }

    if whole.is_empty() {
        return None;
    }
    let euros: i64 = whole.parse().ok()?;
    // Only two decimal places are meaningful; "9" means 90 cents, not 9.
    let cents: i64 = match frac.len() {
        0 => 0,
        1 => frac.parse::<i64>().ok()? * 10,
        _ => frac[..2].parse().ok()?,
    };
    Some(euros * 100 + cents)
}

/// Find the set image the page advertises, preferring one that names this set.
fn find_image_url(html: &str, number: &str) -> Option<String> {
    let mut fallback = None;
    // Split on the host, so each chunk begins with the path after it. Only the
    // `/sets/` images are set pictures — the same host also serves flags and
    // avatars.
    for chunk in html.split("images.brickset.com/").skip(1) {
        let path: String = chunk
            .chars()
            .take_while(|c| !matches!(c, '"' | '\'' | ' ' | '>' | '<'))
            .collect();
        if !path.starts_with("sets/") {
            continue;
        }
        let url = format!("https://images.brickset.com/{path}");
        // The image that names this set is the one we want; anything else is a
        // "related sets" thumbnail, kept only as a last resort.
        if path.contains(number) {
            return Some(url);
        }
        fallback.get_or_insert(url);
    }
    fallback
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bare_number_gains_the_variant_suffix() {
        assert_eq!(normalize_set_number("10305").as_deref(), Some("10305-1"));
        assert_eq!(normalize_set_number(" 10305 ").as_deref(), Some("10305-1"));
        // An explicit variant is honoured, not rewritten.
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
        // One decimal place means tenths, not single cents.
        assert_eq!(parse_eur_cents("€9.5"), Some(950));
        // No euro figure at all: None, never zero.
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

    /// A real details block, trimmed. This is the contract the parser relies on.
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
        // The trailing "19 unique to this set" must not become part of the count.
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
    fn a_set_without_a_price_reports_none_not_zero() {
        let html = fixture()
            .replace("<dd>£344.99, $399.99, €399.99</dd>", "<dd></dd>")
            .replace("New: <a class='plain' href='#'>~€362</a>", "")
            .replace("Used: <a class='plain' href='#'>~€387</a>", "");
        let page = parse_set_page("10305-1", &html).expect("should parse");
        assert_eq!(page.retail_price_cents, None);
        assert_eq!(page.value_new_cents, None);
        assert_eq!(page.value_used_cents, None);
        // Everything else still lands.
        assert_eq!(page.piece_count, Some(4514));
    }

    #[test]
    fn a_page_with_no_set_details_is_an_error_not_an_empty_set() {
        let err = parse_set_page("10305-1", "<html><body>Not found</body></html>").unwrap_err();
        assert_eq!(err.code(), "catalog_bad_response");
    }

    /// The site answers an unknown number with a 200 and a friendly apology, so
    /// "no such set" must be recognised rather than misreported as a parse
    /// failure — the two need different advice.
    #[test]
    fn an_unknown_number_is_not_found_not_a_parse_failure() {
        let html = "<html><body><p>Sorry, we don't have a set with that number \
                    in our database.</p></body></html>";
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
}
