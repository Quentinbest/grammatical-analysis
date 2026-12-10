CREATE TABLE IF NOT EXISTS app_preferences (
    key TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL,
    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS word_lookup_cache (
    word_lower TEXT NOT NULL,
    context_hash TEXT NOT NULL,
    provider_id TEXT NOT NULL,
    model TEXT NOT NULL,
    raw_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    last_hit_at INTEGER NOT NULL,
    PRIMARY KEY (word_lower, context_hash)
) WITHOUT ROWID;

CREATE INDEX IF NOT EXISTS idx_word_lookup_cache_last_hit
    ON word_lookup_cache (last_hit_at ASC);

CREATE TABLE IF NOT EXISTS word_lookup_contexts (
    id TEXT PRIMARY KEY NOT NULL,
    word_lower TEXT NOT NULL,
    context_hash TEXT NOT NULL,
    source_sentence TEXT NOT NULL,
    context_note TEXT NOT NULL DEFAULT '',
    source_app TEXT NOT NULL DEFAULT '',
    seen_count INTEGER NOT NULL DEFAULT 1,
    first_seen_at INTEGER NOT NULL,
    last_seen_at INTEGER NOT NULL,
    FOREIGN KEY (word_lower) REFERENCES word_lookups(word_lower) ON DELETE CASCADE
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_wlc_word_ctx
    ON word_lookup_contexts (word_lower, context_hash);

CREATE INDEX IF NOT EXISTS idx_wlc_word_last_desc
    ON word_lookup_contexts (word_lower, last_seen_at DESC);

CREATE TABLE IF NOT EXISTS imported_dictionaries (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('mdict', 'kaikki')),
    title TEXT NOT NULL,
    mdx_path TEXT NOT NULL,
    mdd_path TEXT,
    idx_path TEXT NOT NULL,
    entry_count INTEGER NOT NULL DEFAULT 0,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
);

INSERT OR IGNORE INTO word_lookup_contexts (
    id, word_lower, context_hash, source_sentence, context_note, source_app,
    seen_count, first_seen_at, last_seen_at
)
SELECT
    'wlc-mig-' || id,
    word_lower,
    'v030-' || id,
    trim(source_sentence),
    context_note,
    source_app,
    lookup_count,
    first_looked_up_at,
    last_looked_up_at
FROM word_lookups
WHERE source_sentence IS NOT NULL AND trim(source_sentence) != '';
