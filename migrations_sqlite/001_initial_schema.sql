-- Unified SQLite schema for BibliZap tracking, corpora, and Lens.org cache.

CREATE TABLE IF NOT EXISTS bbz_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    event_type TEXT NOT NULL,
    endpoint TEXT NOT NULL,
    request_started_ms INTEGER NOT NULL,
    request_completed_ms INTEGER NOT NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    metadata TEXT,
    country_code TEXT CHECK (
        country_code IS NULL
        OR (length(country_code) = 2 AND country_code NOT GLOB '*[^A-Z0-9]*')
    )
);

CREATE INDEX IF NOT EXISTS idx_bbz_events_created_at
    ON bbz_events(created_at);
CREATE INDEX IF NOT EXISTS idx_bbz_events_event_type
    ON bbz_events(event_type);
CREATE INDEX IF NOT EXISTS idx_bbz_events_country_code
    ON bbz_events(country_code)
    WHERE country_code IS NOT NULL;

CREATE TABLE IF NOT EXISTS bbz_corpora (
    hash BLOB PRIMARY KEY CHECK (length(hash) = 32),
    data BLOB NOT NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
);

CREATE TABLE IF NOT EXISTS article_references (
    lens_id TEXT PRIMARY KEY,
    references_json TEXT NOT NULL,
    fetched_at INTEGER NOT NULL DEFAULT (unixepoch())
) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS article_citations (
    lens_id TEXT PRIMARY KEY,
    citations_json TEXT NOT NULL,
    fetched_at INTEGER NOT NULL DEFAULT (unixepoch())
) WITHOUT ROWID;

CREATE INDEX IF NOT EXISTS idx_citations_fetched
    ON article_citations(fetched_at);

CREATE TABLE IF NOT EXISTS article_data (
    lens_id TEXT PRIMARY KEY,
    article_json TEXT NOT NULL,
    fetched_at INTEGER NOT NULL DEFAULT (unixepoch())
) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS id_mappings (
    string_id TEXT PRIMARY KEY,
    lens_id TEXT NOT NULL,
    fetched_at INTEGER NOT NULL DEFAULT (unixepoch())
);

CREATE TABLE IF NOT EXISTS pending_fetches (
    lens_id TEXT PRIMARY KEY,
    started_at INTEGER NOT NULL DEFAULT (unixepoch())
);
