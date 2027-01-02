use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension};

use crate::storage::flashcards::{row_to_flashcard_entry, FlashcardEntry};
use crate::storage::fsrs::{sense_card_id, FsrsCardState};
use crate::storage::StorageError;

pub(super) fn read_flashcards_from_conn(conn: &Connection) -> Result<Vec<FlashcardEntry>, StorageError> {
    let mut flashcards = Vec::new();
    let mut stmt = conn.prepare(
        "SELECT id, word, word_lower, lemma, pos, phonetic, source_sentence, context_hash,
                sense_meaning, dict_gloss, source_app, status, learning_step, created_at, updated_at
         FROM flashcards
         ORDER BY created_at ASC, id ASC",
    )?;
    let rows = stmt.query_map([], row_to_flashcard_entry)?;
    for row in rows {
        flashcards.push(row?);
    }
    Ok(flashcards)
}

pub(super) fn apply_flashcards_tx(
    conn: &Connection,
    flashcards: &[FlashcardEntry],
    incoming_fsrs: &[FsrsCardState],
) -> Result<(usize, usize), StorageError> {
    let mut incoming_fsrs_map: HashMap<&str, (i64, u64)> = HashMap::new();
    for state in incoming_fsrs {
        let entry = incoming_fsrs_map
            .entry(state.card_id.as_str())
            .or_insert((state.updated_at, state.reps));
        if (state.updated_at, state.reps) > *entry {
            *entry = (state.updated_at, state.reps);
        }
    }

    let mut applied = 0usize;
    let mut skipped = 0usize;

    for card in flashcards {
        let existing: Option<(i64, Option<i64>)> = conn
            .query_row(
                "SELECT updated_at, learning_step FROM flashcards WHERE id = ?1",
                params![card.id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        match existing {
            None => {
                conn.execute(
                    "INSERT INTO flashcards (
                        id, word, word_lower, lemma, pos, phonetic, source_sentence, context_hash,
                        sense_meaning, dict_gloss, source_app, status, learning_step, created_at, updated_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                    params![
                        card.id,
                        card.word,
                        card.word_lower,
                        card.lemma,
                        card.pos,
                        card.phonetic,
                        card.source_sentence,
                        card.context_hash,
                        card.sense_meaning,
                        card.dict_gloss,
                        card.source_app,
                        card.status.as_str(),
                        card.learning_step.map(i64::from),
                        card.created_at,
                        card.updated_at,
                    ],
                )?;
                applied += 1;
            }
            Some((cur_updated, cur_learning_step)) => {
                if card.updated_at > cur_updated {
                    let fsrs_id = sense_card_id(&card.id);
                    let local_fsrs: Option<(i64, u64)> = conn
                        .query_row(
                            "SELECT updated_at, reps FROM fsrs_state WHERE card_id = ?1",
                            params![fsrs_id],
                            |row| Ok((row.get(0)?, row.get::<_, i64>(1)?.max(0) as u64)),
                        )
                        .optional()?;
                    let should_overwrite_learning_step =
                        match (local_fsrs, incoming_fsrs_map.get(fsrs_id.as_str())) {
                            (None, _) => true,
                            (Some(local), Some(&incoming)) => incoming > local,
                            (Some(_), None) => false,
                        };
                    let next_learning_step = if should_overwrite_learning_step {
                        card.learning_step.map(i64::from)
                    } else {
                        cur_learning_step
                    };
                    conn.execute(
                        "UPDATE flashcards
                         SET word = ?2, word_lower = ?3, lemma = ?4, pos = ?5, phonetic = ?6,
                             source_sentence = ?7, context_hash = ?8, sense_meaning = ?9,
                             dict_gloss = ?10, source_app = ?11, status = ?12,
                             learning_step = ?13, updated_at = ?14
                         WHERE id = ?1",
                        params![
                            card.id,
                            card.word,
                            card.word_lower,
                            card.lemma,
                            card.pos,
                            card.phonetic,
                            card.source_sentence,
                            card.context_hash,
                            card.sense_meaning,
                            card.dict_gloss,
                            card.source_app,
                            card.status.as_str(),
                            next_learning_step,
                            card.updated_at,
                        ],
                    )?;
                    applied += 1;
                } else {
                    skipped += 1;
                }
            }
        }
    }

    Ok((applied, skipped))
}
