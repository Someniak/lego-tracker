-- Generic TTL cache for optional keyed provider responses.
--
-- The historical table was BrickLink-named even though a cache of opaque JSON
-- payloads is not provider-specific. Move its rows into a provider-namespaced
-- table so any optional keyed provider can share the same persistence layer.

CREATE TABLE provider_cache (
    provider_id TEXT NOT NULL,
    cache_key   TEXT NOT NULL,
    payload     TEXT NOT NULL,
    fetched_at  TEXT NOT NULL,
    PRIMARY KEY (provider_id, cache_key)
);

INSERT INTO provider_cache (provider_id, cache_key, payload, fetched_at)
SELECT 'bricklink', cache_key, payload, fetched_at FROM bricklink_cache;

DROP TABLE bricklink_cache;
