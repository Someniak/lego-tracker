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
            .set("User-Agent", crate::catalog::BROWSER_UA)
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

    lines
        .filter_map(|line| parse_row(line, &columns))
        .find(|row| row.part_number == wanted)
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

/// Parse one CSV line, honouring double-quoted fields.
fn parse_row(line: &str, columns: &Columns) -> Option<PartRecord> {
    let fields = split_csv(line);
    Some(PartRecord {
        part_number: fields.get(columns.number)?.trim().to_string(),
        name: fields.get(columns.name)?.trim().to_string(),
        material: fields.get(columns.material).cloned().unwrap_or_default(),
    })
}

/// Split a CSV line into fields, honouring `"quoted, fields"` and `""` escapes.
fn split_csv(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '"' if quoted => {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                }
            }
            '"' if field.is_empty() => quoted = true,
            ',' if !quoted => out.push(std::mem::take(&mut field)),
            other => field.push(other),
        }
    }
    out.push(field);
    out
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

#[cfg(test)]
mod tests {
    use super::*;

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
        // A naive split(',') would shift every later column and report a
        // material of "628-2".
        let found = lookup(FIXTURE, "003383").expect("row present");
        assert_eq!(found.name, "Sticker Sheet for Sets 618-1, 628-2");
        assert_eq!(found.material, "Plastic");
    }

    #[test]
    fn the_lookup_is_case_sensitive_because_the_file_is() {
        // 3062b and 3062B are different ids in the catalog; folding case here
        // would answer with the wrong part.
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
    fn a_gzip_body_is_inflated() {
        // The published file is gzip served with no Content-Encoding, so this is
        // the only thing standing between the app and "not found" for every part.
        use flate2::write::GzEncoder;
        use flate2::Compression;
        use std::io::Write;

        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(FIXTURE.as_bytes()).expect("write");
        let gz = encoder.finish().expect("finish");
        assert_eq!(&gz[..2], &[0x1f, 0x8b], "test data must really be gzip");

        let plain = inflate(gz).expect("inflate");
        assert_eq!(String::from_utf8(plain).expect("utf8"), FIXTURE);
    }

    #[test]
    fn a_plain_body_passes_through_inflate() {
        // If the CDN ever serves the file uncompressed, that is not corruption.
        let plain = inflate(FIXTURE.as_bytes().to_vec()).expect("pass through");
        assert_eq!(String::from_utf8(plain).expect("utf8"), FIXTURE);
    }
}
