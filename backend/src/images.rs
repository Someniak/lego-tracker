//! Permanent image cache.
//!
//! Pictures are the one thing every catalog source gives away for free: all
//! three CDNs serve a set image from the set number alone, with no key and no
//! account. So we fetch each image exactly once and keep the **bytes** in
//! SQLite forever, rather than hotlinking a URL:
//!
//! * a CDN can withdraw or rename an image, and a collection maintained for
//!   years should not lose its pictures when that happens;
//! * the SPA then serves them from our own origin — no third-party request from
//!   the browser, and it works with no network;
//! * one request per image, ever, which is the polite way to use a free CDN.
//!
//! A **negative** result is cached too. Most obscure parts have no picture, and
//! re-asking on every page load would be slow and rude. `missing = 1` records
//! "we looked and there is nothing", which is different from "not looked yet".
use sqlx::SqlitePool;

use crate::error::{ApiResult, ServiceError};

/// A stored image, ready to serve.
pub struct StoredImage {
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// What an image key refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Set,
    Part,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Set => "set",
            Kind::Part => "part",
        }
    }
}

/// Where images are read from.
///
/// A struct rather than a global, for the same reason as `catalog::Source`:
/// `cargo test` runs tests in parallel threads in one process, so a shared
/// environment variable lets one test's fake server leak into another's client.
#[derive(Clone)]
pub struct Sources {
    /// Hosts to try, in order. Empty means the real CDNs.
    hosts: Vec<String>,
}

impl Sources {
    /// The real CDNs.
    pub fn live() -> Self {
        Self { hosts: Vec::new() }
    }

    /// A single host, for tests. Every candidate URL keeps its path and gets
    /// this host instead.
    pub fn fixed(base_url: impl Into<String>) -> Self {
        Self {
            hosts: vec![base_url.into().trim_end_matches('/').to_string()],
        }
    }

    /// `IMAGE_BASE_URL` when set (local development against saved files),
    /// otherwise the live CDNs.
    pub fn from_env() -> Self {
        match std::env::var(BASE_URL_ENV) {
            Ok(v) if !v.trim().is_empty() => Self::fixed(v),
            _ => Self::live(),
        }
    }

    /// Candidate URLs for a key, in order, rewritten onto the override host if
    /// one is configured.
    fn urls(&self, kind: Kind, key: &str) -> Vec<String> {
        let urls = match kind {
            // key is "10305-1"; BrickLink wants the number without the variant.
            Kind::Set => {
                let number = key.split('-').next().unwrap_or(key);
                vec![
                    format!("https://images.brickset.com/sets/images/{key}.jpg"),
                    format!("https://cdn.rebrickable.com/media/sets/{key}.jpg"),
                    format!("https://img.bricklink.com/ItemImage/SN/0/{number}-1.png"),
                ]
            }
            // key is "3001:Red" (part number : colour *name*).
            //
            // Only the LDraw CDN is asked, and only in the Rebrickable colour
            // namespace — see `colour_id` for why mixing it with BrickLink's
            // was a bug.
            Kind::Part => {
                let mut parts = key.splitn(2, ':');
                let number = match normalize_part_number(parts.next().unwrap_or(key)) {
                    Some(n) => n,
                    None => return Vec::new(),
                };
                let colour = parts.next().unwrap_or("");

                let mut urls = Vec::with_capacity(2);
                if let Some(id) = colour_id(colour) {
                    urls.push(format!(
                        "https://cdn.rebrickable.com/media/parts/ldraw/{id}/{number}.png"
                    ));
                }
                // Neutral render, for a colour we have no id for. It is the
                // shape without a colour claim, which is honest.
                urls.push(format!(
                    "https://cdn.rebrickable.com/media/parts/ldraw/{NO_COLOUR_ID}/{number}.png"
                ));
                urls
            }
        };

        if self.hosts.is_empty() {
            return urls;
        }
        let host = &self.hosts[0];
        urls.into_iter()
            .map(|url| {
                let path = url
                    .split_once("://")
                    .map(|(_, rest)| rest)
                    .and_then(|rest| rest.split_once('/'))
                    .map(|(_, path)| path)
                    .unwrap_or("");
                format!("{host}/{path}")
            })
            .collect()
    }
}

