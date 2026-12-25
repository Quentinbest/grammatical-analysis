use std::sync::atomic::Ordering;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::fsrs::{
    self, clamp_desired_retention, word_card_id, FsrsCardState, FsrsRating,
    DEFAULT_DESIRED_RETENTION,
};
use super::{
    unix_timestamp_millis, Storage, StorageError, CARD_ID_COUNTER, DEFAULT_MAX_WORD_CONTEXTS,
    MAX_WORD_CACHE_ROWS, PREF_FSRS_DESIRED_RETENTION,
};

pub(crate) const DUE_REVIEW_WORDS_SQL: &str =
    "SELECT w.id, w.word, w.word_lower, w.lemma, w.context_note, w.source_sentence,
            w.source_app, w.lookup_count, w.first_looked_up_at, w.last_looked_up_at,
            f.card_id, f.stability, f.difficulty, f.due_at, f.reps, f.lapses, f.updated_at
     FROM fsrs_state f
     INNER JOIN word_lookups w ON w.word_lower = substr(f.card_id, 6)
     WHERE f.due_at <= ?1
       AND +f.card_id >= 'word:'
       AND +f.card_id < 'word;'
     ORDER BY f.due_at ASC
     LIMIT ?2";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordLookupInput {
    pub word: String,
    pub lemma: String,
    pub context_note: String,
    pub source_sentence: Option<String>,
    pub source_app: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordLookupEntry {
    pub id: String,
    pub word: String,
    pub word_lower: String,
    pub lemma: String,
    pub context_note: String,
    pub source_sentence: Option<String>,
    pub source_app: String,
    pub lookup_count: u64,
    pub first_looked_up_at: i64,
    pub last_looked_up_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordLookupContextEntry {
    pub id: String,
    pub word_lower: String,
    pub context_hash: String,
    pub source_sentence: String,
    pub context_note: String,
    pub source_app: String,
    pub seen_count: u64,
    pub first_seen_at: i64,
    pub last_seen_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordLookupWithContexts {
    #[serde(flatten)]
    pub entry: WordLookupEntry,
    pub contexts: Vec<WordLookupContextEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DueReviewWord {
    #[serde(flatten)]
    pub entry: WordLookupEntry,
    pub fsrs: FsrsCardState,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewLogEntry {
    pub id: i64,
    pub card_id: String,
    pub rating: u8,
    pub elapsed_days: f64,
    pub scheduled_days: f64,
    pub prev_stability: Option<f64>,
    pub prev_difficulty: Option<f64>,
    pub new_stability: f64,
    pub new_difficulty: f64,
    pub desired_retention: f64,
    pub reviewed_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviousWordLookup {
    pub source_app: String,
    pub last_seen_at: i64,
    pub source_sentence: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordLookupCacheEntry {
    pub word_lower: String,
    pub context_hash: String,
    pub provider_id: String,
    pub model: String,
    pub raw_json: String,
    pub created_at: i64,
    pub last_hit_at: i64,
}

pub fn compute_context_hash(sentence: Option<&str>) -> String {
    let normalized = sentence
        .unwrap_or("")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let digest = Sha256::digest(normalized.as_bytes());
    let mut hex = String::with_capacity(32);
    for byte in &digest[..16] {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

fn row_to_word_lookup_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<WordLookupEntry> {
    Ok(WordLookupEntry {
        id: row.get(0)?,
        word: row.get(1)?,
        word_lower: row.get(2)?,
        lemma: row.get(3)?,
        context_note: row.get(4)?,
        source_sentence: row.get(5)?,
        source_app: row.get(6)?,
        lookup_count: row.get::<_, i64>(7)?.max(1) as u64,
        first_looked_up_at: row.get(8)?,
        last_looked_up_at: row.get(9)?,
    })
}

fn row_to_context_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<WordLookupContextEntry> {
    Ok(WordLookupContextEntry {
        id: row.get(0)?,
        word_lower: row.get(1)?,
        context_hash: row.get(2)?,
        source_sentence: row.get(3)?,
        context_note: row.get(4)?,
        source_app: row.get(5)?,
        seen_count: row.get::<_, i64>(6)?.max(1) as u64,
        first_seen_at: row.get(7)?,
        last_seen_at: row.get(8)?,
    })
}

fn row_to_fsrs_state(row: &rusqlite::Row<'_>, base: usize) -> rusqlite::Result<FsrsCardState> {
    Ok(FsrsCardState {
        card_id: row.get(base)?,
        stability: row.get(base + 1)?,
        difficulty: row.get(base + 2)?,
        due_at: row.get(base + 3)?,
        reps: row.get::<_, i64>(base + 4)?.max(0) as u64,
        lapses: row.get::<_, i64>(base + 5)?.max(0) as u64,
        updated_at: row.get(base + 6)?,
    })
}

impl Storage {
    pub fn record_word_lookup(
        &self,
        entry: &WordLookupInput,
    ) -> Result<WordLookupEntry, StorageError> {
        let trimmed_word = entry.word.trim();
        if trimmed_word.is_empty() {
            return Err(StorageError::Validation("word cannot be empty".into()));
        }
        let word_lower = trimmed_word.to_ascii_lowercase();
        let trimmed_lemma = entry.lemma.trim();
        let trimmed_note = entry.context_note.trim();
        let trimmed_app = entry.source_app.trim();
        let clean_sentence = entry
            .source_sentence
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let now = unix_timestamp_millis();
        let seq = CARD_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
        let id = format!("wl-{now}-{seq:06}");

        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute(
            "INSERT INTO word_lookups (
                id, word, word_lower, lemma, context_note, source_sentence, source_app,
                lookup_count, first_looked_up_at, last_looked_up_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?8)
             ON CONFLICT(word_lower) DO UPDATE SET
                word = excluded.word,
                lemma = CASE WHEN excluded.lemma != '' THEN excluded.lemma ELSE word_lookups.lemma END,
                context_note = CASE
                    WHEN excluded.context_note != '' THEN excluded.context_note
                    ELSE word_lookups.context_note
                END,
                source_sentence = CASE
                    WHEN excluded.context_note != '' THEN excluded.source_sentence
                    WHEN word_lookups.context_note = '' AND excluded.source_sentence IS NOT NULL THEN excluded.source_sentence
                    ELSE word_lookups.source_sentence
                END,
                source_app = CASE WHEN excluded.source_app != '' THEN excluded.source_app ELSE word_lookups.source_app END,
                lookup_count = word_lookups.lookup_count + 1,
                last_looked_up_at = excluded.last_looked_up_at",
            params![
                id,
                trimmed_word,
                word_lower,
                trimmed_lemma,
                trimmed_note,
                clean_sentence,
                trimmed_app,
                now
            ],
        )?;

        if let Some(sentence) = clean_sentence {
            upsert_context_row(
                &conn,
                &word_lower,
                sentence,
                trimmed_note,
                trimmed_app,
                now,
                DEFAULT_MAX_WORD_CONTEXTS,
            )?;
        }

        let saved = conn.query_row(
            "SELECT id, word, word_lower, lemma, context_note, source_sentence, source_app,
                    lookup_count, first_looked_up_at, last_looked_up_at
             FROM word_lookups
             WHERE word_lower = ?1",
            params![word_lower],
            row_to_word_lookup_entry,
        )?;
        Ok(saved)
    }

    pub fn update_word_lookup_context(
        &self,
        word: &str,
        lemma: &str,
        context_note: &str,
        source_sentence: Option<&str>,
    ) -> Result<(), StorageError> {
        let word_lower = word.trim().to_ascii_lowercase();
        if word_lower.is_empty() {
            return Ok(());
        }
        let trimmed_lemma = lemma.trim();
        let trimmed_note = context_note.trim();
        let clean_sentence = source_sentence.map(str::trim).filter(|s| !s.is_empty());
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute(
            "UPDATE word_lookups
             SET lemma = CASE WHEN ?2 != '' THEN ?2 ELSE lemma END,
                 context_note = CASE
                     WHEN ?3 = '' THEN context_note
                     WHEN ?4 IS NOT NULL THEN ?3
                     WHEN source_sentence IS NULL OR context_note = '' THEN ?3
                     ELSE context_note
                 END,
                 source_sentence = CASE
                     WHEN ?3 != '' AND ?4 IS NOT NULL THEN ?4
                     ELSE source_sentence
                 END
             WHERE word_lower = ?1",
            params![word_lower, trimmed_lemma, trimmed_note, clean_sentence],
        )?;
        if let Some(sentence) = clean_sentence {
            if !trimmed_note.is_empty() {
                let context_hash = compute_context_hash(Some(sentence));
                let updated = conn.execute(
                    "UPDATE word_lookup_contexts
                     SET context_note = ?3
                     WHERE word_lower = ?1 AND context_hash = ?2",
                    params![word_lower, context_hash, trimmed_note],
                )?;
                if updated == 0 {
                    upsert_context_row(
                        &conn,
                        &word_lower,
                        sentence,
                        trimmed_note,
                        "",
                        unix_timestamp_millis(),
                        DEFAULT_MAX_WORD_CONTEXTS,
                    )?;
                }
            }
        }
        Ok(())
    }

    pub fn list_word_lookups(
        &self,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<WordLookupEntry>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let effective_limit = if limit == 0 { -1i64 } else { i64::from(limit) };
        let mut stmt = conn.prepare(
            "SELECT id, word, word_lower, lemma, context_note, source_sentence, source_app,
                    lookup_count, first_looked_up_at, last_looked_up_at
             FROM word_lookups
             ORDER BY last_looked_up_at DESC, rowid DESC
             LIMIT ?1 OFFSET ?2",
        )?;
        let out = stmt
            .query_map(
                params![effective_limit, i64::from(offset)],
                row_to_word_lookup_entry,
            )?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(out)
    }

    pub fn delete_word_lookup(&self, id: &str) -> Result<bool, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let word_lower: Option<String> = conn
            .query_row("SELECT word_lower FROM word_lookups WHERE id = ?1", params![id], |r| r.get(0))
            .optional()?;
        let affected = conn.execute("DELETE FROM word_lookups WHERE id = ?1", params![id])?;
        if let Some(wl) = word_lower {
            let cid = word_card_id(&wl);
            conn.execute("DELETE FROM fsrs_state WHERE card_id = ?1", params![&cid])?;
            conn.execute("DELETE FROM review_logs WHERE card_id = ?1", params![&cid])?;
        }
        Ok(affected > 0)
    }

    pub fn list_blindspot_word_lookups(
        &self,
        min_count: u32,
        limit: u32,
    ) -> Result<Vec<WordLookupEntry>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let effective_limit = if limit == 0 { -1i64 } else { i64::from(limit) };
        let mut stmt = conn.prepare(
            "SELECT id, word, word_lower, lemma, context_note, source_sentence, source_app,
                    lookup_count, first_looked_up_at, last_looked_up_at
             FROM word_lookups
             WHERE lookup_count >= ?1
             ORDER BY lookup_count DESC, last_looked_up_at DESC
             LIMIT ?2",
        )?;
        let out = stmt
            .query_map(
                params![i64::from(min_count.max(1)), effective_limit],
                row_to_word_lookup_entry,
            )?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(out)
    }

    pub fn list_recent_word_lookups_with_contexts(
        &self,
        since_ms: i64,
        limit: u32,
        contexts_per_word: u32,
    ) -> Result<Vec<WordLookupWithContexts>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let effective_limit = if limit == 0 { -1i64 } else { i64::from(limit) };
        let ctx_limit = if contexts_per_word == 0 {
            DEFAULT_MAX_WORD_CONTEXTS as i64
        } else {
            i64::from(contexts_per_word)
        };
        let mut word_stmt = conn.prepare(
            "SELECT id, word, word_lower, lemma, context_note, source_sentence, source_app,
                    lookup_count, first_looked_up_at, last_looked_up_at
             FROM word_lookups
             WHERE last_looked_up_at >= ?1
             ORDER BY last_looked_up_at DESC, rowid DESC
             LIMIT ?2",
        )?;
        let words: Vec<WordLookupEntry> = word_stmt
            .query_map(params![since_ms, effective_limit], row_to_word_lookup_entry)?
            .collect::<Result<Vec<_>, _>>()?;
        drop(word_stmt);

        let mut ctx_stmt = conn.prepare(
            "SELECT id, word_lower, context_hash, source_sentence, context_note, source_app,
                    seen_count, first_seen_at, last_seen_at
             FROM word_lookup_contexts
             WHERE word_lower = ?1
             ORDER BY last_seen_at DESC, rowid DESC
             LIMIT ?2",
        )?;

        let mut out = Vec::with_capacity(words.len());
        for entry in words {
            let contexts = ctx_stmt
                .query_map(params![entry.word_lower, ctx_limit], row_to_context_entry)?
                .collect::<Result<Vec<_>, _>>()?;
            out.push(WordLookupWithContexts { entry, contexts });
        }
        Ok(out)
    }

    pub fn list_due_review_words(
        &self,
        now_ms: i64,
        limit: u32,
    ) -> Result<Vec<DueReviewWord>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let effective_limit = if limit == 0 { -1i64 } else { i64::from(limit) };
        let mut stmt = conn.prepare(DUE_REVIEW_WORDS_SQL)?;
        let out = stmt
            .query_map(params![now_ms, effective_limit], |row| {
                Ok(DueReviewWord {
                    entry: row_to_word_lookup_entry(row)?,
                    fsrs: row_to_fsrs_state(row, 10)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(out)
    }

    pub fn get_word_fsrs_state(&self, word: &str) -> Result<Option<FsrsCardState>, StorageError> {
        let word_lower = word.trim().to_ascii_lowercase();
        if word_lower.is_empty() {
            return Ok(None);
        }
        let card_id = word_card_id(&word_lower);
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let row = conn
            .query_row(
                "SELECT card_id, stability, difficulty, due_at, reps, lapses, updated_at
                 FROM fsrs_state
                 WHERE card_id = ?1",
                params![card_id],
                |row| row_to_fsrs_state(row, 0),
            )
            .optional()?;
        Ok(row)
    }

    pub fn get_fsrs_desired_retention(&self) -> Result<f64, StorageError> {
        let raw = self.get_preference(PREF_FSRS_DESIRED_RETENTION)?;
        Ok(raw
            .as_deref()
            .and_then(|v| v.trim().parse::<f64>().ok())
            .map(clamp_desired_retention)
            .unwrap_or(DEFAULT_DESIRED_RETENTION))
    }

    pub fn set_fsrs_desired_retention(&self, retention: f64) -> Result<f64, StorageError> {
        let clamped = clamp_desired_retention(retention);
        let formatted = format!("{clamped:.4}");
        self.set_preference(PREF_FSRS_DESIRED_RETENTION, &formatted)?;
        Ok(clamped)
    }

    pub fn list_word_review_logs(
        &self,
        word: &str,
        limit: u32,
    ) -> Result<Vec<ReviewLogEntry>, StorageError> {
        let word_lower = word.trim().to_ascii_lowercase();
        if word_lower.is_empty() {
            return Ok(Vec::new());
        }
        let card_id = word_card_id(&word_lower);
        let effective_limit = if limit == 0 { -1i64 } else { i64::from(limit) };
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let mut stmt = conn.prepare(
            "SELECT id, card_id, rating, elapsed_days, scheduled_days,
                    prev_stability, prev_difficulty, new_stability, new_difficulty,
                    desired_retention, reviewed_at
             FROM review_logs
             WHERE card_id = ?1
             ORDER BY reviewed_at DESC, id DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![card_id, effective_limit], |row| {
            Ok(ReviewLogEntry {
                id: row.get(0)?,
                card_id: row.get(1)?,
                rating: row.get::<_, i64>(2)?.clamp(1, 4) as u8,
                elapsed_days: row.get(3)?,
                scheduled_days: row.get(4)?,
                prev_stability: row.get(5)?,
                prev_difficulty: row.get(6)?,
                new_stability: row.get(7)?,
                new_difficulty: row.get(8)?,
                desired_retention: row.get(9)?,
                reviewed_at: row.get(10)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
    }

    pub fn upsert_word_review_rating(
        &self,
        word: &str,
        rating: FsrsRating,
        now_ms: i64,
    ) -> Result<FsrsCardState, StorageError> {
        let word_lower = word.trim().to_ascii_lowercase();
        if word_lower.is_empty() {
            return Err(StorageError::Validation("word cannot be empty".into()));
        }
        let card_id = word_card_id(&word_lower);
        let mut conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let desired_retention = conn
            .query_row(
                "SELECT value FROM app_preferences WHERE key = ?1",
                params![PREF_FSRS_DESIRED_RETENTION],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .and_then(|v| v.trim().parse::<f64>().ok())
            .map(clamp_desired_retention)
            .unwrap_or(DEFAULT_DESIRED_RETENTION);

        let tx = conn.transaction()?;
        let existing = tx
            .query_row(
                "SELECT card_id, stability, difficulty, due_at, reps, lapses, updated_at
                 FROM fsrs_state
                 WHERE card_id = ?1",
                params![card_id],
                |row| row_to_fsrs_state(row, 0),
            )
            .optional()?;

        let outcome = fsrs::schedule_review_with_retention(
            &card_id,
            existing.as_ref(),
            rating,
            now_ms,
            desired_retention,
        );
        let next = outcome.next_state;
        tx.execute(
            "INSERT INTO fsrs_state (card_id, stability, difficulty, due_at, reps, lapses, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(card_id) DO UPDATE SET
               stability = excluded.stability, difficulty = excluded.difficulty,
               due_at = excluded.due_at, reps = excluded.reps,
               lapses = excluded.lapses, updated_at = excluded.updated_at",
            params![
                next.card_id, next.stability, next.difficulty, next.due_at,
                next.reps as i64, next.lapses as i64, next.updated_at,
            ],
        )?;
        tx.execute(
            "INSERT INTO review_logs (
                card_id, rating, elapsed_days, scheduled_days,
                prev_stability, prev_difficulty, new_stability, new_difficulty,
                desired_retention, reviewed_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                next.card_id, i64::from(rating.as_u8()), outcome.elapsed_days, outcome.scheduled_days,
                existing.as_ref().map(|s| s.stability), existing.as_ref().map(|s| s.difficulty),
                next.stability, next.difficulty, outcome.desired_retention, now_ms,
            ],
        )?;
        tx.commit()?;
        Ok(next)
    }

    pub fn get_previous_word_lookup(
        &self,
        word: &str,
    ) -> Result<Option<PreviousWordLookup>, StorageError> {
        let word_lower = word.trim().to_ascii_lowercase();
        if word_lower.is_empty() {
            return Ok(None);
        }
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let row = conn
            .query_row(
                "SELECT source_app, last_looked_up_at, source_sentence
                 FROM word_lookups
                 WHERE word_lower = ?1",
                params![word_lower],
                |row| {
                    Ok(PreviousWordLookup {
                        source_app: row.get(0)?,
                        last_seen_at: row.get(1)?,
                        source_sentence: row.get(2)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn list_word_lookup_contexts(
        &self,
        word: &str,
    ) -> Result<Vec<WordLookupContextEntry>, StorageError> {
        let word_lower = word.trim().to_ascii_lowercase();
        if word_lower.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let mut stmt = conn.prepare(
            "SELECT id, word_lower, context_hash, source_sentence, context_note, source_app,
                    seen_count, first_seen_at, last_seen_at
             FROM word_lookup_contexts
             WHERE word_lower = ?1
             ORDER BY last_seen_at DESC, rowid DESC",
        )?;
        let out = stmt
            .query_map(params![word_lower], row_to_context_entry)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(out)
    }

    pub fn get_word_lookup_cache(
        &self,
        word: &str,
        context_sentence: Option<&str>,
    ) -> Result<Option<WordLookupCacheEntry>, StorageError> {
        let word_lower = word.trim().to_ascii_lowercase();
        if word_lower.is_empty() {
            return Ok(None);
        }
        let context_hash = compute_context_hash(context_sentence);
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let entry = conn
            .query_row(
                "SELECT word_lower, context_hash, provider_id, model, raw_json, created_at, last_hit_at
                 FROM word_lookup_cache
                 WHERE word_lower = ?1 AND context_hash = ?2",
                params![word_lower, context_hash],
                |row| {
                    Ok(WordLookupCacheEntry {
                        word_lower: row.get(0)?,
                        context_hash: row.get(1)?,
                        provider_id: row.get(2)?,
                        model: row.get(3)?,
                        raw_json: row.get(4)?,
                        created_at: row.get(5)?,
                        last_hit_at: row.get(6)?,
                    })
                },
            )
            .optional()?;
        if entry.is_some() {
            let now = unix_timestamp_millis();
            let _ = conn.execute(
                "UPDATE word_lookup_cache SET last_hit_at = ?3
                 WHERE word_lower = ?1 AND context_hash = ?2",
                params![word_lower, context_hash, now],
            );
        }
        Ok(entry)
    }

    pub fn put_word_lookup_cache(
        &self,
        word: &str,
        context_sentence: Option<&str>,
        provider_id: &str,
        model: &str,
        raw_json: &str,
    ) -> Result<(), StorageError> {
        let word_lower = word.trim().to_ascii_lowercase();
        if word_lower.is_empty() || raw_json.trim().is_empty() {
            return Ok(());
        }
        let context_hash = compute_context_hash(context_sentence);
        let now = unix_timestamp_millis();
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute(
            "INSERT INTO word_lookup_cache (word_lower, context_hash, provider_id, model, raw_json, created_at, last_hit_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
             ON CONFLICT(word_lower, context_hash) DO UPDATE SET
               provider_id = excluded.provider_id,
               model = excluded.model,
               raw_json = excluded.raw_json,
               last_hit_at = excluded.last_hit_at",
            params![word_lower, context_hash, provider_id, model, raw_json, now],
        )?;
        conn.execute(
            "DELETE FROM word_lookup_cache
             WHERE (word_lower, context_hash) IN (
                 SELECT word_lower, context_hash FROM word_lookup_cache
                 ORDER BY last_hit_at DESC
                 LIMIT -1 OFFSET ?1
             )",
            params![MAX_WORD_CACHE_ROWS as i64],
        )?;
        Ok(())
    }

    pub fn upgrade_word_lookup_cache(
        &self,
        word: &str,
        context_sentence: Option<&str>,
        l2_provider_id: &str,
        upgraded_model: &str,
        upgraded_raw_json: &str,
    ) -> Result<(), StorageError> {
        let word_lower = word.trim().to_ascii_lowercase();
        if word_lower.is_empty() || upgraded_raw_json.trim().is_empty() {
            return Ok(());
        }
        let context_hash = compute_context_hash(context_sentence);
        let now = unix_timestamp_millis();
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute(
            "INSERT INTO word_lookup_cache (word_lower, context_hash, provider_id, model, raw_json, created_at, last_hit_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
             ON CONFLICT(word_lower, context_hash) DO UPDATE SET
               model = excluded.model,
               raw_json = excluded.raw_json,
               last_hit_at = excluded.last_hit_at",
            params![
                word_lower,
                context_hash,
                l2_provider_id,
                upgraded_model,
                upgraded_raw_json,
                now
            ],
        )?;
        conn.execute(
            "DELETE FROM word_lookup_cache
             WHERE (word_lower, context_hash) IN (
                 SELECT word_lower, context_hash FROM word_lookup_cache
                 ORDER BY last_hit_at DESC
                 LIMIT -1 OFFSET ?1
             )",
            params![MAX_WORD_CACHE_ROWS as i64],
        )?;
        Ok(())
    }
}

fn upsert_context_row(
    conn: &Connection,
    word_lower: &str,
    sentence: &str,
    context_note: &str,
    source_app: &str,
    now: i64,
    max_contexts: usize,
) -> Result<(), StorageError> {
    let context_hash = compute_context_hash(Some(sentence));
    let seq = CARD_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let id = format!("wlc-{now}-{seq:06}");
    conn.execute(
        "INSERT INTO word_lookup_contexts (
            id, word_lower, context_hash, source_sentence, context_note, source_app,
            seen_count, first_seen_at, last_seen_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?7)
         ON CONFLICT(word_lower, context_hash) DO UPDATE SET
            context_note = CASE
                WHEN excluded.context_note != '' THEN excluded.context_note
                ELSE word_lookup_contexts.context_note
            END,
            source_app = CASE
                WHEN excluded.source_app != '' THEN excluded.source_app
                ELSE word_lookup_contexts.source_app
            END,
            seen_count = word_lookup_contexts.seen_count + 1,
            last_seen_at = excluded.last_seen_at",
        params![id, word_lower, context_hash, sentence, context_note, source_app, now],
    )?;
    conn.execute(
        "DELETE FROM word_lookup_contexts
         WHERE word_lower = ?1
           AND id NOT IN (
               SELECT id FROM word_lookup_contexts
               WHERE word_lower = ?1
               ORDER BY last_seen_at DESC, rowid DESC
               LIMIT ?2
           )",
        params![word_lower, max_contexts as i64],
    )?;
    Ok(())
}

#[cfg(test)]
#[path = "vocab_tests.rs"]
mod tests;
