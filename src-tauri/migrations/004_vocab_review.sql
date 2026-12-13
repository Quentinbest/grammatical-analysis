CREATE INDEX IF NOT EXISTS idx_word_lookups_blindspot
    ON word_lookups (lookup_count DESC, last_looked_up_at DESC);

CREATE INDEX IF NOT EXISTS idx_fsrs_state_due_at
    ON fsrs_state (due_at ASC);
