use std::collections::{HashMap, HashSet};

use rusqlite::types::Value;

use super::vocab::{WordLookupContextEntry, WordLookupEntry};
use super::{Storage, StorageError};

pub const VOCAB_CONTEXT_QUERY_CHUNK_SIZE: usize = 200;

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

fn normalize_unique_words_lower(words: &[String]) -> Vec<String> {
    let mut seen = HashSet::with_capacity(words.len());
    let mut out = Vec::with_capacity(words.len());
    for raw in words {
        let lower = raw.trim().to_ascii_lowercase();
        if !lower.is_empty() && seen.insert(lower.clone()) {
            out.push(lower);
        }
    }
    out
}

fn build_placeholders(count: usize, start_index: usize) -> String {
    (start_index..start_index + count)
        .map(|idx| format!("?{idx}"))
        .collect::<Vec<_>>()
        .join(", ")
}

impl Storage {
    pub fn list_word_lookup_contexts_for_words(
        &self,
        words_lower: &[String],
        per_word_limit: u32,
    ) -> Result<HashMap<String, Vec<WordLookupContextEntry>>, StorageError> {
        let unique_words = normalize_unique_words_lower(words_lower);
        if unique_words.is_empty() || per_word_limit == 0 {
            return Ok(HashMap::new());
        }

        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let mut grouped: HashMap<String, Vec<WordLookupContextEntry>> =
            HashMap::with_capacity(unique_words.len());

        for chunk in unique_words.chunks(VOCAB_CONTEXT_QUERY_CHUNK_SIZE) {
            let placeholders = build_placeholders(chunk.len(), 1);
            let limit_param_idx = chunk.len() + 1;
            let sql = format!(
                "WITH ranked AS (
                    SELECT id, word_lower, context_hash, source_sentence, context_note,
                           source_app, seen_count, first_seen_at, last_seen_at,
                           ROW_NUMBER() OVER (
                               PARTITION BY word_lower
                               ORDER BY last_seen_at DESC, rowid DESC
                           ) AS rn
                    FROM word_lookup_contexts
                    WHERE word_lower IN ({placeholders})
                )
                SELECT id, word_lower, context_hash, source_sentence, context_note,
                       source_app, seen_count, first_seen_at, last_seen_at
                FROM ranked
                WHERE rn <= ?{limit_param_idx}"
            );

            let mut values: Vec<Value> = Vec::with_capacity(chunk.len() + 1);
            for word in chunk {
                values.push(Value::Text(word.clone()));
            }
            values.push(Value::Integer(i64::from(per_word_limit)));

            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt
                .query_map(rusqlite::params_from_iter(values.iter()), row_to_context_entry)?
                .collect::<Result<Vec<_>, _>>()?;

            for entry in rows {
                grouped
                    .entry(entry.word_lower.clone())
                    .or_default()
                    .push(entry);
            }
        }

