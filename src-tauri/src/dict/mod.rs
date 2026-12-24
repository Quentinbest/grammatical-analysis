pub mod downloader;
pub mod kaikki;
pub mod mdict;
pub mod morphology;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};

use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};

pub use downloader::{DEFAULT_DICT_FILENAME, DEFAULT_DICT_SHA256, DEFAULT_DICT_URL};

#[derive(Debug, thiserror::Error)]
pub enum DictError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("http error: {0}")]
    Http(String),
    #[error("checksum mismatch: expected {expected}, got {actual}")]
    ChecksumMismatch { expected: String, actual: String },
    #[error("invalid dictionary database: {0}")]
    InvalidDatabase(String),
    #[error("dictionary lock poisoned")]
    LockPoisoned,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum DictStatus {
    #[serde(rename_all = "camelCase")]
    Ready { entry_count: u64, size_bytes: u64 },
    Missing,
    #[serde(rename_all = "camelCase")]
    Downloading {
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
    },
    #[serde(rename_all = "camelCase")]
    Error { message: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfflineDictEntry {
    pub word: String,
    pub matched_lemma: Option<String>,
    pub phonetic: String,
    pub translation: String,
    #[serde(default)]
    pub definition: String,
    #[serde(default)]
    pub exchange: String,
    pub pos: String,
    pub collins: i32,
    pub oxford: bool,
    pub tag: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum OfflineLookupOutcome {
    #[serde(rename_all = "camelCase")]
    Hit { entry: OfflineDictEntry },
    NotFound,
    DictionaryNotInstalled,
}

pub struct DictManager {
    db_path: PathBuf,
    conn: RwLock<Option<Mutex<Connection>>>,
    status: RwLock<DictStatus>,
    download_lock: tokio::sync::Mutex<()>,
}

impl DictManager {
    pub fn new(db_path: PathBuf) -> Self {
        let initial_status = inspect_disk_status(&db_path);
        Self {
            db_path,
            conn: RwLock::new(None),
            status: RwLock::new(initial_status),
            download_lock: tokio::sync::Mutex::new(()),
        }
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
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
        let disk = inspect_disk_status(&self.db_path);
        if let Ok(mut guard) = self.status.write() {
            if !matches!(*guard, DictStatus::Downloading { .. }) {
                *guard = disk.clone();
            }
        }
        disk
    }

    pub fn lookup(&self, raw_word: &str) -> Result<OfflineLookupOutcome, DictError> {
        let trimmed = raw_word.trim();
        if trimmed.is_empty() {
            return Ok(OfflineLookupOutcome::NotFound);
        }
        if !self.db_path.is_file() {
            return Ok(OfflineLookupOutcome::DictionaryNotInstalled);
        }

        self.ensure_open()?;
        let guard = self.conn.read().map_err(|_| DictError::LockPoisoned)?;
        let Some(conn_mutex) = guard.as_ref() else {
            return Ok(OfflineLookupOutcome::DictionaryNotInstalled);
        };
        let conn = conn_mutex.lock().map_err(|_| DictError::LockPoisoned)?;
        let lower = trimmed.to_ascii_lowercase();

        if let Some(entry) = query_exact(&conn, &lower, None)? {
            return Ok(OfflineLookupOutcome::Hit { entry });
        }

        if let Some(entry) = query_via_word_forms(&conn, &lower)? {
            return Ok(OfflineLookupOutcome::Hit { entry });
        }

        for candidate in morphology::generate_lemma_candidates(&lower) {
            if let Some(entry) = query_exact(&conn, &candidate, Some(candidate.clone()))? {
                return Ok(OfflineLookupOutcome::Hit { entry });
            }
        }

        for candidate in generate_suffix_candidates(&lower) {
            if let Some(entry) = query_exact(&conn, &candidate, Some(candidate.clone()))? {
                return Ok(OfflineLookupOutcome::Hit { entry });
            }
        }

        Ok(OfflineLookupOutcome::NotFound)
    }

    pub fn resolve_lemma_candidates(&self, raw_word: &str) -> Vec<String> {
        let lower = raw_word.trim().to_ascii_lowercase();
        let mut out = Vec::new();
        if lower.is_empty() {
            return out;
        }
        if self.db_path.is_file() && self.ensure_open().is_ok() {
            if let Ok(guard) = self.conn.read() {
                if let Some(conn_mutex) = guard.as_ref() {
                    if let Ok(conn) = conn_mutex.lock() {
                        if let Ok(Some(entry)) = query_via_word_forms(&conn, &lower) {
                            let lemma = entry.word.trim().to_ascii_lowercase();
                            if !lemma.is_empty() && lemma != lower && !out.contains(&lemma) {
                                out.push(lemma);
                            }
                        }
                        if let Ok(Some(entry)) = query_exact(&conn, &lower, None) {
                            for lemma in morphology::parse_ecdict_exchange_lemmas(&entry.exchange) {
                                if lemma != lower && !out.contains(&lemma) {
                                    out.push(lemma);
                                }
                            }
                        }
                    }
                }
            }
        }
        for candidate in morphology::generate_lemma_candidates(&lower) {
            if !out.contains(&candidate) {
                out.push(candidate);
            }
        }
        out
    }

    pub async fn ensure_downloaded<F>(
        &self,
        client: &reqwest::Client,
        on_progress: F,
    ) -> Result<DictStatus, DictError>
    where
        F: FnMut(DictStatus) + Send,
    {
        self.download_from_url(client, DEFAULT_DICT_URL, DEFAULT_DICT_SHA256, on_progress)
            .await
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

        let current_disk = inspect_disk_status(&self.db_path);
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
                let ready = inspect_disk_status(&self.db_path);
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

pub(crate) fn open_readonly_dict(path: &Path) -> Result<Connection, DictError> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.execute_batch(
        "PRAGMA query_only = ON;
         PRAGMA cache_size = -2000;
         PRAGMA mmap_size = 33554432;",
    )?;
    Ok(conn)
}

fn inspect_disk_status(db_path: &Path) -> DictStatus {
    let Ok(meta) = std::fs::metadata(db_path) else {
        return DictStatus::Missing;
    };
    if !meta.is_file() || meta.len() == 0 {
        return DictStatus::Missing;
    }
    let validated = open_readonly_dict(db_path).ok().and_then(|conn| {
        let schema_ver: String = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .ok()?;
        if schema_ver.trim().is_empty() {
            return None;
        }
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

fn query_exact(
    conn: &Connection,
    word_lower: &str,
    matched_lemma: Option<String>,
) -> Result<Option<OfflineDictEntry>, DictError> {
    let row = conn
        .query_row(
            "SELECT word, phonetic, translation, definition, exchange, pos, collins, oxford, tag
             FROM entries
             WHERE word_lower = ?1
             LIMIT 1",
            params![word_lower],
            |row| {
                Ok(OfflineDictEntry {
                    word: row.get(0)?,
                    matched_lemma: matched_lemma.clone(),
                    phonetic: row.get(1)?,
                    translation: row.get(2)?,
                    definition: row.get(3)?,
                    exchange: row.get(4)?,
                    pos: row.get(5)?,
                    collins: row.get(6)?,
                    oxford: row.get::<_, i32>(7)? != 0,
                    tag: row.get(8)?,
                })
            },
        )
        .optional()?;
    Ok(row)
}

fn query_via_word_forms(
    conn: &Connection,
    form_lower: &str,
) -> Result<Option<OfflineDictEntry>, DictError> {
    let row = conn
        .query_row(
            "SELECT e.word, e.phonetic, e.translation, e.definition, e.exchange, e.pos, e.collins, e.oxford, e.tag, f.lemma_lower
             FROM word_forms f
             JOIN entries e ON e.word_lower = f.lemma_lower
             WHERE f.form_lower = ?1
             ORDER BY e.collins DESC, e.oxford DESC, CASE WHEN e.bnc > 0 THEN e.bnc ELSE 999999 END ASC
             LIMIT 1",
            params![form_lower],
            |row| {
                let lemma: String = row.get(9)?;
                Ok(OfflineDictEntry {
                    word: row.get(0)?,
                    matched_lemma: Some(lemma),
                    phonetic: row.get(1)?,
                    translation: row.get(2)?,
                    definition: row.get(3)?,
                    exchange: row.get(4)?,
                    pos: row.get(5)?,
                    collins: row.get(6)?,
                    oxford: row.get::<_, i32>(7)? != 0,
                    tag: row.get(8)?,
                })
            },
        )
        .optional()?;
    Ok(row)
}

fn generate_suffix_candidates(word: &str) -> Vec<String> {
    let mut out = Vec::new();
    if word.len() <= 3 || !word.is_ascii() {
        return out;
    }
    if let Some(stem) = word.strip_suffix("ies") {
        if stem.len() >= 2 {
            out.push(format!("{stem}y"));
        }
    }
    if let Some(stem) = word.strip_suffix("es") {
        if stem.len() >= 2 {
            out.push(stem.to_string());
        }
    }
    if let Some(stem) = word.strip_suffix('s') {
        if stem.len() >= 2 && !stem.ends_with('s') {
            out.push(stem.to_string());
        }
    }
    if let Some(stem) = word.strip_suffix("ied") {
        if stem.len() >= 2 {
            out.push(format!("{stem}y"));
        }
    }
    if let Some(stem) = word.strip_suffix("ed") {
        if stem.len() >= 2 {
            out.push(stem.to_string());
            out.push(format!("{stem}e"));
        }
    }
    if let Some(stem) = word.strip_suffix("ing") {
        if stem.len() >= 3 {
            out.push(stem.to_string());
            out.push(format!("{stem}e"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use sha2::{Digest, Sha256};
    use std::io::Write;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn create_fixture_dict(path: &Path) {
        let conn = Connection::open(path).expect("create fixture dict");
        conn.execute_batch(
            "CREATE TABLE entries (
                word_lower TEXT PRIMARY KEY NOT NULL,
                word TEXT NOT NULL,
                phonetic TEXT NOT NULL DEFAULT '',
                translation TEXT NOT NULL DEFAULT '',
                definition TEXT NOT NULL DEFAULT '',
                pos TEXT NOT NULL DEFAULT '',
                collins INTEGER NOT NULL DEFAULT 0,
                oxford INTEGER NOT NULL DEFAULT 0,
                tag TEXT NOT NULL DEFAULT '',
                bnc INTEGER NOT NULL DEFAULT 0,
                frq INTEGER NOT NULL DEFAULT 0,
                exchange TEXT NOT NULL DEFAULT ''
            ) WITHOUT ROWID;
            CREATE TABLE word_forms (
                form_lower TEXT NOT NULL,
                lemma_lower TEXT NOT NULL,
                rel TEXT NOT NULL DEFAULT '',
                PRIMARY KEY (form_lower, lemma_lower)
            ) WITHOUT ROWID;
            CREATE TABLE meta (
                key TEXT PRIMARY KEY NOT NULL,
                value TEXT NOT NULL
            ) WITHOUT ROWID;",
        )
        .expect("create schema");
        conn.execute(
            "INSERT INTO entries (word_lower, word, phonetic, translation, pos, collins, oxford, tag, bnc)
             VALUES ('go', 'go', 'ɡəʊ', 'v. 去；进行', 'v', 5, 1, 'zk gk cet4', 120)",
            [],
        )
        .expect("insert go");
        conn.execute(
            "INSERT INTO entries (word_lower, word, phonetic, translation, pos, collins, oxford, tag, bnc)
             VALUES ('thousand', 'thousand', 'ˈθaʊznd', 'num. 一千', 'num', 4, 1, 'zk gk', 300)",
            [],
        )
        .expect("insert thousand");
        conn.execute(
            "INSERT INTO word_forms (form_lower, lemma_lower, rel) VALUES ('went', 'go', 'p')",
            [],
        )
        .expect("insert went");
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('schema_version', '1'), ('entry_count', '2')",
            [],
        )
        .expect("insert meta");
    }

    #[test]
    fn lookup_supports_exact_lemma_suffix_and_missing_dict() {
        let dir = std::env::temp_dir().join(format!("ga-dict-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let db_path = dir.join("ecdict-80k.db");

        let missing_mgr = DictManager::new(db_path.clone());
        assert_eq!(missing_mgr.status(), DictStatus::Missing);
        assert_eq!(
            missing_mgr.lookup("go").expect("lookup missing"),
            OfflineLookupOutcome::DictionaryNotInstalled
        );

        create_fixture_dict(&db_path);
        let mgr = DictManager::new(db_path.clone());
        assert!(matches!(
            mgr.status(),
            DictStatus::Ready { entry_count: 2, .. }
        ));

        match mgr.lookup("Go").expect("exact lookup") {
            OfflineLookupOutcome::Hit { entry } => {
                assert_eq!(entry.word, "go");
                assert_eq!(entry.matched_lemma, None);
            }
            other => panic!("expected Hit, got {other:?}"),
        }

        match mgr.lookup("went").expect("lemma lookup") {
            OfflineLookupOutcome::Hit { entry } => {
                assert_eq!(entry.word, "go");
                assert_eq!(entry.matched_lemma.as_deref(), Some("go"));
            }
            other => panic!("expected Hit via lemma, got {other:?}"),
        }

        match mgr.lookup("thousands").expect("suffix lookup") {
            OfflineLookupOutcome::Hit { entry } => {
                assert_eq!(entry.word, "thousand");
                assert_eq!(entry.matched_lemma.as_deref(), Some("thousand"));
            }
            other => panic!("expected Hit via suffix, got {other:?}"),
        }

        assert_eq!(
            mgr.lookup("nonexistentxyz").expect("miss"),
            OfflineLookupOutcome::NotFound
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn download_verifies_sha256_installs_atomically_and_rejects_mismatch() {
        let dir = std::env::temp_dir().join(format!("ga-dict-dl-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");

        let src_db = dir.join("src.db");
        create_fixture_dict(&src_db);
        let raw_bytes = std::fs::read(&src_db).expect("read fixture db");

        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&raw_bytes).expect("gzip encode");
        let gz_bytes = encoder.finish().expect("gzip finish");
        let digest = format!("{:x}", Sha256::digest(&gz_bytes));

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let serve_bytes = gz_bytes.clone();
        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut socket, _) = listener.accept().await.expect("accept");
                let mut req_buf = [0u8; 1024];
                let _ = socket.read(&mut req_buf).await;
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    serve_bytes.len()
                );
                socket.write_all(header.as_bytes()).await.expect("write hdr");
                socket.write_all(&serve_bytes).await.expect("write body");
            }
        });

        let client = reqwest::Client::new();
        let target_db = dir.join("installed.db");
        let mgr = DictManager::new(target_db.clone());
        let url = format!("http://{addr}/ecdict-80k.db.gz");

        let bad_sha = "0".repeat(64);
        let bad_err = mgr
            .download_from_url(&client, &url, &bad_sha, |_| {})
            .await
            .expect_err("bad sha256 must fail");
        assert!(matches!(bad_err, DictError::ChecksumMismatch { .. }));
        assert!(!target_db.exists());

        let mut events = Vec::new();
        let status = mgr
            .download_from_url(&client, &url, &digest, |st| events.push(st))
            .await
            .expect("valid download succeeds");
        assert!(matches!(status, DictStatus::Ready { entry_count: 2, .. }));
        assert!(target_db.is_file());
        assert!(matches!(
            mgr.lookup("went").expect("lookup after install"),
            OfflineLookupOutcome::Hit { .. }
        ));

        let _ = server.await;
        let _ = std::fs::remove_dir_all(&dir);
    }
}