/// Overrides every CDN host when set, so local development can point at saved
/// files instead of the network.
const BASE_URL_ENV: &str = "IMAGE_BASE_URL";

/// Rebrickable's "[No Color/Any Color]" id: the part's shape rendered without a
/// colour claim. Used when the collector's colour is not one we can resolve.
const NO_COLOUR_ID: &str = "9999";

/// Resolve a colour **name** to a Rebrickable/LDraw colour id.
///
/// This exists because there are two colour-id namespaces and mixing them is a
/// silent, permanent data bug. BrickLink's `ItemImage/PN/<id>/` counts
/// `4 = Orange` and `11 = Black`; Rebrickable's LDraw CDN counts `4 = Red` and
/// `11 = Light Turquoise`. Asking BrickLink with a Rebrickable id therefore
/// returns a real image of the wrong colour — and since image bytes are cached
/// forever, that wrong image would be wrong for good.
///
/// So a colour *name* is the input, and only the LDraw namespace is used.
/// `None` means "we do not know this colour", which falls back to the neutral
/// render rather than to a guess.
///
/// The table below is the complete Rebrickable list, so a rare colour resolves
/// as well as a common one. Matching is case-insensitive, ignores surrounding
/// whitespace, and treats `grey` as `gray` — collectors write both, and a silent
/// miss on "Light Bluish Grey" would be a worse bug than a slightly loose match.
fn colour_id(name: &str) -> Option<&'static str> {
    // "grey" is the same colour as "gray", and collectors spell it both ways.
    let normalised = name.trim().to_ascii_lowercase().replace("grey", "gray");
    if normalised.is_empty() {
        return None;
    }
    COLOURS
        .iter()
        .find(|(colour, _)| *colour == normalised)
        .map(|(_, id)| *id)
}

