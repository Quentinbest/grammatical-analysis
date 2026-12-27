CREATE TABLE IF NOT EXISTS analysis_alternatives (
    source_hash TEXT NOT NULL,
    primary_hash TEXT NOT NULL,
    provider_id TEXT NOT NULL,
    model TEXT NOT NULL,
    raw_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    last_accessed_at INTEGER NOT NULL,
    PRIMARY KEY (source_hash, primary_hash, provider_id, model)
) WITHOUT ROWID;

CREATE INDEX IF NOT EXISTS idx_analysis_alternatives_lru
    ON analysis_alternatives (last_accessed_at ASC);

CREATE INDEX IF NOT EXISTS idx_analysis_alternatives_source_hash
    ON analysis_alternatives (source_hash);
