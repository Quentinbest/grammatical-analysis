mod queue;

use std::sync::atomic::Ordering;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::fsrs::{
    clamp_desired_retention, sense_card_id, FsrsCardState, IntervalPreview,
    DEFAULT_DESIRED_RETENTION,
};
use super::{
    compute_context_hash, unix_timestamp_millis, ReviewLogEntry, Storage, StorageError,
    CARD_ID_COUNTER, PREF_FSRS_DESIRED_RETENTION,
};

pub const PREF_FLASHCARD_RATING_MODE: &str = "flashcard_rating_mode";
pub const PREF_FLASHCARD_LEARNING_STEPS_ENABLED: &str = "flashcard_learning_steps_enabled";
pub const PREF_FLASHCARD_DAILY_NEW_LIMIT: &str = "flashcard_daily_new_limit";

pub const DEFAULT_FLASHCARD_DAILY_NEW_LIMIT: u32 = 20;
pub const MIN_FLASHCARD_DAILY_NEW_LIMIT: u32 = 1;
pub const MAX_FLASHCARD_DAILY_NEW_LIMIT: u32 = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FlashcardStatus {
    Active,
    Suspended,
}

impl FlashcardStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Suspended => "suspended",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "active" => Some(Self::Active),
            "suspended" => Some(Self::Suspended),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlashcardRatingMode {
    #[serde(rename = "4-key")]
    FourKey,
    #[serde(rename = "2-key")]
    TwoKey,
}