/// `(lowercase name, Rebrickable colour id)` — the complete Rebrickable colour
/// list, sorted by name.
///
/// Rebrickable's colour ids are LDraw colour codes (`Rebrickable 4 = Red` is
/// `LDraw CODE 4 = Red`), which is why they can be used directly as the LDraw
/// CDN path. That is *not* true of BrickLink's ids — see `colour_id`.
///
/// This is data rather than a hand-picked shortlist because a collector typing
/// "Dark Turquoise" deserves the same picture as one typing "Red". It is not
/// fetched at runtime: a table in the binary cannot fail, cannot go stale
/// mid-request, and keeps image lookups keyless and offline.
const COLOURS: &[(&str, &str)] = &[
    ("aqua", "118"),
    ("black", "0"),
    ("blue", "1"),
    ("blue violet", "1147"),
    ("bright green", "10"),
    ("bright light blue", "212"),
    ("bright light orange", "191"),
    ("bright light yellow", "226"),
    ("bright pink", "29"),
    ("bright reddish orange", "1068"),
    ("brown", "6"),
    ("chrome antique brass", "60"),
    ("chrome black", "64"),
    ("chrome blue", "61"),
    ("chrome gold", "334"),
    ("chrome green", "62"),
    ("chrome pink", "63"),
    ("chrome red", "1144"),
    ("chrome silver", "383"),
    ("clikits pink", "1082"),
    ("clikits yellow", "1100"),
    ("copper", "134"),
    ("coral", "1050"),
    ("curry", "1066"),
    ("dark azure", "321"),
    ("dark blue", "272"),
    ("dark blue-violet", "23"),
    ("dark bluish gray", "72"),
    ("dark brown", "308"),
    ("dark gray", "8"),
    ("dark green", "288"),
    ("dark nougat", "1067"),
    ("dark olive green", "1142"),
    ("dark orange", "484"),
    ("dark pink", "5"),
    ("dark purple", "85"),
    ("dark red", "320"),
    ("dark tan", "28"),
    ("dark turquoise", "3"),
    ("duplo blue", "1074"),
    ("duplo dark purple", "1101"),
    ("duplo light green", "1079"),
    ("duplo lime", "1076"),
    ("duplo medium blue", "1075"),
    ("duplo medium green", "1078"),
    ("duplo pink", "1087"),
    ("duplo turquoise", "1090"),
    ("earth orange", "366"),
    ("fabuland brown", "450"),
    ("fabuland lime", "1077"),
    ("fabuland orange", "1012"),
    ("fabuland red", "1064"),
    ("flat dark gold", "178"),
    ("flat silver", "179"),
    ("glitter milky white", "1143"),
    ("glitter trans-bright green", "1096"),
    ("glitter trans-clear", "117"),
    ("glitter trans-dark pink", "114"),
    ("glitter trans-green", "1098"),
    ("glitter trans-light blue", "1003"),
    ("glitter trans-medium purple", "1097"),
    ("glitter trans-neon green", "1002"),
    ("glitter trans-orange", "1052"),
    ("glitter trans-pink", "1099"),
    ("glitter trans-purple", "129"),
    ("glow in dark opaque", "21"),
    ("glow in dark trans", "294"),
    ("glow in dark white", "1000"),
    ("green", "2"),
    ("ho aqua", "1104"),
    ("ho azure", "1105"),
    ("ho blue-gray", "1106"),
    ("ho cyan", "1107"),
    ("ho dark aqua", "1108"),
    ("ho dark blue", "1109"),
    ("ho dark gray", "1110"),
    ("ho dark green", "1111"),
    ("ho dark lime", "1112"),
    ("ho dark red", "1113"),
    ("ho dark sand green", "1114"),
    ("ho dark turquoise", "1115"),
    ("ho earth orange", "1116"),
    ("ho gold", "1117"),
    ("ho light aqua", "1118"),
    ("ho light brown", "1119"),
    ("ho light gold", "1120"),
    ("ho light tan", "1121"),
    ("ho light yellow", "1122"),
    ("ho medium blue", "1123"),
    ("ho medium red", "1124"),
    ("ho metallic blue", "1125"),
    ("ho metallic dark gray", "1126"),
    ("ho metallic green", "1127"),
    ("ho metallic sand blue", "1128"),
    ("ho olive green", "1129"),
    ("ho rose", "1130"),
    ("ho sand blue", "1131"),
    ("ho sand green", "1132"),
    ("ho tan", "1133"),
    ("ho titanium", "1134"),
    ("lavender", "31"),
    ("light aqua", "323"),
    ("light blue", "9"),
    ("light bluish gray", "71"),
    ("light brown", "86"),
    ("light gray", "7"),
    ("light green", "17"),
    ("light lilac", "1093"),
    ("light lime", "120"),
    ("light nougat", "78"),
    ("light orange", "125"),
    ("light pink", "77"),
    ("light purple", "69"),
    ("light salmon", "100"),
    ("light tan", "1080"),
    ("light turquoise", "11"),
    ("light violet", "20"),
    ("light yellow", "18"),
    ("lime", "27"),
    ("maersk blue", "313"),
    ("magenta", "26"),
    ("medium azure", "322"),
    ("medium blue", "73"),
    ("medium bluish violet", "112"),
    ("medium brown", "1088"),
    ("medium dark pink", "351"),
    ("medium green", "74"),
    ("medium lavender", "30"),
    ("medium lime", "115"),
    ("medium nougat", "84"),
    ("medium orange", "462"),
    ("medium violet", "1001"),
    ("metal", "1135"),
    ("metallic copper", "1092"),
    ("metallic gold", "82"),
    ("metallic green", "81"),
    ("metallic silver", "80"),
    ("milky white", "79"),
    ("modulex aqua green", "1032"),
    ("modulex black", "1018"),
    ("modulex brown", "1021"),
    ("modulex buff", "1022"),
    ("modulex charcoal gray", "1016"),
    ("modulex clear", "1039"),
    ("modulex foil dark blue", "1044"),
    ("modulex foil dark gray", "1040"),
    ("modulex foil dark green", "1042"),
    ("modulex foil light blue", "1045"),
    ("modulex foil light gray", "1041"),
    ("modulex foil light green", "1043"),
    ("modulex foil orange", "1049"),
    ("modulex foil red", "1047"),
    ("modulex foil violet", "1046"),
    ("modulex foil yellow", "1048"),
    ("modulex lemon", "1029"),
    ("modulex light bluish gray", "1014"),
    ("modulex light gray", "1015"),
    ("modulex light orange", "1026"),
    ("modulex light yellow", "1027"),
    ("modulex medium blue", "1035"),
    ("modulex ochre yellow", "1028"),
    ("modulex olive green", "1031"),
    ("modulex orange", "1025"),
    ("modulex pastel blue", "1036"),
    ("modulex pastel green", "1030"),
    ("modulex pink", "1038"),
    ("modulex pink red", "1024"),
    ("modulex red", "1023"),
    ("modulex teal blue", "1033"),
    ("modulex terracotta", "1020"),
    ("modulex tile blue", "1034"),
    ("modulex tile brown", "1019"),
    ("modulex tile gray", "1017"),
    ("modulex violet", "1037"),
    ("modulex white", "1013"),
    ("neon green", "1141"),
    ("neon orange", "1140"),
    ("nougat", "92"),
    ("ochre yellow", "1145"),
    ("olive green", "326"),
    ("opal trans-bright green", "1060"),
    ("opal trans-brown", "1056"),
    ("opal trans-clear", "1055"),
    ("opal trans-dark blue", "1061"),
    ("opal trans-dark pink", "1054"),
    ("opal trans-light blue", "1053"),
    ("opal trans-purple", "1059"),
    ("opal trans-yellow", "1139"),
    ("orange", "25"),
    ("pastel blue", "1051"),
    ("pearl black", "1073"),
    ("pearl blue", "1070"),
    ("pearl brown", "1072"),
    ("pearl copper", "1063"),
    ("pearl dark gray", "148"),
    ("pearl gold", "297"),
    ("pearl green", "1071"),
    ("pearl light gold", "142"),
    ("pearl light gray", "135"),
    ("pearl lime", "1086"),
    ("pearl red", "1069"),
    ("pearl sand blue", "137"),
    ("pearl titanium", "1103"),
    ("pearl very light gray", "150"),
    ("pearl white", "183"),
    ("pink", "13"),
    ("purple", "22"),
    ("red", "4"),
    ("reddish brown", "70"),
    ("reddish gold", "1065"),
    ("reddish lilac", "1007"),
    ("reddish orange", "1136"),
    ("royal blue", "89"),
    ("rust", "216"),
    ("rust orange", "1081"),
    ("salmon", "12"),
    ("sand blue", "379"),
    ("sand green", "378"),
    ("sand purple", "373"),
    ("sand red", "335"),
    ("sienna brown", "1137"),
    ("sky blue", "232"),
    ("speckle black-copper", "75"),
    ("speckle black-gold", "133"),
    ("speckle black-silver", "132"),
    ("speckle dbgray-silver", "76"),
    ("tan", "19"),
    ("trans-black", "1095"),
    ("trans-black ir lens", "32"),
    ("trans-bright green", "35"),
    ("trans-brown", "40"),
    ("trans-clear", "47"),
    ("trans-dark blue", "33"),
    ("trans-dark pink", "45"),
    ("trans-fire yellow", "1005"),
    ("trans-flame yellowish orange", "1004"),
    ("trans-green", "34"),
    ("trans-light blue", "41"),
    ("trans-light bright green", "1057"),
    ("trans-light green", "1058"),
    ("trans-light purple", "236"),
    ("trans-light royal blue", "1006"),
    ("trans-medium blue", "143"),
    ("trans-medium purple", "1094"),
    ("trans-neon green", "42"),
    ("trans-neon orange", "57"),
    ("trans-neon red", "1102"),
    ("trans-neon yellow", "54"),
    ("trans-orange", "182"),
    ("trans-pink", "230"),
    ("trans-purple", "52"),
    ("trans-red", "36"),
    ("trans-very lt blue", "43"),
    ("trans-yellow", "46"),
    ("two-tone copper", "1083"),
    ("two-tone gold", "1084"),
    ("two-tone silver", "1085"),
    ("umber brown", "1138"),
    ("very light bluish gray", "151"),
    ("very light gray", "503"),
    ("very light orange", "68"),
    ("vibrant yellow", "1062"),
    ("vintage blue", "1008"),
    ("vintage green", "1009"),
    ("vintage red", "1010"),
    ("vintage yellow", "1011"),
    ("violet", "110"),
    ("warm pink", "1146"),
    ("warm tan", "1089"),
    ("warm yellowish orange", "1091"),
    ("white", "15"),
    ("yellow", "14"),
    ("yellowish green", "158"),
];

