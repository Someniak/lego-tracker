-- Distinguish an explicit "Paid €0" from "no purchase price recorded".
--
-- Existing non-zero purchase prices were clearly recorded; existing zeros are
-- treated as unrecorded so they keep falling back to the set's RRP until the
-- collector enters a value (including an explicit 0).
ALTER TABLE copies ADD COLUMN purchase_price_recorded INTEGER NOT NULL DEFAULT 0
    CHECK (purchase_price_recorded IN (0, 1));

UPDATE copies SET purchase_price_recorded = 1 WHERE purchase_price_cents > 0;
