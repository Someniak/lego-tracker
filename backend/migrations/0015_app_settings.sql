-- In-app provider settings. API keys and credentials are write-only through the
-- API: they are stored here to update provider clients, never returned to the UI.
CREATE TABLE app_settings (
    key        TEXT PRIMARY KEY,
    value      TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
