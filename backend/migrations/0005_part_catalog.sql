-- Part names from Rebrickable's public parts list.
--
-- Two tables, because there are two different things worth remembering:
--
--   * `part_catalog_source` holds the CSV body itself — downloaded once, kept
--     forever. Rebrickable's list changes rarely, and re-downloading a megabyte
--     to answer one question would be both slow and rude. There is no expiry
--     column on purpose: a part's name does not change, and a stale name is
--     better than a lookup that cannot work offline.
--
--   * `part_catalog` holds one resolved row per part number, keyed by the number
--     the collector typed. This is what makes the second lookup free and lets a
--     *miss* be remembered — `found = 0` means "we looked and Rebrickable has no
--     such part", which is different from "not looked yet" and must not trigger
--     a rescan on every keystroke.
--
-- Nothing here is vendored into the repository: the data is fetched at runtime
-- and cached locally. See `src/partcatalog.rs` for why.

CREATE TABLE part_catalog_source (
    -- Identity of the source document, e.g. 'rebrickable:parts'. Provider
    -- prefixed so a second source can be added without a collision.
    source_key TEXT PRIMARY KEY,
    -- The raw CSV body, verbatim.
    body       TEXT NOT NULL,
    byte_size  INTEGER NOT NULL,
    fetched_at TEXT NOT NULL
);

CREATE TABLE part_catalog (
    part_number TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    material    TEXT NOT NULL DEFAULT '',
    -- 0 when the source had no row for this number. Cached so an unknown part
    -- is not re-scanned forever.
    found       INTEGER NOT NULL DEFAULT 0,
    fetched_at  TEXT NOT NULL
);
