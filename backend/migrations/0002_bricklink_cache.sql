-- Catalog lookups from the BrickLink API are cached here, verbatim.
--
-- Three reasons it is a table and not an in-memory cache:
--   * BrickLink caps requests per day, so a restart must not spend the budget
--     again on data that has not changed;
--   * catalog facts (a set's name, its parts) are effectively immutable, so a
--     stale row is still correct for months;
--   * if BrickLink is slow or down, the app keeps working from what it knows.

CREATE TABLE bricklink_cache (
    -- e.g. 'set:10305' or 'subsets:10305'. One row per upstream resource.
    cache_key  TEXT PRIMARY KEY,
    -- The `data` member of BrickLink's envelope, stored as JSON so a schema
    -- change on their side does not need a migration here.
    payload    TEXT NOT NULL,
    fetched_at TEXT NOT NULL
);
