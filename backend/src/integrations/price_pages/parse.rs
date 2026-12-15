//! Public price-page parsers.
use super::{Quote, SourceId};
use crate::error::ServiceError;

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
pub fn collapse_markup(fragment: &str) -> String {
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
pub(super) fn first_price_cents(fragment: &str) -> Option<i64> {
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
pub(super) fn labelled_price_cents(html: &str, label: &str) -> Option<i64> {
    let at = html.find(label)?;
    let rest = &html[at..];
    let end = rest.find("</td>").or_else(|| rest.find("</tr>"))?;
    parse_euro_cents(&rest[..end])
}

/// Map a transport failure onto the stable codes the SPA branches on.
pub(crate) fn map_transport(err: ureq::Error, url: &str) -> ServiceError {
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
