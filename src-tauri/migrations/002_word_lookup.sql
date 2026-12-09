CREATE TABLE IF NOT EXISTS word_lookups (
    id TEXT PRIMARY KEY NOT NULL,
    word TEXT NOT NULL,
    word_lower TEXT NOT NULL,
    lemma TEXT NOT NULL DEFAULT '',
    context_note TEXT NOT NULL DEFAULT '',
    source_sentence TEXT,
    source_app TEXT NOT NULL DEFAULT '',
    lookup_count INTEGER NOT NULL DEFAULT 1,
    first_looked_up_at INTEGER NOT NULL,
    last_looked_up_at INTEGER NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_word_lookups_word_lower
    ON word_lookups (word_lower);

CREATE INDEX IF NOT EXISTS idx_word_lookups_last_desc
    ON word_lookups (last_looked_up_at DESC, id DESC);
