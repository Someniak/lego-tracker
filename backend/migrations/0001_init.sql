-- LEGO tracker: kits (the catalog of sets) + copies (the ones you actually own)
-- + loose parts (the bulk-piece inventory). Every row is owned by a user, so a
-- shared instance never leaks one collection into another's screens.

CREATE TABLE users (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    email         TEXT    NOT NULL COLLATE NOCASE UNIQUE,
    name          TEXT    NOT NULL DEFAULT '',
    password_hash TEXT    NOT NULL,
    created_at    TEXT    NOT NULL
);

-- Sessions are looked up by the SHA-256 of the cookie value, so a database read
-- never exposes a token that is still valid. Expiry is epoch seconds: comparing
-- RFC-3339 strings would be a lexicographic accident, not a rule.
CREATE TABLE sessions (
    token_hash TEXT    PRIMARY KEY,
    user_id    INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at TEXT    NOT NULL,
    expires_at INTEGER NOT NULL
);
CREATE INDEX sessions_user_idx ON sessions (user_id);

-- The catalog: what a set IS. Entered once per set number and shared by every
-- copy of it, so piece counts and retail prices are not retyped per box.
CREATE TABLE kits (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,
    owner_id           INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    set_number         TEXT    NOT NULL,
    name               TEXT    NOT NULL,
    theme              TEXT    NOT NULL DEFAULT '',
    release_year       INTEGER,
    piece_count        INTEGER NOT NULL DEFAULT 0 CHECK (piece_count >= 0),
    minifig_count      INTEGER NOT NULL DEFAULT 0 CHECK (minifig_count >= 0),
    retail_price_cents INTEGER NOT NULL DEFAULT 0 CHECK (retail_price_cents >= 0),
    notes              TEXT    NOT NULL DEFAULT '',
    created_at         TEXT    NOT NULL,
    updated_at         TEXT    NOT NULL,
    -- Soft delete: a removed kit keeps its row (and its copy history) so the
    -- collection's past stays readable. Never cascade.
    is_deleted         INTEGER NOT NULL DEFAULT 0 CHECK (is_deleted IN (0, 1))
);
-- One row per set number per collector, among the ones still listed.
CREATE UNIQUE INDEX kits_owner_set_number_idx
    ON kits (owner_id, set_number) WHERE is_deleted = 0;

-- A copy is one physical box you own: condition, what you paid, where it lives.
-- `quantity` covers identical duplicates (three sealed polybags in one drawer)
-- without three near-identical rows; every total multiplies by it.
CREATE TABLE copies (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    kit_id              INTEGER NOT NULL REFERENCES kits (id) ON DELETE CASCADE,
    owner_id            INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    condition           TEXT    NOT NULL DEFAULT 'complete',
    quantity            INTEGER NOT NULL DEFAULT 1 CHECK (quantity > 0),
    purchase_price_cents INTEGER NOT NULL DEFAULT 0 CHECK (purchase_price_cents >= 0),
    purchase_date       TEXT,
    -- Current estimated market value for ONE copy. NULL means "not appraised
    -- yet", and the collection falls back to the set's retail price.
    value_cents         INTEGER CHECK (value_cents IS NULL OR value_cents >= 0),
    storage_location    TEXT    NOT NULL DEFAULT '',
    notes               TEXT    NOT NULL DEFAULT '',
    -- Sold copies stay as rows: they are excluded from the live worth but keep
    -- the ledger of what changed hands and for how much.
    sold_at             TEXT,
    sold_price_cents    INTEGER CHECK (sold_price_cents IS NULL OR sold_price_cents >= 0),
    created_at          TEXT    NOT NULL,
    updated_at          TEXT    NOT NULL,
    is_deleted          INTEGER NOT NULL DEFAULT 0 CHECK (is_deleted IN (0, 1))
);
CREATE INDEX copies_kit_idx ON copies (kit_id) WHERE is_deleted = 0;
CREATE INDEX copies_owner_idx ON copies (owner_id) WHERE is_deleted = 0;

-- Loose pieces: the bulk collection, counted rather than catalogued piece by
-- piece. Value is per unit, so quantity changes re-price the row.
CREATE TABLE parts (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    owner_id         INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    part_number      TEXT    NOT NULL DEFAULT '',
    name             TEXT    NOT NULL,
    color            TEXT    NOT NULL DEFAULT '',
    category         TEXT    NOT NULL DEFAULT '',
    quantity         INTEGER NOT NULL DEFAULT 0 CHECK (quantity >= 0),
    unit_value_cents INTEGER NOT NULL DEFAULT 0 CHECK (unit_value_cents >= 0),
    storage_location TEXT    NOT NULL DEFAULT '',
    notes            TEXT    NOT NULL DEFAULT '',
    created_at       TEXT    NOT NULL,
    updated_at       TEXT    NOT NULL,
    is_deleted       INTEGER NOT NULL DEFAULT 0 CHECK (is_deleted IN (0, 1))
);
CREATE INDEX parts_owner_idx ON parts (owner_id) WHERE is_deleted = 0;
