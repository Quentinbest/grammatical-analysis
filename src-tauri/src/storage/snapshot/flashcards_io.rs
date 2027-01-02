use rusqlite::{params, Connection, OptionalExtension};

use crate::storage::flashcards::{row_to_flashcard_entry, FlashcardEntry};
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
) -> Result<(usize, usize), StorageError> {
    let mut applied = 0usize;
    let mut skipped = 0usize;

    for card in flashcards {
        let existing_updated: Option<i64> = conn
            .query_row(
                "SELECT updated_at FROM flashcards WHERE id = ?1",
                params![card.id],
                |row| row.get(0),
            )
            .optional()?;
        match existing_updated {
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
            Some(cur_updated) => {
                if card.updated_at > cur_updated {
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
                            card.learning_step.map(i64::from),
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
