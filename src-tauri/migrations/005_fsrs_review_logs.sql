CREATE TABLE IF NOT EXISTS review_logs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    card_id TEXT NOT NULL,
    rating INTEGER NOT NULL CHECK (rating BETWEEN 1 AND 4),
    elapsed_days REAL NOT NULL,
    scheduled_days REAL NOT NULL,
    prev_stability REAL,
    prev_difficulty REAL,
    new_stability REAL NOT NULL,
    new_difficulty REAL NOT NULL,
    desired_retention REAL NOT NULL,
    reviewed_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_review_logs_card_reviewed
    ON review_logs(card_id, reviewed_at DESC);

CREATE INDEX IF NOT EXISTS idx_review_logs_reviewed_at
    ON review_logs(reviewed_at DESC);