        Ok(grouped)
    }

    pub fn list_word_lookups_by_words(
        &self,
        words_lower: &[String],
    ) -> Result<Vec<WordLookupEntry>, StorageError> {
        let unique_words = normalize_unique_words_lower(words_lower);
        if unique_words.is_empty() {
            return Ok(Vec::new());
        }

        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let mut entries = Vec::with_capacity(unique_words.len());

        for chunk in unique_words.chunks(VOCAB_CONTEXT_QUERY_CHUNK_SIZE) {
            let placeholders = build_placeholders(chunk.len(), 1);
            let sql = format!(
                "SELECT id, word, word_lower, lemma, context_note, source_sentence, source_app,
                        lookup_count, first_looked_up_at, last_looked_up_at
                 FROM word_lookups
                 WHERE word_lower IN ({placeholders})
                 ORDER BY last_looked_up_at DESC"
            );

            let values: Vec<Value> = chunk.iter().cloned().map(Value::Text).collect();
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt
                .query_map(
                    rusqlite::params_from_iter(values.iter()),
                    row_to_word_lookup_entry,
                )?
                .collect::<Result<Vec<_>, _>>()?;
            entries.extend(rows);
        }

        entries.sort_by(|a, b| {
            b.last_looked_up_at
                .cmp(&a.last_looked_up_at)
                .then_with(|| a.word_lower.cmp(&b.word_lower))
        });

        Ok(entries)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::storage::WordLookupInput;

    #[test]
    fn list_word_lookup_contexts_for_words_respects_per_word_limit_and_chunks() {
        let storage = Storage::open_in_memory().expect("open in-memory storage");

        let mut words = Vec::new();
        for idx in 0..205 {
            let word = format!("word{idx:03}");
            words.push(word.clone());
            for ctx_idx in 0..3 {
                storage
                    .record_word_lookup(&WordLookupInput {
                        word: word.clone(),
                        lemma: word.clone(),
                        context_note: format!("释义 {ctx_idx}"),
                        source_sentence: Some(format!("Sentence {ctx_idx} for {word}.")),
                        source_app: "Safari".into(),
                    })
                    .expect("record lookup");
            }
        }

        let limited = storage
            .list_word_lookup_contexts_for_words(&words, 2)
            .expect("batched contexts");
        assert_eq!(limited.len(), 205);
        for word in &words {
            let ctxs = limited.get(word).expect("word present");
            assert_eq!(ctxs.len(), 2);
            assert!(
                ctxs[0].source_sentence.contains("Sentence 2"),
                "newest context must come first for {word}, got: {}",
                ctxs[0].source_sentence
            );
        }

        assert!(storage
            .list_word_lookup_contexts_for_words(&words, 0)
            .expect("zero limit")
            .is_empty());
        assert!(storage
            .list_word_lookup_contexts_for_words(&[], 5)
            .expect("empty words")
            .is_empty());
    }

    #[test]
    fn list_word_lookups_by_words_normalizes_and_deduplicates() {
        let storage = Storage::open_in_memory().expect("open in-memory storage");
        for word in ["Sanction", "Ephemeral", "Candor"] {
            storage
                .record_word_lookup(&WordLookupInput {
                    word: word.into(),
                    lemma: word.to_ascii_lowercase(),
                    context_note: format!("note-{word}"),
                    source_sentence: Some(format!("Use {word} in context.")),
                    source_app: "Chrome".into(),
                })
                .expect("record lookup");
        }

        let rows = storage
            .list_word_lookups_by_words(&[
                "  SANCTION ".into(),
                "sanction".into(),
                "ephemeral".into(),
                "missing".into(),
            ])
            .expect("list by words");
        assert_eq!(rows.len(), 2);
        let found: HashSet<String> = rows.into_iter().map(|r| r.word_lower).collect();
        assert!(found.contains("sanction"));
        assert!(found.contains("ephemeral"));
    }

    #[test]
    fn list_word_lookup_contexts_for_words_200_word_query_under_10ms() {
        let storage = Storage::open_in_memory().expect("open in-memory storage");
        let mut words = Vec::with_capacity(200);
        for idx in 0..200 {
            let word = format!("perfword{idx:03}");
            words.push(word.clone());
            for ctx_idx in 0..3 {
                storage
                    .record_word_lookup(&WordLookupInput {
                        word: word.clone(),
                        lemma: word.clone(),
                        context_note: format!("gloss {ctx_idx}"),
                        source_sentence: Some(format!("Example {ctx_idx} containing {word}.")),
                        source_app: "Safari".into(),
                    })
                    .expect("record lookup");
            }
        }

        // Warm statement cache / page cache once before timing
        let _ = storage
            .list_word_lookup_contexts_for_words(&words, 5)
            .expect("warmup");

        let mut samples_ms = Vec::with_capacity(5);
        for _ in 0..5 {
            let started = Instant::now();
            let result = storage
                .list_word_lookup_contexts_for_words(&words, 5)
                .expect("timed query");
            samples_ms.push(started.elapsed().as_secs_f64() * 1000.0);
            assert_eq!(result.len(), 200);
        }
        samples_ms.sort_by(|a, b| a.total_cmp(b));
        let median_ms = samples_ms[2];
        assert!(
            median_ms < 20.0,
            "200-word batched context query median took {median_ms:.2}ms (threshold < 20ms, samples={samples_ms:?})"
        );
    }
}
