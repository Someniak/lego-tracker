-- Market quotes, with the provenance the catalog cache cannot carry.
--
-- Why a second table rather than another column on `catalog_cache`:
--
--   * `catalog_cache` holds a `SetPage` — what a set *is* (name, pieces, RRP).
--     That shape is parsed from one specific page and is shared with the kit
--     form's lookup. A market quote is a different fact with a different shape
--     and a different lifetime.
--   * A quote carries **which source answered it**. Brickset and BrickOwl both
--     answer, they cover different conditions, and the UI has to say which one
--     a number came from. Overloading `catalog_cache` would mean one source's
--     figure could masquerade as another's.
--   * The two caches are written by different paths: `catalog_cache` by the
--     form's lookup, this one only by an explicit price rescan. Keeping them
--     apart means the form's lookup cannot silently change a price, and a
--     rescan cannot overwrite the RRP the form relies on.
--
-- Like the catalog cache, there is no expiry column on purpose: the row is a
-- snapshot, `fetched_at` records when it was taken, and staleness is computed
-- at read time so the policy can change without a migration.

CREATE TABLE price_cache (
    -- The normalised set number, e.g. '10305-1'. One row per set holds the
    -- aggregate of every source's answer for it.
    set_number TEXT PRIMARY KEY,
    -- Which public sources contributed, comma-separated ('brickset,brickowl').
    -- Stored as text so a new source needs no migration. It is a record of who
    -- was asked and answered, not the authority on the figures: the payload
    -- carries each source's own number.
    source     TEXT NOT NULL,
    -- The `Quote` as JSON: the mean of every source's sealed and opened figure,
    -- the introduction price, each source's own value behind those means, and
    -- the listing count. JSON so a source that adds a field needs no schema
    -- change here.
    payload    TEXT NOT NULL,
    fetched_at TEXT NOT NULL
);
