use std::sync::atomic::Ordering;

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::alternatives::{
    clear_analysis_alternatives_conn, delete_analysis_alternatives_for_source_conn,
};
use super::{unix_timestamp_millis, Storage, StorageError, CARD_ID_COUNTER};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntryInput {
    pub source_text: String,
    pub provider_id: String,
    pub action_id: String,
    pub raw_json: String,
    pub latency_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: String,
    pub source_text: String,
    pub provider_id: String,
    pub action_id: String,
    pub raw_json: String,
    pub latency_ms: u64,
    pub created_at: i64,
}

impl Storage {
    pub fn save_history(&self, entry: &HistoryEntryInput) -> Result<String, StorageError> {
        if entry.source_text.trim().is_empty() {
            return Err(StorageError::Validation("sourceText cannot be empty".into()));
        }
        let created_at = unix_timestamp_millis();
        let seq = CARD_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
        let id = format!("card-{created_at}-{seq:06}");

        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute(
            "INSERT INTO history (id, source_text, provider_id, action_id, raw_json, latency_ms, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id,
                entry.source_text,
                entry.provider_id,
                entry.action_id,
                entry.raw_json,
                entry.latency_ms as i64,
                created_at
            ],
        )?;
        Ok(id)
    }

    pub fn list_history(&self, limit: u32, offset: u32) -> Result<Vec<HistoryEntry>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let mut stmt = conn.prepare(
            "SELECT id, source_text, provider_id, action_id, raw_json, latency_ms, created_at
             FROM history
             ORDER BY created_at DESC, rowid DESC
             LIMIT ?1 OFFSET ?2",
        )?;
        let rows = stmt.query_map(params![i64::from(limit), i64::from(offset)], |row| {
            Ok(HistoryEntry {
                id: row.get(0)?,
                source_text: row.get(1)?,
                provider_id: row.get(2)?,
                action_id: row.get(3)?,
                raw_json: row.get(4)?,
                latency_ms: row.get::<_, i64>(5)?.max(0) as u64,
                created_at: row.get(6)?,
            })
        })?;

        let mut entries = Vec::new();
        for row in rows {
            entries.push(row?);
        }
        Ok(entries)
    }

    pub fn delete_history(&self, id: &str) -> Result<bool, StorageError> {
        let trimmed = id.trim();
        if trimmed.is_empty() {
            return Ok(false);
        }
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let source_text: Option<String> = conn
            .query_row(
                "SELECT source_text FROM history WHERE id = ?1",
                params![trimmed],
                |row| row.get(0),
            )
            .optional()?;
        let Some(source_text) = source_text else {
            return Ok(false);
        };
        let deleted = conn.execute("DELETE FROM history WHERE id = ?1", params![trimmed])?;
        if deleted > 0 {
            let deleted_hash = super::alternatives::compute_analysis_hash(&source_text);
            let mut stmt = conn.prepare("SELECT source_text FROM history")?;
            let remaining_rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
            let mut still_referenced = false;
            for row in remaining_rows {
                if super::alternatives::compute_analysis_hash(&row?) == deleted_hash {
                    still_referenced = true;
                    break;
                }
            }
            drop(stmt);
            if !still_referenced {
                let _ = delete_analysis_alternatives_for_source_conn(&conn, &source_text)?;
            }
        }
        Ok(deleted > 0)
    }

    pub fn clear_history(&self) -> Result<usize, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let deleted = conn.execute("DELETE FROM history", [])?;
        let _ = clear_analysis_alternatives_conn(&conn)?;
        Ok(deleted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn history_crud_and_pagination_round_trip() {
        let storage = Storage::open_in_memory().expect("open storage");

        let first_id = storage
            .save_history(&HistoryEntryInput {
                source_text: "The book Maya recommended won a prize.".into(),
                provider_id: "prov-ollama".into(),
                action_id: "act-english-structure".into(),
                raw_json: "{\"meaning\":\"玛雅推荐的书获奖了。\"}".into(),
                latency_ms: 340,
            })
            .expect("save first history");
        let second_id = storage
            .save_history(&HistoryEntryInput {
                source_text: "While walking home, the rain started.".into(),
                provider_id: "prov-openai".into(),
                action_id: "act-english-structure".into(),
                raw_json: "{\"meaning\":\"走回家时下雨了。\"}".into(),
                latency_ms: 510,
            })
            .expect("save second history");

        let history = storage.list_history(10, 0).expect("list history");
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].id, second_id);
        assert_eq!(history[1].id, first_id);
        assert_eq!(history[0].latency_ms, 510);

        let paged = storage.list_history(1, 1).expect("paged history");
        assert_eq!(paged.len(), 1);
        assert_eq!(paged[0].id, first_id);
    }

    #[test]
    fn history_query_benchmark_1000_rows_under_15ms_p95() {
        let storage = Storage::open_in_memory().expect("open benchmark db");
        {
            let conn = storage.conn.lock().expect("lock conn");
            let tx = conn.unchecked_transaction().expect("begin tx");
            {
                let mut stmt = tx
                    .prepare(
                        "INSERT INTO history (id, source_text, provider_id, action_id, raw_json, latency_ms, created_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    )
                    .expect("prepare bulk insert");
                for i in 0..1000i64 {
                    let id = format!("card-bench-{i:04}");
                    let source = format!(
                        "The research paper that the committee reviewed in session {i} changed our understanding."
                    );
                    let payload = format!(
                        "{{\"kind\":\"structured\",\"sourceText\":\"{source}\",\"meaning\":\"第 {i} 篇论文改变了我们的理解。\",\"parts\":[],\"recombination\":\"主干 + 定语从句\",\"caveatNote\":null,\"bookRef\":null}}"
                    );
                    stmt.execute(params![
                        id,
                        source,
                        "prov-ollama",
                        "act-english-structure",
                        payload,
                        250 + (i % 400),
                        1_700_000_000_000i64 + i * 1000
                    ])
                    .expect("insert benchmark row");
                }
            }
            tx.commit().expect("commit 1000 rows");
        }

        let warm = storage.list_history(50, 0).expect("warm-up query");
        assert_eq!(warm.len(), 50);
        assert_eq!(warm[0].id, "card-bench-0999");

        let mut samples_ms = Vec::with_capacity(20);
        for run in 0..20u32 {
            let offset = (run % 10) * 20;
            let started = Instant::now();
            let rows = storage.list_history(50, offset).expect("benchmark query");
            let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
            assert_eq!(rows.len(), 50);
            samples_ms.push(elapsed_ms);
        }

        samples_ms.sort_by(|a, b| a.total_cmp(b));
        let min_ms = samples_ms[0];
        let p50_ms = samples_ms[samples_ms.len() / 2];
        let p95_idx = ((samples_ms.len() as f64) * 0.95).ceil() as usize - 1;
        let p95_ms = samples_ms[p95_idx.min(samples_ms.len() - 1)];
        let max_ms = *samples_ms.last().unwrap();

        println!(
            "[bench] history 1000-row query (20 runs): min={min_ms:.3}ms p50={p50_ms:.3}ms p95={p95_ms:.3}ms max={max_ms:.3}ms"
        );
        assert!(
            p95_ms <= 15.0,
            "1000-row history query p95 {p95_ms:.3}ms exceeded 15.0ms threshold"
        );
    }

    #[test]
    fn list_history_preserves_newest_first_order_within_same_millisecond() {
        let storage = Storage::open_in_memory().expect("in-memory db");
        let mut saved_ids = Vec::new();
        for i in 1..=15 {
            let id = storage
                .save_history(&HistoryEntryInput {
                    source_text: format!("Sentence {i}."),
                    provider_id: "prov-ollama".into(),
                    action_id: "act-english-structure".into(),
                    raw_json: "{}".into(),
                    latency_ms: i,
                })
                .expect("save history");
            saved_ids.push(id);
        }

        let listed = storage.list_history(20, 0).expect("list history");
        let listed_ids: Vec<String> = listed.into_iter().map(|e| e.id).collect();
        let expected_ids: Vec<String> = saved_ids.into_iter().rev().collect();
        assert_eq!(listed_ids, expected_ids);
    }

    #[test]
    fn delete_and_clear_history_prune_analysis_alternatives() {
        let storage = Storage::open_in_memory().expect("in-memory db");
        let s1 = "I saw the man with the telescope.";
        let s2 = "Visiting relatives can be annoying.";

        let id1a = storage
            .save_history(&HistoryEntryInput {
                source_text: s1.into(),
                provider_id: "prov-openai".into(),
                action_id: "act-english-structure".into(),
                raw_json: "{}".into(),
                latency_ms: 100,
            })
            .expect("save s1a");
        let id1b = storage
            .save_history(&HistoryEntryInput {
                source_text: s1.into(),
                provider_id: "prov-openai".into(),
                action_id: "act-english-structure".into(),
                raw_json: "{}".into(),
                latency_ms: 110,
            })
            .expect("save s1b");
        let _id2 = storage
            .save_history(&HistoryEntryInput {
                source_text: s2.into(),
                provider_id: "prov-openai".into(),
                action_id: "act-english-structure".into(),
                raw_json: "{}".into(),
                latency_ms: 120,
            })
            .expect("save s2");

        storage
            .put_analysis_alternative(s1, "p1", "prov-openai", "gpt-6.2-sol", r#"{"hasAlternative":false,"explanation":"none","alternative":null}"#)
            .expect("cache s1");
        storage
            .put_analysis_alternative(s2, "p2", "prov-openai", "gpt-6.2-sol", r#"{"hasAlternative":false,"explanation":"none","alternative":null}"#)
            .expect("cache s2");

        // Deleting one of two history rows for s1 keeps s1's cached alternative
        assert!(storage.delete_history(&id1a).expect("delete s1a"));
        assert!(storage
            .get_analysis_alternative(s1, "p1", "prov-openai", "gpt-6.2-sol")
            .unwrap()
            .is_some());

        // Deleting the last history row for s1 prunes s1's cached alternative but preserves s2
        assert!(storage.delete_history(&id1b).expect("delete s1b"));
        assert!(storage
            .get_analysis_alternative(s1, "p1", "prov-openai", "gpt-6.2-sol")
            .unwrap()
            .is_none());
        assert!(storage
            .get_analysis_alternative(s2, "p2", "prov-openai", "gpt-6.2-sol")
            .unwrap()
            .is_some());

        // Clearing history prunes remaining cached alternatives
        assert_eq!(storage.clear_history().expect("clear history"), 1);
        assert!(storage
            .get_analysis_alternative(s2, "p2", "prov-openai", "gpt-6.2-sol")
            .unwrap()
            .is_none());
    }
}
