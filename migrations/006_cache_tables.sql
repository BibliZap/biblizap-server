-- Cache tables for Lens.org article metadata and citation relationships.
-- Using UNLOGGED tables avoids WAL overhead for disposable cache data.

CREATE UNLOGGED TABLE IF NOT EXISTS article_references (
    lens_id TEXT PRIMARY KEY,
    references_json TEXT NOT NULL,
    fetched_at BIGINT NOT NULL DEFAULT EXTRACT(EPOCH FROM NOW())::BIGINT
);

CREATE UNLOGGED TABLE IF NOT EXISTS article_citations (
    lens_id TEXT PRIMARY KEY,
    citations_json TEXT NOT NULL,
    fetched_at BIGINT NOT NULL DEFAULT EXTRACT(EPOCH FROM NOW())::BIGINT
);

CREATE INDEX IF NOT EXISTS idx_citations_fetched
    ON article_citations(fetched_at);

CREATE UNLOGGED TABLE IF NOT EXISTS article_data (
    lens_id TEXT PRIMARY KEY,
    article_json TEXT NOT NULL,
    fetched_at BIGINT NOT NULL DEFAULT EXTRACT(EPOCH FROM NOW())::BIGINT
);

CREATE TABLE IF NOT EXISTS id_mappings (
    string_id TEXT PRIMARY KEY,
    lens_id TEXT NOT NULL,
    fetched_at BIGINT NOT NULL DEFAULT EXTRACT(EPOCH FROM NOW())::BIGINT
);

CREATE UNLOGGED TABLE IF NOT EXISTS pending_fetches (
    lens_id TEXT PRIMARY KEY,
    started_at BIGINT NOT NULL DEFAULT EXTRACT(EPOCH FROM NOW())::BIGINT
);
