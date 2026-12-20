-- Mark a copy as received as a gift.
--
-- A gift has no purchase price to record; its cost basis for gain calculations
-- is the set's retail price, so it does not read as an artificial full-value gain
-- against an explicit €0 paid.
ALTER TABLE copies ADD COLUMN is_gift INTEGER NOT NULL DEFAULT 0
    CHECK (is_gift IN (0, 1));
