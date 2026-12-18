-- Remove loose-parts inventory and part-catalog/image support.
--
-- The app tracks sets, copies and prices only. Drop the loose-part inventory
-- table and the two part-name catalog caches added in migration 0005, and
-- delete cached part pictures added before part images were removed.
--
-- Set images live in the same `images` table (`kind = 'set'`) and are left
-- untouched. The historical `parts` table is dropped rather than soft-deleted
-- because the feature itself is removed; no set/copy total ever depended on it.

DROP TABLE parts;
DROP TABLE part_catalog;
DROP TABLE part_catalog_source;

DELETE FROM images WHERE kind = 'part';
