mod flashcards_io;
mod io;

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::domain::types::{CustomAction, ProviderConfig};
use crate::llm::validate_provider_base_url;

use super::backup;
use super::{
    unix_timestamp_millis, unix_timestamp_secs, FlashcardEntry, FsrsCardState, HistoryEntry,
    ReviewLogEntry, Storage, StorageError, WordLookupContextEntry, WordLookupEntry,
};

static SNAPSHOT_EXPORT_SEQ: AtomicU64 = AtomicU64::new(1);

pub const SNAPSHOT_SCHEMA_VERSION: u32 = 2;
pub const MAX_SNAPSHOT_BYTES: u64 = 64 * 1024 * 1024;
pub const PREF_SNAPSHOT_DIR: &str = "snapshot_dir";

pub const NON_PORTABLE_PREFERENCE_KEYS: &[&str] = &[
    "secrets_migrated_v1",
    "migration_003_v030_backfill_done",
    "accessibility_prompted_version",
    PREF_SNAPSHOT_DIR,
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableSnapshot {
    pub schema_version: u32,
    pub app_version: String,
    pub exported_at_unix_secs: i64,
    pub providers: Vec<ProviderConfig>,
    pub custom_actions: Vec<CustomAction>,
    pub preferences: BTreeMap<String, String>,
    pub history: Vec<HistoryEntry>,
    pub word_lookups: Vec<WordLookupEntry>,
    pub word_lookup_contexts: Vec<WordLookupContextEntry>,
    pub fsrs_state: Vec<FsrsCardState>,
    pub review_logs: Vec<ReviewLogEntry>,
    #[serde(default)]
    pub flashcards: Vec<FlashcardEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SnapshotImportMode {
    Merge,
    Replace,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotCounts {
    pub providers: usize,
    pub custom_actions: usize,
    pub preferences: usize,
    pub history: usize,
    pub word_lookups: usize,
    pub word_lookup_contexts: usize,
    pub fsrs_state: usize,
    pub review_logs: usize,
    #[serde(default)]
    pub flashcards: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotTargetInfo {
    pub icloud_available: bool,
    pub icloud_snapshots_dir: Option<String>,
    pub default_local_dir: String,
    pub configured_dir: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotExportResult {
    pub path: String,
    pub used_icloud: bool,
    pub counts: SnapshotCounts,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotImportResult {
    pub mode: SnapshotImportMode,
    pub rollback_backup_path: Option<String>,
    pub applied: SnapshotCounts,
    pub skipped: SnapshotCounts,
}

pub fn is_non_portable_preference_key(key: &str) -> bool {
    NON_PORTABLE_PREFERENCE_KEYS.contains(&key)
}

pub fn validate_snapshot(snapshot: &PortableSnapshot) -> Result<(), StorageError> {
    if snapshot.schema_version == 0 || snapshot.schema_version > SNAPSHOT_SCHEMA_VERSION {
        return Err(StorageError::Validation(format!(
            "unsupported snapshot schemaVersion {}",
            snapshot.schema_version
        )));
    }
    for provider in &snapshot.providers {
        let (id, name, base_url, model) = match provider {
            ProviderConfig::Ollama {
                id,
                name,
                base_url,
                model,
            }
            | ProviderConfig::OpenaiCompatible {
                id,
                name,
                base_url,
                model,
                ..
            }
            | ProviderConfig::Anthropic {
                id,
                name,
                base_url,
                model,
                ..
            } => (id, name, base_url, model),
        };
        if id.trim().is_empty() || name.trim().is_empty() || model.trim().is_empty() {
            return Err(StorageError::Validation(
                "snapshot provider has empty id, name, or model".into(),
            ));
        }
        validate_provider_base_url(base_url).map_err(|e| {
            StorageError::Validation(format!("invalid snapshot provider baseUrl: {e}"))
        })?;
    }
    for action in &snapshot.custom_actions {
        if action.id.trim().is_empty()
            || action.name.trim().is_empty()
            || action.system_prompt.trim().is_empty()
        {
            return Err(StorageError::Validation(
                "snapshot customAction has empty id, name, or systemPrompt".into(),
            ));
        }
    }
    for key in snapshot.preferences.keys() {
        if key.trim().is_empty() {
            return Err(StorageError::Validation(
                "snapshot preference key cannot be empty".into(),
            ));
        }
    }
    for entry in &snapshot.history {
        if entry.id.trim().is_empty() || entry.source_text.trim().is_empty() {
            return Err(StorageError::Validation(
                "snapshot history entry has empty id or sourceText".into(),
            ));
        }
        if entry.latency_ms > i64::MAX as u64 {
            return Err(StorageError::Validation(
                "snapshot history latencyMs exceeds i64::MAX".into(),
            ));
        }
    }
    for word in &snapshot.word_lookups {
        if word.id.trim().is_empty()
            || word.word.trim().is_empty()
            || word.word_lower.trim().is_empty()
        {
            return Err(StorageError::Validation(
                "snapshot wordLookup has empty id, word, or wordLower".into(),
            ));
        }
        if word.word_lower != word.word_lower.trim().to_ascii_lowercase() {
            return Err(StorageError::Validation(
                "snapshot wordLookup wordLower must be trimmed lowercase".into(),
            ));
        }
        if word.lookup_count > i64::MAX as u64 {
            return Err(StorageError::Validation(
                "snapshot wordLookup lookupCount exceeds i64::MAX".into(),
            ));
        }
    }
    for ctx in &snapshot.word_lookup_contexts {
        if ctx.id.trim().is_empty()
            || ctx.word_lower.trim().is_empty()
            || ctx.context_hash.trim().is_empty()
            || ctx.source_sentence.trim().is_empty()
        {
            return Err(StorageError::Validation(
                "snapshot wordLookupContext has empty required fields".into(),
            ));
        }
        if ctx.word_lower != ctx.word_lower.trim().to_ascii_lowercase() {
            return Err(StorageError::Validation(
                "snapshot wordLookupContext wordLower must be trimmed lowercase".into(),
            ));
        }
        if ctx.seen_count > i64::MAX as u64 {
            return Err(StorageError::Validation(
                "snapshot wordLookupContext seenCount exceeds i64::MAX".into(),
            ));
        }
    }
    for card in &snapshot.fsrs_state {
        if card.card_id.trim().is_empty()
            || !card.stability.is_finite()
            || !card.difficulty.is_finite()
            || card.reps > i64::MAX as u64
            || card.lapses > i64::MAX as u64
        {
            return Err(StorageError::Validation(
                "snapshot fsrsState has invalid cardId, non-finite numbers, or out-of-range counts"
                    .into(),
            ));
        }
    }
    for log in &snapshot.review_logs {
        if log.card_id.trim().is_empty()
            || !(1..=4).contains(&log.rating)
            || !log.elapsed_days.is_finite()
            || !log.scheduled_days.is_finite()
            || !log.new_stability.is_finite()
            || !log.new_difficulty.is_finite()
            || !log.desired_retention.is_finite()
            || log.prev_stability.is_some_and(|v| !v.is_finite())
            || log.prev_difficulty.is_some_and(|v| !v.is_finite())
        {
            return Err(StorageError::Validation(
                "snapshot reviewLog has invalid rating or non-finite numbers".into(),
            ));
        }
    }
    for card in &snapshot.flashcards {
        if card.id.trim().is_empty()
            || card.word.trim().is_empty()
            || card.word_lower.trim().is_empty()
            || card.source_sentence.trim().is_empty()
            || card.context_hash.trim().is_empty()
            || card.sense_meaning.trim().is_empty()
        {
            return Err(StorageError::Validation(
                "snapshot flashcard has empty required fields".into(),
            ));
        }
        if card.word_lower != card.word_lower.trim().to_ascii_lowercase() {
            return Err(StorageError::Validation(
                "snapshot flashcard wordLower must be trimmed lowercase".into(),
            ));
        }
        if card.learning_step.is_some_and(|step| step > 1) {
            return Err(StorageError::Validation(
                "snapshot flashcard learningStep must be 0, 1, or null".into(),
            ));
        }
    }
    Ok(())
}

pub fn resolve_icloud_snapshots_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let cloud_docs = PathBuf::from(home)
        .join("Library")
        .join("Mobile Documents")
        .join("com~apple~CloudDocs");
    if cloud_docs.is_dir() {
        Some(cloud_docs.join("Grammatical Analysis").join("Snapshots"))
    } else {
        None
    }
}

pub fn resolve_export_dir(
    explicit_dir: Option<&Path>,
    use_icloud: bool,
    configured_dir: Option<&Path>,
    default_local_dir: &Path,
) -> Result<(PathBuf, bool), StorageError> {
    if let Some(dir) = explicit_dir {
        if !dir.as_os_str().is_empty() {
            return Ok((dir.to_path_buf(), false));
        }
    }
    if use_icloud {
        if let Some(icloud_dir) = resolve_icloud_snapshots_dir() {
            return Ok((icloud_dir, true));
        }
        return Err(StorageError::Validation(
            "iCloud Drive is not available on this Mac".into(),
        ));
    }
    if let Some(dir) = configured_dir {
        if !dir.as_os_str().is_empty() {
            return Ok((dir.to_path_buf(), false));
        }
    }
    Ok((default_local_dir.to_path_buf(), false))
}

fn snapshot_counts(snapshot: &PortableSnapshot) -> SnapshotCounts {
    SnapshotCounts {
        providers: snapshot.providers.len(),
        custom_actions: snapshot.custom_actions.len(),
        preferences: snapshot.preferences.len(),
        history: snapshot.history.len(),
        word_lookups: snapshot.word_lookups.len(),
        word_lookup_contexts: snapshot.word_lookup_contexts.len(),
        fsrs_state: snapshot.fsrs_state.len(),
        review_logs: snapshot.review_logs.len(),
        flashcards: snapshot.flashcards.len(),
    }
}

impl Storage {
    pub fn build_portable_snapshot(
        &self,
        app_version: &str,
    ) -> Result<PortableSnapshot, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute_batch("BEGIN DEFERRED;")?;
        let res = io::read_snapshot_from_conn(&conn, app_version);
        let _ = conn.execute_batch("COMMIT;");
        res
    }

    pub fn export_json_snapshot_to_dir(
        &self,
        dir: &Path,
        app_version: &str,
    ) -> Result<(PathBuf, SnapshotCounts), StorageError> {
        let snapshot = self.build_portable_snapshot(app_version)?;
        let counts = snapshot_counts(&snapshot);
        fs::create_dir_all(dir)?;
        let ts_ms = unix_timestamp_millis();
        let seq = SNAPSHOT_EXPORT_SEQ.fetch_add(1, Ordering::Relaxed);
        let file_name = format!("grammatical-analysis-snapshot-{ts_ms}-{seq:04}.json");
        let dest_path = dir.join(file_name);
        let tmp_path = dir.join(format!(
            ".grammatical-analysis-snapshot-{ts_ms}-{seq:04}.json.tmp"
        ));

        let payload = serde_json::to_vec_pretty(&snapshot)
            .map_err(|e| StorageError::Validation(format!("serialize snapshot failed: {e}")))?;
        {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp_path)?;
            file.write_all(&payload)?;
            file.sync_all()?;
        }
        fs::rename(&tmp_path, &dest_path)?;
        Ok((dest_path, counts))
    }

    pub fn import_json_snapshot_from_path(
        &self,
        source_path: &Path,
        mode: SnapshotImportMode,
        rollback_dir: Option<&Path>,
    ) -> Result<SnapshotImportResult, StorageError> {
        let meta = fs::metadata(source_path).map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                StorageError::Validation(format!(
                    "snapshot file not found: {}",
                    source_path.display()
                ))
            } else {
                StorageError::Io(err)
            }
        })?;
        if !meta.is_file() {
            return Err(StorageError::Validation(format!(
                "snapshot path must be a regular file: {}",
                source_path.display()
            )));
        }
        if meta.len() > MAX_SNAPSHOT_BYTES {
            return Err(StorageError::Validation(format!(
                "snapshot file exceeds maximum allowed size ({} bytes)",
                MAX_SNAPSHOT_BYTES
            )));
        }
        let file = File::open(source_path)?;
        let mut raw_bytes = Vec::new();
        file.take(MAX_SNAPSHOT_BYTES + 1)
            .read_to_end(&mut raw_bytes)?;
        if raw_bytes.len() as u64 > MAX_SNAPSHOT_BYTES {
            return Err(StorageError::Validation(format!(
                "snapshot file exceeds maximum allowed size ({} bytes)",
                MAX_SNAPSHOT_BYTES
            )));
        }
        let raw = String::from_utf8(raw_bytes)
            .map_err(|e| StorageError::Validation(format!("snapshot file is not valid UTF-8: {e}")))?;
        let snapshot: PortableSnapshot = serde_json::from_str(&raw)
            .map_err(|e| StorageError::Validation(format!("invalid snapshot JSON: {e}")))?;
        validate_snapshot(&snapshot)?;

        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let rollback_backup_path = if let Some(dir) = rollback_dir {
            let ts = unix_timestamp_secs();
            let path = dir.join(format!("grammatical-analysis-pre-import-{ts}.db"));
            backup::backup_connection_to_path(&conn, &path)?;
            Some(path.to_string_lossy().into_owned())
        } else {
            None
        };

        conn.execute_batch("BEGIN IMMEDIATE;")?;
        match io::apply_snapshot_tx(&conn, &snapshot, mode) {
            Ok((applied, skipped)) => {
                conn.execute_batch("COMMIT;")?;
                drop(conn);
                if matches!(mode, SnapshotImportMode::Replace) {
                    self.seed_defaults()?;
                }
                Ok(SnapshotImportResult {
                    mode,
                    rollback_backup_path,
                    applied,
                    skipped,
                })
            }
            Err(err) => {
                let _ = conn.execute_batch("ROLLBACK;");
                Err(err)
            }
        }
    }
}