/// Validate a part number before it reaches a URL path.
///
/// The part number is user input and is interpolated into a CDN path, so it is
/// restricted to the characters LDraw ids actually use. LDraw writes variants
/// with a lowercase suffix (`3062b`), and the CDN is case-sensitive — `3062B`
/// is a 404 — so the number is lowercased here rather than at every caller.
pub fn normalize_part_number(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 32 {
        return None;
    }
    let ok = trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if !ok {
        return None;
    }
    Some(trimmed.to_ascii_lowercase())
}

/// Build the cache key for an image.
///
/// The part key includes the colour *name*, not an id, so the key means the same
/// thing regardless of which CDN answered — and so a part image cannot be
/// confused with one fetched under a different colour namespace.
pub fn image_key(kind: Kind, key: &str) -> String {
    match kind {
        Kind::Set => format!("{}:{key}", kind.as_str()),
        Kind::Part => {
            let mut parts = key.splitn(2, ':');
            let number = normalize_part_number(parts.next().unwrap_or(key)).unwrap_or_default();
            let colour = parts.next().unwrap_or("").trim().to_ascii_lowercase();
            format!("{}:{number}:{colour}", kind.as_str())
        }
    }
}

/// Read a stored image. `Ok(None)` means we have never looked.
pub async fn read(
    pool: &SqlitePool,
    kind: Kind,
    key: &str,
) -> ApiResult<Option<Option<StoredImage>>> {
    let id = image_key(kind, key);
    let row: Option<(String, Vec<u8>, i64)> =
        sqlx::query_as("SELECT content_type, bytes, missing FROM images WHERE image_key = ?")
            .bind(&id)
            .fetch_optional(pool)
            .await?;

    Ok(row.map(|(content_type, bytes, missing)| {
        if missing == 1 {
            // Known to have no image. Distinct from "unknown".
            None
        } else {
            Some(StoredImage {
                content_type,
                bytes,
            })
        }
    }))
}

