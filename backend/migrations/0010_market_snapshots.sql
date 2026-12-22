-- Latest market snapshot per kit, so collection worth can use the newest data
-- the app has collected (catalog lookup or explicit price rescan).
--
-- The snapshot is a copy of the newest market figures with the timestamp they
-- were read. `value_cents` on a copy remains an explicit manual override; this
-- is the fallback before the set's launch retail price.
ALTER TABLE kits ADD COLUMN market_new_cents INTEGER
    CHECK (market_new_cents IS NULL OR market_new_cents >= 0);
ALTER TABLE kits ADD COLUMN market_used_cents INTEGER
    CHECK (market_used_cents IS NULL OR market_used_cents >= 0);
ALTER TABLE kits ADD COLUMN market_fetched_at TEXT;

-- Backfill catalog-page snapshots already cached for existing kits. The cache
-- key is normalised (`10305` stored as `10305-1`), matching the service's
-- normaliser.
UPDATE kits
SET market_new_cents = json_extract(cc.payload, '$.value_new_cents'),
    market_used_cents = json_extract(cc.payload, '$.value_used_cents'),
    market_fetched_at = cc.fetched_at
FROM catalog_cache cc
WHERE json_valid(cc.payload)
  AND cc.cache_key = 'catalog:' ||
      CASE WHEN instr(trim(kits.set_number), '-') = 0
           THEN trim(kits.set_number) || '-1'
           ELSE trim(kits.set_number)
      END
  AND (json_extract(cc.payload, '$.value_new_cents') IS NOT NULL
       OR json_extract(cc.payload, '$.value_used_cents') IS NOT NULL);

-- A newer explicit price-rescan quote wins over the catalog snapshot.
UPDATE kits
SET market_new_cents = json_extract(pc.payload, '$.sealed_cents'),
    market_used_cents = json_extract(pc.payload, '$.opened_cents'),
    market_fetched_at = pc.fetched_at
FROM price_cache pc
WHERE json_valid(pc.payload)
  AND pc.set_number =
      CASE WHEN instr(trim(kits.set_number), '-') = 0
           THEN trim(kits.set_number) || '-1'
           ELSE trim(kits.set_number)
      END
  AND (json_extract(pc.payload, '$.sealed_cents') IS NOT NULL
       OR json_extract(pc.payload, '$.opened_cents') IS NOT NULL)
  AND (kits.market_fetched_at IS NULL OR pc.fetched_at >= kits.market_fetched_at);
