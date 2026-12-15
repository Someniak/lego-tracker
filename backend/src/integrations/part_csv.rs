//! Keyless part lookup: name, category and material from Rebrickable's public
//! parts list.
//!
//! The parts screen asks a collector to type "Brick 2x4" and a category. Both
//! are facts a catalog knows, and the part number is already on the row, so this
//! is the one field the app can fill for them.
//!
//! **Fetched, not vendored.** Rebrickable publishes the parts list as a 1 MB CSV
//! (65,057 rows), but their API docs say to review the Terms for
//! "restrictions/allowed use of the API and the data it provides", and that page
//! is not machine-readable from here. Reading the file over HTTP when a collector
//! needs it is an ordinary use of a public source; copying the whole table into
//! this repository would be redistribution, which is a different claim to make.
//! So: fetch once, keep the answer forever, ship no data.
//!
//! **Two caches, both permanent** (see `services::partcatalog`): the CSV body is
//! stored once, and each resolved part is stored by number — misses included, so
//! an obscure number is not re-scanned on every keystroke. After the first
//! lookup the app answers part names with no network at all.
//!
//! The body is parsed as CSV rather than split on commas: real rows are
//! `003383,"Sticker Sheet for Sets 618-1, 628-2",58,Plastic`, and a naive split
//! silently shifts every later column.
use crate::error::{ApiResult, ServiceError};
use std::borrow::Cow;
use std::io::Read;

/// Rebrickable's public parts list. Keyless: no account, no API key.
const BASE_URL: &str = "https://cdn.rebrickable.com/media/downloads/parts.csv.gz";

/// Overridable so tests can serve a fixture instead of hitting the network.
const BASE_URL_ENV: &str = "PARTS_CSV_BASE_URL";

/// One row of Rebrickable's parts list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartRecord {
    /// The part number exactly as the catalog writes it.
    pub part_number: String,
    pub name: String,
    pub material: String,
}

/// Where the parts list is read from.
///
/// A field rather than a global read at request time, for the same reason as
/// `catalog::Source`: `cargo test` runs tests in parallel threads in one process,
/// so a shared environment variable lets one test's fake server leak into
/// another's client.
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

    /// The normal path: the real CDN, unless `PARTS_CSV_BASE_URL` points
    /// elsewhere (local development against a saved file).
    pub fn from_env() -> Self {
        Self::new(std::env::var(BASE_URL_ENV).unwrap_or_else(|_| BASE_URL.to_string()))
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Download and decompress the parts list once. Blocking; always called on
    /// `spawn_blocking`.
    ///
    /// The published file is gzip (`.csv.gz`) and the CDN serves it as
    /// `application/octet-stream` with **no** `Content-Encoding`, so nothing
    /// decompresses it for us: `into_string()` would hand back 1 MB of compressed
    /// bytes as if it were UTF-8, and every lookup would then answer "not found".
    /// So the gzip magic is checked and inflated here explicitly.
    ///
    /// The inflated body is ~2 MB, which is fine to hold transiently — the caller
    /// stores it and never re-downloads. Nothing here streams a 13 MB inventory
    /// into memory, because the release build runs in a 2 GiB pod.
    pub fn download(&self) -> ApiResult<String> {
        let res = ureq::get(&self.base_url)
            .set("User-Agent", crate::integrations::brickset_page::BROWSER_UA)
            .set("Accept", "text/csv,application/gzip,*/*")
            .timeout(std::time::Duration::from_secs(60))
            .call()
            .map_err(map_transport)?;

        let mut raw = Vec::new();
        std::io::Read::read_to_end(&mut res.into_reader(), &mut raw).map_err(|err| {
            tracing::warn!(error = %err, "could not read the parts list");
            ServiceError::domain(
                "parts_catalog_bad_response",
                "The parts list could not be read.",
                axum::http::StatusCode::BAD_GATEWAY,
            )
        })?;

        let body = inflate(raw)?;
        String::from_utf8(body).map_err(|err| {
            tracing::warn!(error = %err, "the parts list was not UTF-8");
            ServiceError::domain(
                "parts_catalog_bad_response",
                "The parts list was not readable text.",
                axum::http::StatusCode::BAD_GATEWAY,
            )
        })
    }
}

/// Inflate a gzip body, or pass a plain body through.
///
/// Detecting on the magic bytes rather than the URL keeps this correct if the
/// CDN ever starts serving the file uncompressed — and if it does, that path is
/// not a silent corruption but a straight pass-through.
pub fn inflate(raw: Vec<u8>) -> ApiResult<Vec<u8>> {
    const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];
    if !raw.starts_with(&GZIP_MAGIC) {
        return Ok(raw);
    }

    let mut out = Vec::new();
    flate2::read::GzDecoder::new(raw.as_slice())
        .read_to_end(&mut out)
        .map_err(|err| {
            tracing::warn!(error = %err, "could not inflate the parts list");
            ServiceError::domain(
                "parts_catalog_bad_response",
                "The parts list could not be decompressed.",
                axum::http::StatusCode::BAD_GATEWAY,
            )
        })?;
    Ok(out)
}