/// Fetch an image from the first CDN that has it, and store it permanently.
///
/// Returns `Ok(None)` when no source had the image — that negative is cached so
/// we do not ask again.
pub async fn fetch_and_store(
    pool: &SqlitePool,
    sources: &Sources,
    kind: Kind,
    key: &str,
) -> ApiResult<Option<StoredImage>> {
    let urls = sources.urls(kind, key);
    let id = image_key(kind, key);

    let found = tokio::task::spawn_blocking(move || {
        for url in urls {
            match ureq::get(&url)
                .set(
                    "User-Agent",
                    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 \
                     (KHTML, like Gecko) Chrome/120.0 Safari/537.36",
                )
                .timeout(std::time::Duration::from_secs(20))
                .call()
            {
                Ok(res) => {
                    let content_type = res
                        .header("Content-Type")
                        .unwrap_or("image/png")
                        .to_string();
                    // Guard against an HTML error page served with 200.
                    if !content_type.starts_with("image/") {
                        continue;
                    }
                    // `into_reader` is a `dyn Read`, so use `Read::read_to_end`
                    // rather than the `bytes()` extension method.
                    let mut bytes = Vec::new();
                    match std::io::Read::read_to_end(&mut res.into_reader(), &mut bytes) {
                        Ok(_) if !bytes.is_empty() => return Some((url, content_type, bytes)),
                        Ok(_) => continue,
                        Err(err) => {
                            tracing::warn!(%url, error = %err, "image read failed");
                            continue;
                        }
                    }
                }
                // 404 is the common case: that source has no picture for this
                // part. Move on to the next CDN.
                Err(ureq::Error::Status(404, _)) => continue,
                Err(err) => {
                    tracing::warn!(%url, error = %err, "image fetch failed");
                    continue;
                }
            }
        }
        None
    })
    .await
    .map_err(|err| {
        tracing::error!(error = %err, "image task panicked");
        ServiceError::Internal("The image lookup failed.".into())
    })?;

    match found {
        Some((url, content_type, bytes)) => {
            let size = bytes.len() as i64;
            sqlx::query(
                "INSERT INTO images (image_key, kind, source_url, content_type, bytes, byte_size, fetched_at, missing)
                 VALUES (?, ?, ?, ?, ?, ?, ?, 0)
                 ON CONFLICT (image_key) DO UPDATE SET
                     source_url = excluded.source_url,
                     content_type = excluded.content_type,
                     bytes = excluded.bytes,
                     byte_size = excluded.byte_size,
                     fetched_at = excluded.fetched_at,
                     missing = 0",
            )
            .bind(&id)
            .bind(kind.as_str())
            .bind(&url)
            .bind(&content_type)
            .bind(&bytes)
            .bind(size)
            .bind(chrono::Utc::now().to_rfc3339())
            .execute(pool)
            .await?;

            tracing::info!(key = %id, %url, size, "cached image");
            Ok(Some(StoredImage {
                content_type,
                bytes,
            }))
        }
        None => {
            // Remember the miss so we do not hammer three CDNs on every request.
            sqlx::query(
                "INSERT INTO images (image_key, kind, source_url, content_type, bytes, byte_size, fetched_at, missing)
                 VALUES (?, ?, '', '', X'', 0, ?, 1)
                 ON CONFLICT (image_key) DO NOTHING",
            )
            .bind(&id)
            .bind(kind.as_str())
            .bind(chrono::Utc::now().to_rfc3339())
            .execute(pool)
            .await?;
            tracing::debug!(key = %id, "no image found; recorded the miss");
            Ok(None)
        }
    }
}

