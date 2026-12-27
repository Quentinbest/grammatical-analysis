use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{unix_timestamp_millis, Storage, StorageError};

pub const MAX_ANALYSIS_ALTERNATIVES: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedAlternativeParse {
    pub source_hash: String,
    pub primary_hash: String,
    pub provider_id: String,
    pub model: String,
    pub raw_json: String,
    pub created_at: i64,
    pub last_accessed_at: i64,
}

pub fn compute_analysis_hash(text: &str) -> String {
    let normalized = text.trim();
    let mut hasher = Sha256::new();
    hasher.update(normalized.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

pub(crate) fn delete_analysis_alternatives_for_source_conn(
    conn: &Connection,
    source_text: &str,
) -> Result<usize, StorageError> {
    let source_hash = compute_analysis_hash(source_text);
    let deleted = conn.execute(
        "DELETE FROM analysis_alternatives WHERE source_hash = ?1",
        params![source_hash],
    )?;
    Ok(deleted)
}

pub(crate) fn clear_analysis_alternatives_conn(conn: &Connection) -> Result<usize, StorageError> {
    let deleted = conn.execute("DELETE FROM analysis_alternatives", [])?;
    Ok(deleted)
}

impl Storage {
    pub fn get_analysis_alternative(
        &self,
        source_text: &str,
        primary_hash: &str,
        provider_id: &str,
        model: &str,
    ) -> Result<Option<CachedAlternativeParse>, StorageError> {
        let source_hash = compute_analysis_hash(source_text);
        let primary_hash = primary_hash.trim();
        let provider_id = provider_id.trim();
        let model = model.trim();
        if source_text.trim().is_empty() || primary_hash.is_empty() || provider_id.is_empty() {
            return Ok(None);
        }

        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let row = conn
            .query_row(
                "SELECT source_hash, primary_hash, provider_id, model, raw_json, created_at, last_accessed_at
                 FROM analysis_alternatives
                 WHERE source_hash = ?1 AND primary_hash = ?2 AND provider_id = ?3 AND model = ?4",
                params![source_hash, primary_hash, provider_id, model],
                |row| {
                    Ok(CachedAlternativeParse {
                        source_hash: row.get(0)?,
                        primary_hash: row.get(1)?,
                        provider_id: row.get(2)?,
                        model: row.get(3)?,
                        raw_json: row.get(4)?,
                        created_at: row.get(5)?,
                        last_accessed_at: row.get(6)?,
                    })
                },
            )
            .optional()?;

        if let Some(mut entry) = row {
            let now = unix_timestamp_millis();
            conn.execute(
                "UPDATE analysis_alternatives
                 SET last_accessed_at = ?5
                 WHERE source_hash = ?1 AND primary_hash = ?2 AND provider_id = ?3 AND model = ?4",
                params![source_hash, primary_hash, provider_id, model, now],
            )?;
            entry.last_accessed_at = now;
            return Ok(Some(entry));
        }

        Ok(None)
    }

    pub fn put_analysis_alternative(
        &self,
        source_text: &str,
        primary_hash: &str,
        provider_id: &str,
        model: &str,
        raw_json: &str,
    ) -> Result<(), StorageError> {
        let trimmed_source = source_text.trim();
        let trimmed_primary = primary_hash.trim();
        let trimmed_provider = provider_id.trim();
        let trimmed_model = model.trim();
        let trimmed_json = raw_json.trim();
        if trimmed_source.is_empty() {
            return Err(StorageError::Validation("sourceText cannot be empty".into()));
        }
        if trimmed_primary.is_empty() {
            return Err(StorageError::Validation("primaryHash cannot be empty".into()));
        }
        if trimmed_provider.is_empty() {
            return Err(StorageError::Validation("providerId cannot be empty".into()));
        }
        if trimmed_json.is_empty() {
            return Err(StorageError::Validation("rawJson cannot be empty".into()));
        }

        let source_hash = compute_analysis_hash(trimmed_source);
        let now = unix_timestamp_millis();
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute(
            "INSERT INTO analysis_alternatives
             (source_hash, primary_hash, provider_id, model, raw_json, created_at, last_accessed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(source_hash, primary_hash, provider_id, model) DO UPDATE SET
               raw_json = excluded.raw_json,
               last_accessed_at = excluded.last_accessed_at",
            params![
                source_hash,
                trimmed_primary,
                trimmed_provider,
                trimmed_model,
                trimmed_json,
                now,
                now,
            ],
        )?;

        Self::trim_analysis_alternatives_lru(&conn, MAX_ANALYSIS_ALTERNATIVES)?;
        Ok(())
    }

    pub fn delete_analysis_alternatives_for_source(
        &self,
        source_text: &str,
    ) -> Result<usize, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        delete_analysis_alternatives_for_source_conn(&conn, source_text)
    }

    pub fn clear_analysis_alternatives(&self) -> Result<usize, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        clear_analysis_alternatives_conn(&conn)
    }

    fn trim_analysis_alternatives_lru(
        conn: &Connection,
        max_rows: usize,
    ) -> Result<(), StorageError> {
        let count: i64 =
            conn.query_row("SELECT COUNT(*) FROM analysis_alternatives", [], |row| {
                row.get(0)
            })?;
        let excess = (count as usize).saturating_sub(max_rows);
        if excess == 0 {
            return Ok(());
        }
        let mut stmt = conn.prepare(
            "SELECT source_hash, primary_hash, provider_id, model
             FROM analysis_alternatives
             ORDER BY last_accessed_at ASC, created_at ASC
             LIMIT ?1",
        )?;
        let victims = stmt
            .query_map(params![excess as i64], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);

        for (source_hash, primary_hash, provider_id, model) in victims {
            conn.execute(
                "DELETE FROM analysis_alternatives
                 WHERE source_hash = ?1 AND primary_hash = ?2 AND provider_id = ?3 AND model = ?4",
                params![source_hash, primary_hash, provider_id, model],
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analysis_alternatives_put_get_and_key_isolation() {
        let storage = Storage::open_in_memory().expect("open in-memory db");
        let sentence = "I saw the man with the telescope.";
        let payload = r#"{"hasAlternative":true,"explanation":"PP attachment","alternative":null}"#;

        storage
            .put_analysis_alternative(sentence, "p1", "prov-openai", "gpt-6.2-sol", payload)
            .expect("put alt");

        let hit = storage
            .get_analysis_alternative(sentence, "p1", "prov-openai", "gpt-6.2-sol")
            .expect("get alt")
            .expect("expected cache hit");
        assert_eq!(hit.raw_json, payload);
        assert_eq!(hit.source_hash, compute_analysis_hash(sentence));

        // Different primary_hash or model must miss
        assert!(storage
            .get_analysis_alternative(sentence, "p2", "prov-openai", "gpt-6.2-sol")
            .unwrap()
            .is_none());
        assert!(storage
            .get_analysis_alternative(sentence, "p1", "prov-openai", "other-model")
            .unwrap()
            .is_none());
    }

    #[test]
    fn analysis_alternatives_enforces_lru_cap_at_500_rows() {
        let storage = Storage::open_in_memory().expect("open in-memory db");
        {
            let conn = storage.conn.lock().expect("lock");
            for i in 0..500i64 {
                let source_hash = compute_analysis_hash(&format!("Sentence {i}."));
                conn.execute(
                    "INSERT INTO analysis_alternatives
                     (source_hash, primary_hash, provider_id, model, raw_json, created_at, last_accessed_at)
                     VALUES (?1, 'p1', 'prov-1', 'model-1', '{}', ?2, ?2)",
                    params![source_hash, 1_000 + i],
                )
                .expect("seed row");
            }
        }

        // Touch Sentence 0 so it becomes most recently accessed and survives eviction
        let touched = storage
            .get_analysis_alternative("Sentence 0.", "p1", "prov-1", "model-1")
            .expect("touch row 0");
        assert!(touched.is_some());

        // Insert two more rows via put_analysis_alternative -> should evict Sentence 1 and Sentence 2
        storage
            .put_analysis_alternative("Sentence 500.", "p1", "prov-1", "model-1", "{}")
            .expect("put 500");
        storage
            .put_analysis_alternative("Sentence 501.", "p1", "prov-1", "model-1", "{}")
            .expect("put 501");

        let total: i64 = storage
            .with_conn(|conn| {
                Ok(conn.query_row("SELECT COUNT(*) FROM analysis_alternatives", [], |r| r.get(0))?)
            })
            .expect("count rows");
        assert_eq!(total as usize, MAX_ANALYSIS_ALTERNATIVES);

        assert!(
            storage
                .get_analysis_alternative("Sentence 0.", "p1", "prov-1", "model-1")
                .unwrap()
                .is_some(),
            "LRU-touched Sentence 0 must survive"
        );
        assert!(
            storage
                .get_analysis_alternative("Sentence 1.", "p1", "prov-1", "model-1")
                .unwrap()
                .is_none(),
            "oldest untouched Sentence 1 must be evicted"
        );
        assert!(
            storage
                .get_analysis_alternative("Sentence 2.", "p1", "prov-1", "model-1")
                .unwrap()
                .is_none(),
            "second-oldest untouched Sentence 2 must be evicted"
        );
    }
}
