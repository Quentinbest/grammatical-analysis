use rusqlite::{params, Connection, OptionalExtension};

use crate::storage::fsrs::{
    preview_flashcard_intervals, schedule_flashcard_review, sense_card_id, FsrsCardState,
    FsrsRating, MS_PER_MINUTE, SENSE_CARD_PREFIX,
};
use crate::storage::{unix_timestamp_millis, ReviewLogEntry, Storage, StorageError};

use super::{
    read_flashcard_settings_from_conn, row_to_flashcard_entry, FlashcardEntry,
    FlashcardQueueSummary, FlashcardReviewItem, FlashcardSenseSummary, FlashcardStatus,
    ReviewReceipt, SubmitFlashcardReviewResult,
};

const RECENT_LOGS_PER_CARD: i64 = 5;
const LEARN_AHEAD_WINDOW_MS: i64 = 20 * MS_PER_MINUTE;

fn row_to_optional_fsrs_state(
    row: &rusqlite::Row<'_>,
    base: usize,
) -> rusqlite::Result<Option<FsrsCardState>> {
    let Some(card_id) = row.get::<_, Option<String>>(base)? else {
        return Ok(None);
    };
    Ok(Some(FsrsCardState {
        card_id,
        stability: row.get(base + 1)?,
        difficulty: row.get(base + 2)?,
        due_at: row.get(base + 3)?,
        reps: row.get::<_, i64>(base + 4)?.max(0) as u64,
        lapses: row.get::<_, i64>(base + 5)?.max(0) as u64,
        updated_at: row.get(base + 6)?,
    }))
}

fn local_day_start_ms(conn: &Connection, now_ms: i64) -> Result<i64, StorageError> {
    conn.query_row(
        "SELECT CAST(strftime('%s', datetime(?1 / 1000, 'unixepoch', 'localtime', 'start of day'), 'utc') AS INTEGER) * 1000",
        params![now_ms],
        |row| row.get(0),
    )
    .map_err(StorageError::from)
}

fn count_new_reviewed_since(conn: &Connection, day_start_ms: i64) -> Result<u64, StorageError> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM (
            SELECT card_id
            FROM review_logs
            WHERE card_id >= 'sense:' AND card_id < 'sense;'
            GROUP BY card_id
            HAVING MIN(reviewed_at) >= ?1
         )",
        params![day_start_ms],
        |row| row.get(0),
    )?;
    Ok(count.max(0) as u64)
}

