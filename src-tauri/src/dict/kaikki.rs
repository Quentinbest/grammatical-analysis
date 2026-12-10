use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::{downloader, open_readonly_dict, DictError, DictStatus};

pub const DEFAULT_KAIKKI_FILENAME: &str = "kaikki-en.db";
pub const KAIKKI_DOWNLOAD_PROGRESS_EVENT: &str = "dict://kaikki-download-progress";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KaikkiSense {
    pub pos: String,
    pub gloss: String,
    #[serde(default)]
    pub examples: Vec<String>,
    #[serde(default)]
    pub synonyms: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KaikkiDictEntry {
    pub word: String,
    pub ipa: String,
    pub etymology: String,
    pub senses: Vec<KaikkiSense>,
}

pub struct KaikkiManager {
    db_path: PathBuf,
    conn: RwLock<Option<Mutex<Connection>>>,
    status: RwLock<DictStatus>,
    download_lock: tokio::sync::Mutex<()>,
}

impl KaikkiManager {
    pub fn new(db_path: PathBuf) -> Self {
        let initial_status = inspect_kaikki_disk_status(&db_path);
        Self {
            db_path,
            conn: RwLock::new(None),
            status: RwLock::new(initial_status),
            download_lock: tokio::sync::Mutex::new(()),
        }
    }

    pub fn status(&self) -> DictStatus {
        let current = self
            .status
            .read()
            .map(|g| g.clone())
            .unwrap_or(DictStatus::Missing);
        match &current {
            DictStatus::Downloading { .. } => return current,
            DictStatus::Ready { size_bytes, .. } => {
                if let Ok(meta) = std::fs::metadata(&self.db_path) {
                    if meta.is_file() && meta.len() == *size_bytes {
                        return current;
                    }
                }
            }
            DictStatus::Missing | DictStatus::Error { .. } => {}
        }
        let disk = inspect_kaikki_disk_status(&self.db_path);
        if let Ok(mut guard) = self.status.write() {
            if !matches!(*guard, DictStatus::Downloading { .. }) {
                *guard = disk.clone();
            }
        }
        disk
    }

    pub fn lookup(&self, raw_word: &str) -> Result<Option<KaikkiDictEntry>, DictError> {
        let trimmed = raw_word.trim();
        if trimmed.is_empty() || !self.db_path.is_file() {
            return Ok(None);
        }
        self.ensure_open()?;
        let guard = self.conn.read().map_err(|_| DictError::LockPoisoned)?;
        let Some(conn_mutex) = guard.as_ref() else {
            return Ok(None);
        };
        let conn = conn_mutex.lock().map_err(|_| DictError::LockPoisoned)?;
        let lower = trimmed.to_ascii_lowercase();
        let row = conn
            .query_row(
                "SELECT word, ipa, etymology, senses_json
                 FROM entries
                 WHERE word_lower = ?1
                 LIMIT 1",
                params![lower],
                |r| {
                    let word: String = r.get(0)?;
                    let ipa: String = r.get(1)?;
                    let etymology: String = r.get(2)?;
                    let senses_json: String = r.get(3)?;
                    Ok((word, ipa, etymology, senses_json))
                },
            )
            .optional()?;
        let Some((word, ipa, etymology, senses_json)) = row else {
            return Ok(None);
        };
        let senses: Vec<KaikkiSense> = serde_json::from_str(&senses_json).unwrap_or_default();
        Ok(Some(KaikkiDictEntry {
            word,
            ipa,
            etymology,
            senses,
        }))
    }

    pub async fn download_from_url<F>(
        &self,
        client: &reqwest::Client,
        url: &str,
        expected_sha256: &str,
        mut on_progress: F,
    ) -> Result<DictStatus, DictError>
    where
        F: FnMut(DictStatus) + Send,
    {
        let _dl_guard = self.download_lock.lock().await;
        let current_disk = inspect_kaikki_disk_status(&self.db_path);
        if matches!(current_disk, DictStatus::Ready { .. }) {
            self.set_status(current_disk.clone());
            on_progress(current_disk.clone());
            return Ok(current_disk);
        }

        let starting = DictStatus::Downloading {
            downloaded_bytes: 0,
            total_bytes: None,
        };
        self.set_status(starting.clone());
        on_progress(starting);

        let result = downloader::download_and_install_gzip_db(
            client,
            url,
            expected_sha256,
            &self.db_path,
            |downloaded_bytes, total_bytes| {
                let st = DictStatus::Downloading {
                    downloaded_bytes,
                    total_bytes,
                };
                self.set_status(st.clone());
                on_progress(st);
            },
        )
        .await;

        match result {
            Ok(()) => {
                if let Ok(mut guard) = self.conn.write() {
                    *guard = None;
                }
                let ready = inspect_kaikki_disk_status(&self.db_path);
                self.set_status(ready.clone());
                on_progress(ready.clone());
                Ok(ready)
            }
            Err(err) => {
                let err_status = DictStatus::Error {
                    message: err.to_string(),
                };
                self.set_status(err_status.clone());
                on_progress(err_status);
                Err(err)
            }
        }
    }

    fn set_status(&self, next: DictStatus) {
        if let Ok(mut guard) = self.status.write() {
            *guard = next;
        }
    }

    fn ensure_open(&self) -> Result<(), DictError> {
        {
            let guard = self.conn.read().map_err(|_| DictError::LockPoisoned)?;
            if guard.is_some() {
                return Ok(());
            }
        }
        let mut guard = self.conn.write().map_err(|_| DictError::LockPoisoned)?;
        if guard.is_none() {
            let conn = open_readonly_dict(&self.db_path)?;
            *guard = Some(Mutex::new(conn));
        }
        Ok(())
    }
}

fn inspect_kaikki_disk_status(db_path: &Path) -> DictStatus {
    let Ok(meta) = std::fs::metadata(db_path) else {
        return DictStatus::Missing;
    };
    if !meta.is_file() || meta.len() == 0 {
        return DictStatus::Missing;
    }
    let validated = open_readonly_dict(db_path).ok().and_then(|conn| {
        let count_str: String = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'entry_count'",
                [],
                |row| row.get(0),
            )
            .ok()?;
        let count = count_str.parse::<u64>().ok()?;
        (count > 0).then_some(count)
    });
    match validated {
        Some(entry_count) => DictStatus::Ready {
            entry_count,
            size_bytes: meta.len(),
        },
        None => DictStatus::Missing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_up_kaikki_entry_with_senses_etymology_and_handles_missing_db() {
        let dir = std::env::temp_dir().join(format!("ga-kaikki-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("kaikki-en.db");

        let mgr_missing = KaikkiManager::new(db_path.clone());
        assert_eq!(mgr_missing.status(), DictStatus::Missing);
        assert!(mgr_missing.lookup("sanction").unwrap().is_none());

        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE entries (
                word_lower TEXT PRIMARY KEY NOT NULL,
                word TEXT NOT NULL,
                ipa TEXT NOT NULL DEFAULT '',
                etymology TEXT NOT NULL DEFAULT '',
                senses_json TEXT NOT NULL DEFAULT '[]'
             ) WITHOUT ROWID;
             CREATE TABLE meta (
                key TEXT PRIMARY KEY NOT NULL,
                value TEXT NOT NULL
             ) WITHOUT ROWID;",
        )
        .unwrap();
        let senses = serde_json::to_string(&vec![KaikkiSense {
            pos: "verb".into(),
            gloss: "To give official authorization or approval to.".into(),
            examples: vec!["The board refused to sanction the overrun.".into()],
            synonyms: vec!["approve".into(), "authorize".into()],
        }])
        .unwrap();
        conn.execute(
            "INSERT INTO entries (word_lower, word, ipa, etymology, senses_json)
             VALUES ('sanction', 'sanction', '/ˈsæŋk.ʃən/', 'From Latin sanctio.', ?1)",
            params![senses],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('schema_version', '1'), ('entry_count', '1')",
            [],
        )
        .unwrap();
        drop(conn);

        let mgr = KaikkiManager::new(db_path);
        assert!(matches!(mgr.status(), DictStatus::Ready { entry_count: 1, .. }));
        let hit = mgr.lookup("Sanction").unwrap().expect("kaikki hit");
        assert_eq!(hit.ipa, "/ˈsæŋk.ʃən/");
        assert_eq!(hit.etymology, "From Latin sanctio.");
        assert_eq!(hit.senses.len(), 1);
        assert_eq!(hit.senses[0].synonyms, vec!["approve", "authorize"]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