/// Read through the cache: return the stored image, or fetch it once.
pub async fn get(
    pool: &SqlitePool,
    sources: &Sources,
    kind: Kind,
    key: &str,
) -> ApiResult<Option<StoredImage>> {
    if let Some(cached) = read(pool, kind, key).await? {
        return Ok(cached);
    }
    fetch_and_store(pool, sources, kind, key).await
}

/// How many images are cached, and how many bytes they take. For `/api/catalog/status`,
/// so the collector can see the cache growing.
pub async fn stats(pool: &SqlitePool) -> ApiResult<(i64, i64)> {
    let row: (i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM(byte_size), 0) FROM images WHERE missing = 0",
    )
    .fetch_one(pool)
    .await?;
    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_name_resolves_in_the_ldraw_namespace_only() {
        // The bug this pins: Rebrickable's 4 is Red, BrickLink's 4 is Orange.
        assert_eq!(colour_id("Red"), Some("4"));
        assert_eq!(colour_id("red"), Some("4"));
        assert_eq!(colour_id("  Red  "), Some("4"));
        assert_eq!(colour_id("Light Bluish Gray"), Some("71"));
        assert_eq!(colour_id("Black"), Some("0"));
        assert_eq!(colour_id("White"), Some("15"));
    }

    #[test]
    fn grey_and_gray_are_the_same_colour() {
        // Collectors spell it both ways, and a silent miss is worse than a hit.
        assert_eq!(
            colour_id("Light Bluish Grey"),
            colour_id("Light Bluish Gray")
        );
        assert_eq!(colour_id("light bluish grey"), Some("71"));
    }

    #[test]
    fn an_unknown_colour_resolves_to_nothing_rather_than_a_guess() {
        assert_eq!(colour_id(""), None);
        assert_eq!(colour_id("   "), None);
        assert_eq!(colour_id("Not A Real Colour"), None);
    }

    #[test]
    fn the_table_is_the_complete_colour_list() {
        // The source list has 273 usable colours; a shortlist here would silently
        // send rare colours to the neutral render.
        assert_eq!(COLOURS.len(), 273);
        // No duplicate names: a duplicate would mean one of them is unreachable
        // by name, which is a silent miss.
        let mut names: Vec<&str> = COLOURS.iter().map(|(n, _)| *n).collect();
        names.sort_unstable();
        let before = names.len();
        names.dedup();
        assert_eq!(names.len(), before, "duplicate colour name in COLOURS");
        // And every id must be numeric, since it is interpolated into a URL path.
        assert!(COLOURS
            .iter()
            .all(|(_, id)| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())));
    }

    #[test]
    fn a_rare_colour_resolves_as_well_as_a_common_one() {
        // These were outside the old hand-picked shortlist.
        assert_eq!(colour_id("Dark Turquoise"), Some("3"));
        assert_eq!(colour_id("Sand Blue"), Some("379"));
        assert_eq!(colour_id("Medium Lavender"), Some("30"));
        assert_eq!(colour_id("Vibrant Yellow"), Some("1062"));
        assert_eq!(colour_id("Reddish Orange"), Some("1136"));
    }

    #[test]
    fn a_part_number_is_validated_before_it_reaches_a_url() {
        assert_eq!(normalize_part_number("3001").as_deref(), Some("3001"));
        // LDraw ids are lowercase; the CDN 404s the uppercase form.
        assert_eq!(normalize_part_number("3062B").as_deref(), Some("3062b"));
        assert!(normalize_part_number("").is_none());
        assert!(normalize_part_number("../../etc/passwd").is_none());
        assert!(normalize_part_number("3001/x").is_none());
        assert!(normalize_part_number("3001?x=1").is_none());
        assert!(normalize_part_number(&"9".repeat(40)).is_none());
    }

    #[test]
    fn part_urls_use_the_colour_name_and_never_bricklink_ids() {
        let urls = Sources::live().urls(Kind::Part, "3001:Red");
        assert_eq!(
            urls,
            vec![
                "https://cdn.rebrickable.com/media/parts/ldraw/4/3001.png",
                "https://cdn.rebrickable.com/media/parts/ldraw/9999/3001.png",
            ]
        );
        // No BrickLink URL: its colour ids are a different namespace, and a
        // wrong image would be cached permanently.
        assert!(urls.iter().all(|u| !u.contains("bricklink")));
    }

    #[test]
    fn an_unresolvable_colour_still_gets_the_neutral_render() {
        let urls = Sources::live().urls(Kind::Part, "3001:Sparkle");
        assert_eq!(
            urls,
            vec!["https://cdn.rebrickable.com/media/parts/ldraw/9999/3001.png"]
        );
    }

    #[test]
    fn a_part_key_is_normalised_so_one_colour_is_one_cache_row() {
        // Same part, same colour, three spellings: one row, not three.
        let a = image_key(Kind::Part, "3062B:Red");
        let b = image_key(Kind::Part, " 3062b :RED ");
        assert_eq!(a, b);
        assert_eq!(a, "part:3062b:red");
        // A different colour is a different image, so a different row.
        assert_ne!(a, image_key(Kind::Part, "3062b:blue"));
        // And a set key is untouched by the part normalisation.
        assert_eq!(image_key(Kind::Set, "10305-1"), "set:10305-1");
    }
}