fn load_other_senses(
    conn: &Connection,
    word_lower: &str,
    exclude_id: &str,
) -> Result<Vec<FlashcardSenseSummary>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, pos, sense_meaning, source_sentence, status
         FROM flashcards
         WHERE word_lower = ?1 AND id != ?2
         ORDER BY created_at ASC, id ASC",
    )?;
    let rows = stmt.query_map(params![word_lower, exclude_id], |row| {
        let status_raw: String = row.get(4)?;
        Ok(FlashcardSenseSummary {
            id: row.get(0)?,
            pos: row.get(1)?,
            sense_meaning: row.get(2)?,
            source_sentence: row.get(3)?,
            status: FlashcardStatus::parse(&status_raw).unwrap_or(FlashcardStatus::Active),
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(StorageError::from)
}

fn load_recent_logs(
    conn: &Connection,
    fsrs_card_id: &str,
) -> Result<Vec<ReviewLogEntry>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, card_id, rating, elapsed_days, scheduled_days,
                prev_stability, prev_difficulty, new_stability, new_difficulty,
                desired_retention, reviewed_at
         FROM review_logs
         WHERE card_id = ?1
         ORDER BY reviewed_at DESC, id DESC
         LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![fsrs_card_id, RECENT_LOGS_PER_CARD], |row| {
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
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(StorageError::from)
}

impl Storage {
    pub fn get_flashcard_queue_summary(
        &self,
        now_ms: i64,
    ) -> Result<FlashcardQueueSummary, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let settings = read_flashcard_settings_from_conn(&conn)?;
        let day_start_ms = local_day_start_ms(&conn, now_ms)?;
        let new_reviewed_today = count_new_reviewed_since(&conn, day_start_ms)?;
        let learn_ahead_cutoff = now_ms.saturating_add(LEARN_AHEAD_WINDOW_MS);

        let learning_count: i64 = conn.query_row(
            "SELECT COUNT(*)
             FROM flashcards c
             LEFT JOIN fsrs_state f ON f.card_id = 'sense:' || c.id
             WHERE c.status = 'active'
               AND c.learning_step IS NOT NULL
               AND (f.due_at IS NULL OR f.due_at <= ?1)",
            params![learn_ahead_cutoff],
            |row| row.get(0),
        )?;

        let due_count: i64 = conn.query_row(
            "SELECT COUNT(*)
             FROM flashcards c
             INNER JOIN fsrs_state f ON f.card_id = 'sense:' || c.id
             WHERE c.status = 'active'
               AND c.learning_step IS NULL
               AND f.due_at <= ?1",
            params![now_ms],
            |row| row.get(0),
        )?;

        let total_new_active: i64 = conn.query_row(
            "SELECT COUNT(*)
             FROM flashcards c
             LEFT JOIN fsrs_state f ON f.card_id = 'sense:' || c.id
             WHERE c.status = 'active'
               AND c.learning_step IS NULL
               AND f.card_id IS NULL",
            [],
            |row| row.get(0),
        )?;

        let total_active: i64 = conn.query_row(
            "SELECT COUNT(*) FROM flashcards WHERE status = 'active'",
            [],
            |row| row.get(0),
        )?;

        let total_suspended: i64 = conn.query_row(
            "SELECT COUNT(*) FROM flashcards WHERE status = 'suspended'",
            [],
            |row| row.get(0),
        )?;

        let remaining_quota = u64::from(settings.daily_new_limit).saturating_sub(new_reviewed_today);
        let new_available_today = (total_new_active.max(0) as u64).min(remaining_quota);

        Ok(FlashcardQueueSummary {
            due_count: due_count.max(0) as u64,
            learning_count: learning_count.max(0) as u64,
            new_available_today,
            new_reviewed_today,
            daily_new_limit: settings.daily_new_limit,
            total_active: total_active.max(0) as u64,
            total_suspended: total_suspended.max(0) as u64,
        })
    }

    pub fn list_due_flashcard_queue(
        &self,
        now_ms: i64,
        limit: u32,
    ) -> Result<Vec<FlashcardReviewItem>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let settings = read_flashcard_settings_from_conn(&conn)?;
        let day_start_ms = local_day_start_ms(&conn, now_ms)?;
        let new_reviewed_today = count_new_reviewed_since(&conn, day_start_ms)?;
        let learn_ahead_cutoff = now_ms.saturating_add(LEARN_AHEAD_WINDOW_MS);
        let remaining_new_quota =
            u64::from(settings.daily_new_limit).saturating_sub(new_reviewed_today);
        let max_items = if limit == 0 {
            usize::MAX
        } else {
            limit as usize
        };

        let mut candidates: Vec<(FlashcardEntry, Option<FsrsCardState>)> = Vec::new();

        {
            let mut stmt = conn.prepare(
                "SELECT c.id, c.word, c.word_lower, c.lemma, c.pos, c.phonetic,
                        c.source_sentence, c.context_hash, c.sense_meaning, c.dict_gloss,
                        c.source_app, c.status, c.learning_step, c.created_at, c.updated_at,
                        f.card_id, f.stability, f.difficulty, f.due_at, f.reps, f.lapses, f.updated_at
                 FROM flashcards c
                 LEFT JOIN fsrs_state f ON f.card_id = 'sense:' || c.id
                 WHERE c.status = 'active'
                   AND c.learning_step IS NOT NULL
                   AND (f.due_at IS NULL OR f.due_at <= ?1)
                 ORDER BY COALESCE(f.due_at, c.created_at) ASC, c.created_at ASC",
            )?;
            let rows = stmt.query_map(params![now_ms], |row| {
                Ok((row_to_flashcard_entry(row)?, row_to_optional_fsrs_state(row, 15)?))
            })?;
            for row in rows {
                if candidates.len() >= max_items {
                    break;
                }
                candidates.push(row?);
            }
        }

        if candidates.len() < max_items {
            let mut stmt = conn.prepare(
                "SELECT c.id, c.word, c.word_lower, c.lemma, c.pos, c.phonetic,
                        c.source_sentence, c.context_hash, c.sense_meaning, c.dict_gloss,
                        c.source_app, c.status, c.learning_step, c.created_at, c.updated_at,
                        f.card_id, f.stability, f.difficulty, f.due_at, f.reps, f.lapses, f.updated_at
                 FROM flashcards c
                 INNER JOIN fsrs_state f ON f.card_id = 'sense:' || c.id
                 WHERE c.status = 'active'
                   AND c.learning_step IS NULL
                   AND f.due_at <= ?1
                 ORDER BY f.due_at ASC, c.created_at ASC",
            )?;
            let rows = stmt.query_map(params![now_ms], |row| {
                Ok((row_to_flashcard_entry(row)?, row_to_optional_fsrs_state(row, 15)?))
            })?;
            for row in rows {
                if candidates.len() >= max_items {
                    break;
                }
                candidates.push(row?);
            }
        }

        if candidates.len() < max_items && remaining_new_quota > 0 {
            let new_limit = remaining_new_quota.min((max_items - candidates.len()) as u64) as i64;
            let mut stmt = conn.prepare(
                "SELECT c.id, c.word, c.word_lower, c.lemma, c.pos, c.phonetic,
                        c.source_sentence, c.context_hash, c.sense_meaning, c.dict_gloss,
                        c.source_app, c.status, c.learning_step, c.created_at, c.updated_at
                 FROM flashcards c
                 LEFT JOIN fsrs_state f ON f.card_id = 'sense:' || c.id
                 WHERE c.status = 'active'
                   AND c.learning_step IS NULL
                   AND f.card_id IS NULL
                 ORDER BY c.created_at ASC, c.id ASC
                 LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![new_limit], row_to_flashcard_entry)?;
            for row in rows {
                candidates.push((row?, None));
            }
        }

        if candidates.len() < max_items {
            let mut stmt = conn.prepare(
                "SELECT c.id, c.word, c.word_lower, c.lemma, c.pos, c.phonetic,
                        c.source_sentence, c.context_hash, c.sense_meaning, c.dict_gloss,
                        c.source_app, c.status, c.learning_step, c.created_at, c.updated_at,
                        f.card_id, f.stability, f.difficulty, f.due_at, f.reps, f.lapses, f.updated_at
                 FROM flashcards c
                 INNER JOIN fsrs_state f ON f.card_id = 'sense:' || c.id
                 WHERE c.status = 'active'
                   AND c.learning_step IS NOT NULL
                   AND f.due_at > ?1
                   AND f.due_at <= ?2
                 ORDER BY f.due_at ASC, c.created_at ASC",
            )?;
            let rows = stmt.query_map(params![now_ms, learn_ahead_cutoff], |row| {
                Ok((row_to_flashcard_entry(row)?, row_to_optional_fsrs_state(row, 15)?))
            })?;
            for row in rows {
                if candidates.len() >= max_items {
                    break;
                }
                candidates.push(row?);
            }
        }

        let mut items = Vec::with_capacity(candidates.len());
        for (card, fsrs) in candidates {
            let fsrs_card_id = sense_card_id(&card.id);
            let intervals = preview_flashcard_intervals(
                &fsrs_card_id,
                fsrs.as_ref(),
                card.learning_step,
                now_ms,
                settings.desired_retention,
                settings.learning_steps_enabled,
            );
            let other_senses = load_other_senses(&conn, &card.word_lower, &card.id)?;
            let recent_logs = load_recent_logs(&conn, &fsrs_card_id)?;
            items.push(FlashcardReviewItem {
                card,
                fsrs,
                intervals,
                other_senses,
                recent_logs,
            });
        }

        Ok(items)
    }

    pub fn submit_flashcard_review(
        &self,
        id: &str,
        rating: FsrsRating,
        now_ms: i64,
    ) -> Result<SubmitFlashcardReviewResult, StorageError> {
        let trimmed_id = id.trim();
        if trimmed_id.is_empty() {
            return Err(StorageError::Validation("flashcard id cannot be empty".into()));
        }
        let fsrs_card_id = sense_card_id(trimmed_id);

        let mut conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let settings = read_flashcard_settings_from_conn(&conn)?;
        let tx = conn.transaction()?;

        let prev_learning_step: Option<u8> = tx
            .query_row(
                "SELECT learning_step FROM flashcards WHERE id = ?1",
                params![trimmed_id],
                |row| {
                    Ok(row
                        .get::<_, Option<i64>>(0)?
                        .and_then(|v| u8::try_from(v).ok())
                        .filter(|v| *v <= 1))
                },
            )
            .optional()?
            .ok_or_else(|| StorageError::Validation(format!("flashcard not found: {trimmed_id}")))?;

        let prev_fsrs = tx
            .query_row(
                "SELECT card_id, stability, difficulty, due_at, reps, lapses, updated_at
                 FROM fsrs_state
                 WHERE card_id = ?1",
                params![fsrs_card_id],
                |row| row_to_optional_fsrs_state(row, 0),
            )
            .optional()?
            .flatten();

        let outcome = schedule_flashcard_review(
            &fsrs_card_id,
            prev_fsrs.as_ref(),
            prev_learning_step,
            rating,
            now_ms,
            settings.desired_retention,
            settings.learning_steps_enabled,
        );

        let next = outcome.next_state;
        tx.execute(
            "UPDATE flashcards SET learning_step = ?2, updated_at = ?3 WHERE id = ?1",
            params![
                trimmed_id,
                outcome.next_learning_step.map(i64::from),
                now_ms
            ],
        )?;

        tx.execute(
            "INSERT INTO fsrs_state (card_id, stability, difficulty, due_at, reps, lapses, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(card_id) DO UPDATE SET
               stability = excluded.stability,
               difficulty = excluded.difficulty,
               due_at = excluded.due_at,
               reps = excluded.reps,
               lapses = excluded.lapses,
               updated_at = excluded.updated_at",
            params![
                next.card_id,
                next.stability,
                next.difficulty,
                next.due_at,
                next.reps as i64,
                next.lapses as i64,
                next.updated_at,
            ],
        )?;

        tx.execute(
            "INSERT INTO review_logs (
                card_id, rating, elapsed_days, scheduled_days,
                prev_stability, prev_difficulty, new_stability, new_difficulty,
                desired_retention, reviewed_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                next.card_id,
                i64::from(rating.as_u8()),
                outcome.elapsed_days,
                outcome.scheduled_days,
                prev_fsrs.as_ref().map(|s| s.stability),
                prev_fsrs.as_ref().map(|s| s.difficulty),
                next.stability,
                next.difficulty,
                outcome.desired_retention,
                now_ms,
            ],
        )?;
        let log_id = tx.last_insert_rowid();
        tx.commit()?;

        Ok(SubmitFlashcardReviewResult {
            next_state: next,
            next_learning_step: outcome.next_learning_step,
            requeue_in_session: outcome.requeue_in_session,
            receipt: ReviewReceipt {
                card_id: trimmed_id.to_string(),
                log_id,
                prev_fsrs,
                prev_learning_step,
            },
        })
    }

    pub fn undo_flashcard_review(&self, receipt: &ReviewReceipt) -> Result<(), StorageError> {
        let trimmed = receipt.card_id.trim();
        let flashcard_id = trimmed.strip_prefix(SENSE_CARD_PREFIX).unwrap_or(trimmed);
        if flashcard_id.is_empty() {
            return Err(StorageError::Validation("receipt cardId cannot be empty".into()));
        }
        let fsrs_card_id = sense_card_id(flashcard_id);
        let now = unix_timestamp_millis();

        let mut conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let tx = conn.transaction()?;

        let card_exists: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM flashcards WHERE id = ?1",
                params![flashcard_id],
                |row| row.get(0),
            )
            .optional()?;
        if card_exists.is_none() {
            return Err(StorageError::Validation("flashcard no longer exists".into()));
        }

        let latest_log_id: Option<i64> = tx
            .query_row(
                "SELECT id FROM review_logs WHERE card_id = ?1 ORDER BY id DESC LIMIT 1",
                params![fsrs_card_id],
                |row| row.get(0),
            )
            .optional()?;
        if latest_log_id != Some(receipt.log_id) {
            return Err(StorageError::Validation("review receipt is stale".into()));
        }

        tx.execute(
            "DELETE FROM review_logs WHERE id = ?1 AND card_id = ?2",
            params![receipt.log_id, fsrs_card_id],
        )?;

        match &receipt.prev_fsrs {
            Some(prev) => {
                tx.execute(
                    "INSERT INTO fsrs_state (card_id, stability, difficulty, due_at, reps, lapses, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT(card_id) DO UPDATE SET
                       stability = excluded.stability,
                       difficulty = excluded.difficulty,
                       due_at = excluded.due_at,
                       reps = excluded.reps,
                       lapses = excluded.lapses,
                       updated_at = excluded.updated_at",
                    params![
                        fsrs_card_id,
                        prev.stability,
                        prev.difficulty,
                        prev.due_at,
                        prev.reps as i64,
                        prev.lapses as i64,
                        prev.updated_at,
                    ],
                )?;
            }
            None => {
                tx.execute(
                    "DELETE FROM fsrs_state WHERE card_id = ?1",
                    params![fsrs_card_id],
                )?;
            }
        }

        tx.execute(
            "UPDATE flashcards SET learning_step = ?2, updated_at = ?3 WHERE id = ?1",
            params![
                flashcard_id,
                receipt.prev_learning_step.map(i64::from),
                now
            ],
        )?;

        tx.commit()?;
        Ok(())
    }
}
