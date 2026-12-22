-- Append-only price history: every successful market quote rescan is kept so
-- the latest `price_cache` row overwriting does not lose earlier prices.
--
-- `price_cache` remains the fast latest-quote lookup; this table keeps each
-- snapshot's full Quote payload (including per-condition source provenance)
-- and the moment it was read.
CREATE TABLE price_history (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    set_number TEXT    NOT NULL,
    source     TEXT    NOT NULL,
    payload    TEXT    NOT NULL,
    fetched_at TEXT    NOT NULL
);

CREATE INDEX price_history_set_fetched_idx
    ON price_history (set_number, fetched_at DESC, id DESC);

-- Backfill the latest cache rows so existing collections keep their current
-- quote as the first historical snapshot.
INSERT INTO price_history (set_number, source, payload, fetched_at)
SELECT set_number, source, payload, fetched_at
FROM price_cache
WHERE json_valid(payload)
  AND (json_extract(payload, '$.sealed_cents') IS NOT NULL
       OR json_extract(payload, '$.opened_cents') IS NOT NULL);
