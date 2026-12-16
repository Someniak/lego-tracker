-- The standalone optional BrickLink keyed client/cache was removed, so nothing
-- reads the generic provider cache table anymore. Its earlier migrations stay
-- append-only; drop the now-unused table here.

DROP TABLE IF EXISTS provider_cache;
