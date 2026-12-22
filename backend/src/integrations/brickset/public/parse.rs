//! Public Brickset set-page parser.
use std::collections::BTreeMap;

use crate::error::{ApiResult, ServiceError};
use crate::integrations::model::SetPage;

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

    let (rrp, rrp_is_estimate) = if let Some(value) = fields.get("RRP") {
        (value.clone(), value.to_ascii_lowercase().contains("inflated"))
    } else if let Some(value) = fields.get("RRP (inflated)") {
        (value.clone(), true)
    } else {
        (String::new(), false)
    };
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
        retail_is_estimate: rrp_is_estimate,
        image_url: find_image_url(html, number),
    })
}

/// Read the details block as `<dt>` → `<dd>` pairs.
///
/// `setdefault` semantics: the first occurrence of a key wins, because the
/// details list is the authoritative block and later matches are navigation.
pub(super) fn detail_pairs(html: &str) -> BTreeMap<String, String> {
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
pub(super) fn strip_tags(fragment: &str) -> String {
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
pub(super) fn decode_entities(s: &str) -> String {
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

pub(super) fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Leading integer of a field like "4514" or "22, 19 unique to this set".
pub(super) fn parse_int(value: Option<&String>) -> Option<i64> {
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
pub fn parse_eur_cents(text: &str) -> Option<i64> {
    let idx = text.find('€')?;
    cents_from(&text[idx + '€'.len_utf8()..])
}

/// Parse a "New: ~€362" / "Used: ~€387" pair.
pub fn parse_labelled_eur(text: &str, label: &str) -> Option<i64> {
    let lower = text.to_ascii_lowercase();
    let at = lower.find(&label.to_ascii_lowercase())?;
    let rest = &text[at..];
    let euro = rest.find('€')?;
    cents_from(&rest[euro + '€'.len_utf8()..])
}

/// Read a decimal amount like "362", "1,092", "344.99" as integer cents.
pub(super) fn cents_from(after_euro: &str) -> Option<i64> {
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
pub(super) fn find_image_url(html: &str, number: &str) -> Option<String> {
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
