-- The catalog cache is shared by every catalog provider (keyed APIs and public
-- fallbacks), so its keys are provider-neutral. Rename existing rows from the
-- historical 'brickset:' prefix to 'catalog:'.
--
-- Append-only: 0003 shipped with the old prefix and is left untouched.

UPDATE catalog_cache
SET cache_key = 'catalog:' || substr(cache_key, length('brickset:') + 1)
WHERE cache_key LIKE 'brickset:%';