fn map_transport(err: ureq::Error) -> ServiceError {
    match err {
        ureq::Error::Status(404, _) => ServiceError::domain(
            "parts_catalog_unavailable",
            "The parts list is not available.",
            axum::http::StatusCode::BAD_GATEWAY,
        ),
        ureq::Error::Status(429, _) => ServiceError::domain(
            "parts_catalog_rate_limited",
            "The parts list is rate-limited right now. Try again in a minute.",
            axum::http::StatusCode::TOO_MANY_REQUESTS,
        ),
        ureq::Error::Status(code, _) => {
            tracing::warn!(status = code, "parts list answered with an error");
            ServiceError::domain(
                "parts_catalog_unavailable",
                "The parts list is not available right now.",
                axum::http::StatusCode::BAD_GATEWAY,
            )
        }
        other => {
            tracing::warn!(error = %other, "could not reach the parts list");
            ServiceError::domain(
                "parts_catalog_unreachable",
                "Could not reach the parts list.",
                axum::http::StatusCode::BAD_GATEWAY,
            )
        }
    }
}

/// Find a part in the CSV body.
///
/// The file is `part_num,name,part_cat_id,part_material`. A linear scan is
/// deliberate: the body is already in memory, 65k lines is a few milliseconds,
/// and the per-part cache means each number is scanned at most once ever.
pub fn lookup(csv: &str, wanted: &str) -> Option<PartRecord> {
    let mut lines = csv.lines();
    let columns = Columns::from_header(lines.next().unwrap_or_default());

    lines.find_map(|line| {
        let (number, name, material) = row_fields(line, &columns);
        let number = number?;
        if number.trim() != wanted {
            return None;
        }
        Some(PartRecord {
            part_number: number.trim().to_string(),
            name: name?.trim().to_string(),
            material: material.map(Cow::into_owned).unwrap_or_default(),
        })
    })
}

/// Column positions, taken from the header rather than hard-coded, so a
/// reordered or extended CSV keeps working.
struct Columns {
    number: usize,
    name: usize,
    material: usize,
}

impl Columns {
    fn from_header(header: &str) -> Self {
        let fields: Vec<&str> = header.split(',').collect();
        let find = |want: &str, fallback: usize| {
            fields
                .iter()
                .position(|f| f.trim().eq_ignore_ascii_case(want))
                .unwrap_or(fallback)
        };
        Self {
            number: find("part_num", 0),
            name: find("name", 1),
            material: find("part_material", 3),
        }
    }
}

/// Not yet materialised fields for one CSV line, borrowed from the input.
type RowFields<'a> = (
    Option<Cow<'a, str>>,
    Option<Cow<'a, str>>,
    Option<Cow<'a, str>>,
);

/// Read only the three columns the lookup needs, without allocating per row
/// unless a quoted field actually contains an escaped quote.
fn row_fields<'a>(line: &'a str, columns: &Columns) -> RowFields<'a> {
    let mut fields = Fields::new(line);
    let max = columns.number.max(columns.name).max(columns.material);
    let mut number = None;
    let mut name = None;
    let mut material = None;

    for index in 0..=max {
        let Some(field) = fields.next() else {
            break;
        };
        if index == columns.number {
            number = Some(field);
        } else if index == columns.name {
            name = Some(field);
        } else if index == columns.material {
            material = Some(field);
        }
    }
    (number, name, material)
}

/// Streaming CSV field iterator: honours `"quoted, fields"` and `""` escapes,
/// borrowing unquoted and escape-free quoted fields straight from the line.
struct Fields<'a> {
    rest: &'a str,
    done: bool,
}

impl<'a> Fields<'a> {
    fn new(line: &'a str) -> Self {
        Self {
            rest: line,
            done: false,
        }
    }
}

impl<'a> Iterator for Fields<'a> {
    type Item = Cow<'a, str>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let input = self.rest;
        let Some(after_open) = input.strip_prefix('"') else {
            return Some(match input.find(',') {
                Some(pos) => {
                    self.rest = &input[pos + 1..];
                    Cow::Borrowed(&input[..pos])
                }
                None => {
                    self.rest = "";
                    self.done = true;
                    Cow::Borrowed(input)
                }
            });
        };

        let mut escaped: Option<String> = None;
        let mut segment_start = 0;
        let utf8 = after_open.as_bytes();
        let mut index = 0;
        while index < utf8.len() {
            if utf8[index] == b'"' {
                if utf8.get(index + 1) == Some(&b'"') {
                    let out =
                        escaped.get_or_insert_with(|| String::with_capacity(after_open.len()));
                    out.push_str(&after_open[segment_start..index]);
                    out.push('"');
                    index += 2;
                    segment_start = index;
                    continue;
                }
                let value = match escaped {
                    Some(mut out) => {
                        out.push_str(&after_open[segment_start..index]);
                        Cow::Owned(out)
                    }
                    None => Cow::Borrowed(&after_open[..index]),
                };
                let tail = &after_open[index + 1..];
                if let Some(rest) = tail.strip_prefix(',') {
                    self.rest = rest;
                } else {
                    self.rest = "";
                    self.done = true;
                }
                return Some(value);
            }
            index += 1;
        }

        // Unterminated quote: keep what is left as the final field.
        let value = match escaped {
            Some(mut out) => {
                out.push_str(&after_open[segment_start..]);
                Cow::Owned(out)
            }
            None => Cow::Borrowed(after_open),
        };
        self.rest = "";
        self.done = true;
        Some(value)
    }
}

/// Validate a part number before it is used in a lookup.
///
/// Same character rule as `images::normalize_part_number`, but deliberately not
/// shared: this one must **not** lowercase. Rebrickable writes `973c26h01pr0391`
/// and `3062b`, and the lookup key has to match the file byte for byte.
pub fn normalize_part_number(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return None;
    }
    let ok = trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    ok.then(|| trimmed.to_string())
}