impl FlashcardRatingMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FourKey => "4-key",
            Self::TwoKey => "2-key",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim() {
            "2-key" => Self::TwoKey,
            _ => Self::FourKey,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlashcardSettings {
    pub rating_mode: FlashcardRatingMode,
    pub learning_steps_enabled: bool,
    pub daily_new_limit: u32,
    pub desired_retention: f64,
}

impl Default for FlashcardSettings {
    fn default() -> Self {
        Self {
            rating_mode: FlashcardRatingMode::FourKey,
            learning_steps_enabled: true,
            daily_new_limit: DEFAULT_FLASHCARD_DAILY_NEW_LIMIT,
            desired_retention: DEFAULT_DESIRED_RETENTION,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlashcardEntry {
    pub id: String,
    pub word: String,
    pub word_lower: String,
    pub lemma: String,
    pub pos: String,
    pub phonetic: String,
    pub source_sentence: String,
    pub context_hash: String,
    pub sense_meaning: String,
    pub dict_gloss: String,
    pub source_app: String,
    pub status: FlashcardStatus,
    pub learning_step: Option<u8>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateFlashcardInput {
    pub word: String,
    #[serde(default)]
    pub lemma: String,
    #[serde(default)]
    pub pos: String,
    #[serde(default)]
    pub phonetic: String,
    pub source_sentence: String,
    pub sense_meaning: String,
    #[serde(default)]
    pub dict_gloss: String,
    #[serde(default)]
    pub source_app: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlashcardSenseSummary {
    pub id: String,
    pub pos: String,
    pub sense_meaning: String,
    pub source_sentence: String,
    pub status: FlashcardStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlashcardReviewItem {
    pub card: FlashcardEntry,
    pub fsrs: Option<FsrsCardState>,
    pub intervals: [IntervalPreview; 4],
    pub other_senses: Vec<FlashcardSenseSummary>,
    pub recent_logs: Vec<ReviewLogEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlashcardQueueSummary {
    pub due_count: u64,
    pub learning_count: u64,
    pub new_available_today: u64,
    pub new_reviewed_today: u64,
    pub daily_new_limit: u32,
    pub total_active: u64,
    pub total_suspended: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewReceipt {
    pub card_id: String,
    pub log_id: i64,
    pub prev_fsrs: Option<FsrsCardState>,
    pub prev_learning_step: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitFlashcardReviewResult {
    pub next_state: FsrsCardState,
    pub next_learning_step: Option<u8>,
    pub requeue_in_session: bool,
    pub receipt: ReviewReceipt,
}

pub fn clamp_daily_new_limit(limit: u32) -> u32 {
    limit.clamp(MIN_FLASHCARD_DAILY_NEW_LIMIT, MAX_FLASHCARD_DAILY_NEW_LIMIT)
}

pub(crate) fn row_to_flashcard_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<FlashcardEntry> {
    let status_raw: String = row.get(11)?;
    let status = FlashcardStatus::parse(&status_raw).unwrap_or(FlashcardStatus::Active);
    let learning_step = row
        .get::<_, Option<i64>>(12)?
        .and_then(|v| u8::try_from(v).ok())
        .filter(|v| *v <= 1);
    Ok(FlashcardEntry {
        id: row.get(0)?,
        word: row.get(1)?,
        word_lower: row.get(2)?,
        lemma: row.get(3)?,
        pos: row.get(4)?,
        phonetic: row.get(5)?,
        source_sentence: row.get(6)?,
        context_hash: row.get(7)?,
        sense_meaning: row.get(8)?,
        dict_gloss: row.get(9)?,
        source_app: row.get(10)?,
        status,
        learning_step,
        created_at: row.get(13)?,
        updated_at: row.get(14)?,
    })
}

fn read_pref(conn: &Connection, key: &str) -> Result<Option<String>, StorageError> {
    conn.query_row(
        "SELECT value FROM app_preferences WHERE key = ?1",
        params![key],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .map_err(StorageError::from)
}

pub(super) fn read_flashcard_settings_from_conn(
    conn: &Connection,
) -> Result<FlashcardSettings, StorageError> {
    let rating_mode = read_pref(conn, PREF_FLASHCARD_RATING_MODE)?
        .as_deref()
        .map(FlashcardRatingMode::parse)
        .unwrap_or(FlashcardRatingMode::FourKey);
    let learning_steps_enabled = read_pref(conn, PREF_FLASHCARD_LEARNING_STEPS_ENABLED)?
        .as_deref()
        .map(|v| v.trim() != "0" && !v.trim().eq_ignore_ascii_case("false"))
        .unwrap_or(true);
    let daily_new_limit = read_pref(conn, PREF_FLASHCARD_DAILY_NEW_LIMIT)?
        .as_deref()
        .and_then(|v| v.trim().parse::<u32>().ok())
        .map(clamp_daily_new_limit)
        .unwrap_or(DEFAULT_FLASHCARD_DAILY_NEW_LIMIT);
    let desired_retention = read_pref(conn, PREF_FSRS_DESIRED_RETENTION)?
        .as_deref()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .map(clamp_desired_retention)
        .unwrap_or(DEFAULT_DESIRED_RETENTION);

    Ok(FlashcardSettings {
        rating_mode,
        learning_steps_enabled,
        daily_new_limit,
        desired_retention,
    })
}

impl Storage {
    pub fn create_flashcard(
        &self,
        input: &CreateFlashcardInput,
    ) -> Result<FlashcardEntry, StorageError> {
        let word = input.word.trim();
        let source_sentence = input.source_sentence.trim();
        let sense_meaning = input.sense_meaning.trim();
        if word.is_empty() {
            return Err(StorageError::Validation("flashcard word cannot be empty".into()));
        }
        if source_sentence.is_empty() {
            return Err(StorageError::Validation(
                "flashcard sourceSentence cannot be empty".into(),
            ));
        }
        if sense_meaning.is_empty() {
            return Err(StorageError::Validation(
                "flashcard senseMeaning cannot be empty".into(),
            ));
        }

        let word_lower = word.to_ascii_lowercase();
        let lemma = input.lemma.trim();
        let pos = input.pos.trim();
        let phonetic = input.phonetic.trim();
        let dict_gloss = input.dict_gloss.trim();
        let source_app = input.source_app.trim();
        let context_hash = compute_context_hash(Some(source_sentence));

        let now = unix_timestamp_millis();
        let seq = CARD_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
        let id = format!("fc_{now}_{seq:06}");

        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute(
            "INSERT INTO flashcards (
                id, word, word_lower, lemma, pos, phonetic, source_sentence, context_hash,
                sense_meaning, dict_gloss, source_app, status, learning_step, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'active', NULL, ?12, ?12)",
            params![
                id,
                word,
                word_lower,
                lemma,
                pos,
                phonetic,
                source_sentence,
                context_hash,
                sense_meaning,
                dict_gloss,
                source_app,
                now,
            ],
        )?;

        Ok(FlashcardEntry {
            id,
            word: word.to_string(),
            word_lower,
            lemma: lemma.to_string(),
            pos: pos.to_string(),
            phonetic: phonetic.to_string(),
            source_sentence: source_sentence.to_string(),
            context_hash,
            sense_meaning: sense_meaning.to_string(),
            dict_gloss: dict_gloss.to_string(),
            source_app: source_app.to_string(),
            status: FlashcardStatus::Active,
            learning_step: None,
            created_at: now,
            updated_at: now,
        })
    }

    pub fn update_flashcard_content(
        &self,
        id: &str,
        sense_meaning: &str,
        source_sentence: Option<&str>,
    ) -> Result<FlashcardEntry, StorageError> {
        let trimmed_id = id.trim();
        if trimmed_id.is_empty() {
            return Err(StorageError::Validation("flashcard id cannot be empty".into()));
        }
        let trimmed_meaning = sense_meaning.trim();
        if trimmed_meaning.is_empty() {
            return Err(StorageError::Validation(
                "flashcard senseMeaning cannot be empty".into(),
            ));
        }

        let updated_sentence = match source_sentence {
            Some(raw) => {
                let s = raw.trim();
                if s.is_empty() {
                    return Err(StorageError::Validation(
                        "flashcard sourceSentence cannot be empty".into(),
                    ));
                }
                Some((s.to_string(), compute_context_hash(Some(s))))
            }
            None => None,
        };

        let now = unix_timestamp_millis();
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let changed = match updated_sentence {
            Some((sentence, hash)) => conn.execute(
                "UPDATE flashcards
                 SET sense_meaning = ?2, source_sentence = ?3, context_hash = ?4, updated_at = ?5
                 WHERE id = ?1",
                params![trimmed_id, trimmed_meaning, sentence, hash, now],
            )?,
            None => conn.execute(
                "UPDATE flashcards
                 SET sense_meaning = ?2, updated_at = ?3
                 WHERE id = ?1",
                params![trimmed_id, trimmed_meaning, now],
            )?,
        };
        if changed == 0 {
            return Err(StorageError::Validation(format!(
                "flashcard not found: {trimmed_id}"
            )));
        }
        let entry = conn.query_row(
            "SELECT id, word, word_lower, lemma, pos, phonetic, source_sentence, context_hash,
                    sense_meaning, dict_gloss, source_app, status, learning_step, created_at, updated_at
             FROM flashcards
             WHERE id = ?1",
            params![trimmed_id],
            row_to_flashcard_entry,
        )?;
        Ok(entry)
    }

    pub fn set_flashcard_status(
        &self,
        id: &str,
        status: FlashcardStatus,
    ) -> Result<bool, StorageError> {
        let trimmed_id = id.trim();
        if trimmed_id.is_empty() {
            return Ok(false);
        }
        let now = unix_timestamp_millis();
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let changed = conn.execute(
            "UPDATE flashcards SET status = ?2, updated_at = ?3 WHERE id = ?1",
            params![trimmed_id, status.as_str(), now],
        )?;
        Ok(changed > 0)
    }

    pub fn delete_flashcard(&self, id: &str) -> Result<bool, StorageError> {
        let trimmed_id = id.trim();
        if trimmed_id.is_empty() {
            return Ok(false);
        }
        let fsrs_card_id = sense_card_id(trimmed_id);
        let mut conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let tx = conn.transaction()?;
        let changed = tx.execute("DELETE FROM flashcards WHERE id = ?1", params![trimmed_id])?;
        tx.execute(
            "DELETE FROM fsrs_state WHERE card_id = ?1",
            params![fsrs_card_id],
        )?;
        tx.execute(
            "DELETE FROM review_logs WHERE card_id = ?1",
            params![fsrs_card_id],
        )?;
        tx.commit()?;
        Ok(changed > 0)
    }

    pub fn list_flashcards_for_word(&self, word: &str) -> Result<Vec<FlashcardEntry>, StorageError> {
        let word_lower = word.trim().to_ascii_lowercase();
        if word_lower.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let mut stmt = conn.prepare(
            "SELECT id, word, word_lower, lemma, pos, phonetic, source_sentence, context_hash,
                    sense_meaning, dict_gloss, source_app, status, learning_step, created_at, updated_at
             FROM flashcards
             WHERE word_lower = ?1
             ORDER BY created_at DESC, id DESC",
        )?;
        let rows = stmt.query_map(params![word_lower], row_to_flashcard_entry)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn has_flashcard_with_context(
        &self,
        word_lower: &str,
        context_hash: &str,
    ) -> Result<bool, StorageError> {
        let normalized_word = word_lower.trim().to_ascii_lowercase();
        let normalized_hash = context_hash.trim();
        if normalized_word.is_empty() || normalized_hash.is_empty() {
            return Ok(false);
        }
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let found: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM flashcards WHERE word_lower = ?1 AND context_hash = ?2 LIMIT 1",
                params![normalized_word, normalized_hash],
                |row| row.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    pub fn has_any_flashcard_for_word(&self, word_lower: &str) -> Result<bool, StorageError> {
        let normalized_word = word_lower.trim().to_ascii_lowercase();
        if normalized_word.is_empty() {
            return Ok(false);
        }
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let found: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM flashcards WHERE word_lower = ?1 LIMIT 1",
                params![normalized_word],
                |row| row.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    pub fn find_flashcard_by_word_and_context(
        &self,
        word_lower: &str,
        context_hash: &str,
    ) -> Result<Option<FlashcardEntry>, StorageError> {
        let normalized_word = word_lower.trim().to_ascii_lowercase();
        let normalized_hash = context_hash.trim();
        if normalized_word.is_empty() || normalized_hash.is_empty() {
            return Ok(None);
        }
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.query_row(
            "SELECT id, word, word_lower, lemma, pos, phonetic, source_sentence, context_hash,
                    sense_meaning, dict_gloss, source_app, status, learning_step, created_at, updated_at
             FROM flashcards
             WHERE word_lower = ?1 AND context_hash = ?2
             ORDER BY created_at DESC, id DESC
             LIMIT 1",
            params![normalized_word, normalized_hash],
            row_to_flashcard_entry,
        )
        .optional()
        .map_err(StorageError::from)
    }

    pub fn find_latest_flashcard_for_word(
        &self,
        word_lower: &str,
    ) -> Result<Option<FlashcardEntry>, StorageError> {
        let normalized_word = word_lower.trim().to_ascii_lowercase();
        if normalized_word.is_empty() {
            return Ok(None);
        }
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.query_row(
            "SELECT id, word, word_lower, lemma, pos, phonetic, source_sentence, context_hash,
                    sense_meaning, dict_gloss, source_app, status, learning_step, created_at, updated_at
             FROM flashcards
             WHERE word_lower = ?1
             ORDER BY created_at DESC, id DESC
             LIMIT 1",
            params![normalized_word],
            row_to_flashcard_entry,
        )
        .optional()
        .map_err(StorageError::from)
    }

    pub fn list_all_flashcards(
        &self,
        status: Option<FlashcardStatus>,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<FlashcardEntry>, StorageError> {
        let effective_limit = if limit == 0 { -1i64 } else { i64::from(limit) };
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        if let Some(st) = status {
            let mut stmt = conn.prepare(
                "SELECT id, word, word_lower, lemma, pos, phonetic, source_sentence, context_hash,
                        sense_meaning, dict_gloss, source_app, status, learning_step, created_at, updated_at
                 FROM flashcards
                 WHERE status = ?1
                 ORDER BY created_at DESC, id DESC
                 LIMIT ?2 OFFSET ?3",
            )?;
            let rows = stmt.query_map(
                params![st.as_str(), effective_limit, i64::from(offset)],
                row_to_flashcard_entry,
            )?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(StorageError::from)
        } else {
            let mut stmt = conn.prepare(
                "SELECT id, word, word_lower, lemma, pos, phonetic, source_sentence, context_hash,
                        sense_meaning, dict_gloss, source_app, status, learning_step, created_at, updated_at
                 FROM flashcards
                 ORDER BY created_at DESC, id DESC
                 LIMIT ?1 OFFSET ?2",
            )?;
            let rows = stmt.query_map(
                params![effective_limit, i64::from(offset)],
                row_to_flashcard_entry,
            )?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(StorageError::from)
        }
    }

    pub fn get_flashcard_settings(&self) -> Result<FlashcardSettings, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        read_flashcard_settings_from_conn(&conn)
    }

    pub fn set_flashcard_settings(
        &self,
        settings: &FlashcardSettings,
    ) -> Result<FlashcardSettings, StorageError> {
        let daily_new_limit = clamp_daily_new_limit(settings.daily_new_limit);
        let desired_retention = clamp_desired_retention(settings.desired_retention);
        let learning_flag = if settings.learning_steps_enabled {
            "1"
        } else {
            "0"
        };
        let retention_str = format!("{desired_retention:.4}");

        self.set_preference(PREF_FLASHCARD_RATING_MODE, settings.rating_mode.as_str())?;
        self.set_preference(PREF_FLASHCARD_LEARNING_STEPS_ENABLED, learning_flag)?;
        self.set_preference(PREF_FLASHCARD_DAILY_NEW_LIMIT, &daily_new_limit.to_string())?;
        self.set_preference(PREF_FSRS_DESIRED_RETENTION, &retention_str)?;

        Ok(FlashcardSettings {
            rating_mode: settings.rating_mode,
            learning_steps_enabled: settings.learning_steps_enabled,
            daily_new_limit,
            desired_retention,
        })
    }
}
