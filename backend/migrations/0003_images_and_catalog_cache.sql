-- Set images, and the keyless catalog cache.
--
-- Images are stored as **bytes in the database**, not as a URL to hotlink.
-- Three reasons:
--
--   * a third-party CDN can withdraw or rename an image, and a collection you
--     have maintained for years should not lose its pictures when that happens;
--   * we only fetch each one once, so the CDN is barely touched;
--   * the SPA then serves them from our own origin, which is one less domain in
--     the privacy surface and works offline.
--
-- The same table holds part images (`kind = 'part'`), which are keyed by part
-- number and colour rather than by set number.

CREATE TABLE images (
    -- Identity of the image, e.g. 'set:10305-1', 'part:3001:4', 'part:3001:0'.
    image_key   TEXT PRIMARY KEY,
    -- What the key refers to: 'set' or 'part'. Lets the UI pick a default.
    kind        TEXT NOT NULL,
    -- The CDN path that produced these bytes, kept for provenance: if an image
    -- looks wrong we can tell which source answered without re-fetching.
    source_url  TEXT NOT NULL,
    content_type TEXT NOT NULL,
    bytes       BLOB NOT NULL,
    byte_size   INTEGER NOT NULL,
    fetched_at  TEXT NOT NULL,
    -- Set when the provider answered "no image". A negative result is cached
    -- too: most obscure parts have no picture, and re-asking on every page load
    -- would be both slow and rude.
    missing     INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX idx_images_kind ON images (kind);

-- Catalog lookups, keyless.
--
-- This is deliberately separate from `bricklink_cache`: that one is OAuth
-- responses with a 30-day expiry, this one is scraped public pages kept
-- forever. Keeping them apart means the BrickLink client can be deleted without
-- disturbing this, and the TTLs do not have to agree.
CREATE TABLE catalog_cache (
    -- e.g. 'brickset:10305-1'. Provider-prefixed so a second source can be added
    -- without a collision, and so a bad parse can be dropped by prefix.
    cache_key  TEXT PRIMARY KEY,
    payload    TEXT NOT NULL,
    -- No expiry column on purpose. A set's name, pieces and minifigs never
    -- change, and the price fields are explicitly a snapshot of when they were
    -- read — see `fetched_at`, which the UI shows as "as of <date>".
    fetched_at TEXT NOT NULL
);
