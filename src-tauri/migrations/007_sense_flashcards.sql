CREATE TABLE IF NOT EXISTS flashcards (
    id TEXT PRIMARY KEY NOT NULL,
    word TEXT NOT NULL,
    word_lower TEXT NOT NULL,
    lemma TEXT NOT NULL DEFAULT '',
    pos TEXT NOT NULL DEFAULT '',
    phonetic TEXT NOT NULL DEFAULT '',
    source_sentence TEXT NOT NULL,
    context_hash TEXT NOT NULL,
    sense_meaning TEXT NOT NULL,
    dict_gloss TEXT NOT NULL DEFAULT '',
    source_app TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'suspended')),
    learning_step INTEGER CHECK (learning_step IS NULL OR learning_step IN (0, 1)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_flashcards_word_status
    ON flashcards (word_lower, status, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_flashcards_status_created
    ON flashcards (status, created_at ASC);
