pub mod alternatives;
pub mod backup;
pub mod dicts;
pub mod flashcards;
pub mod fsrs;
pub mod history;
pub mod providers;
pub mod secrets;
pub mod snapshot;
pub mod vocab;
pub mod vocab_contexts;

#[cfg(test)]
mod flashcards_tests;
#[cfg(test)]
mod snapshot_tests;

use std::path::Path;
use std::sync::atomic::AtomicU64;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};

pub use alternatives::{
    compute_analysis_hash, CachedAlternativeParse, MAX_ANALYSIS_ALTERNATIVES,
};
pub use dicts::ImportedDictRecord;
pub use flashcards::{
    clamp_daily_new_limit, CreateFlashcardInput, FlashcardEntry, FlashcardQueueSummary,
    FlashcardRatingMode, FlashcardReviewItem, FlashcardSenseSummary, FlashcardSettings,
    FlashcardStatus, ReviewReceipt, SubmitFlashcardReviewResult,
    DEFAULT_FLASHCARD_DAILY_NEW_LIMIT, MAX_FLASHCARD_DAILY_NEW_LIMIT,
    MIN_FLASHCARD_DAILY_NEW_LIMIT, PREF_FLASHCARD_DAILY_NEW_LIMIT,
    PREF_FLASHCARD_LEARNING_STEPS_ENABLED, PREF_FLASHCARD_RATING_MODE,
};
pub use fsrs::{
    clamp_desired_retention, preview_flashcard_intervals, schedule_flashcard_review,
    sense_card_id, word_card_id, FlashcardScheduleOutcome, FsrsCardState, FsrsRating,
    IntervalPreview, ScheduleOutcome, DEFAULT_DESIRED_RETENTION, MAX_DESIRED_RETENTION,
    MIN_DESIRED_RETENTION, MS_PER_DAY, MS_PER_MINUTE, SENSE_CARD_PREFIX, WORD_CARD_PREFIX,
};
pub use history::{HistoryEntry, HistoryEntryInput};
pub use providers::{default_actions, default_providers};
pub use secrets::{
    migrate_sqlite_api_keys_once, InMemorySecretStore, KeychainSecretStore, MigrationReport,
    SecretError, SecretStore, DEFAULT_KEYCHAIN_SERVICE, PREF_SECRETS_MIGRATED_V1,
};
pub use snapshot::{
    resolve_export_dir, resolve_icloud_snapshots_dir, validate_snapshot, PortableSnapshot,
    SnapshotCounts, SnapshotExportResult, SnapshotImportMode, SnapshotImportResult,
    SnapshotTargetInfo, PREF_SNAPSHOT_DIR, SNAPSHOT_SCHEMA_VERSION,
};
pub use vocab::{
    compute_context_hash, DueReviewWord, PreviousWordLookup, ReviewLogEntry, WordLookupCacheEntry,
    WordLookupContextEntry, WordLookupEntry, WordLookupInput, WordLookupWithContexts,
};

pub const INIT_MIGRATION_SQL: &str = include_str!("../../migrations/001_init.sql");
pub const WORD_LOOKUP_MIGRATION_SQL: &str = include_str!("../../migrations/002_word_lookup.sql");
pub const PHASE2_WORD_LOOKUP_MIGRATION_SQL: &str =
    include_str!("../../migrations/003_phase2_word_lookup.sql");
pub const VOCAB_REVIEW_MIGRATION_SQL: &str =
    include_str!("../../migrations/004_vocab_review.sql");
pub const FSRS_REVIEW_LOGS_MIGRATION_SQL: &str =
    include_str!("../../migrations/005_fsrs_review_logs.sql");
pub const ANALYSIS_ALTERNATIVES_MIGRATION_SQL: &str =
    include_str!("../../migrations/006_analysis_alternatives.sql");
pub const SENSE_FLASHCARDS_MIGRATION_SQL: &str =
    include_str!("../../migrations/007_sense_flashcards.sql");
pub const DEFAULT_PROVIDERS_JSON: &str = include_str!("../../../src/domain/default-providers.json");

pub const PREF_WORD_LOOKUP_PROVIDER_ID: &str = "word_lookup_provider_id";
pub const PREF_SELECTED_PROVIDER_ID: &str = "selected_provider_id";
pub const PREF_WORD_ESCALATION_PROVIDER_ID: &str = "word_escalation_provider_id";
pub const PREF_PRIVACY_BLACKLIST_APPS: &str = "privacy_blacklist_apps";
pub const PREF_HEURISTIC_GLOSS_MODE: &str = "heuristic_gloss_mode";
pub const PREF_MAIN_WINDOW_SIZE_PRESET: &str = "main_window_size_preset";
pub const PREF_FSRS_DESIRED_RETENTION: &str = "fsrs_desired_retention";
pub const PREF_ANKICONNECT_URL: &str = "ankiconnect_url";
pub const PREF_ANKICONNECT_DECK: &str = "ankiconnect_deck";
pub const PREF_ANKICONNECT_MODEL: &str = "ankiconnect_model";
pub const OFFLINE_ONLY_PROVIDER_SENTINEL: &str = "__offline_only__";
pub const ESCALATION_DISABLED_SENTINEL: &str = "__disabled__";
pub const DEFAULT_MAX_WORD_CONTEXTS: usize = 5;
pub const MAX_WORD_CACHE_ROWS: usize = 5_000;

pub const DEFAULT_PRIVACY_BLACKLIST_APPS: &[&str] = &[
    "1Password",
    "com.1password.1password",
    "Bitwarden",
    "com.bitwarden.desktop",
    "Keychain Access",
    "com.apple.keychainaccess",
    "System Settings",
    "System Preferences",
    "com.apple.systempreferences",
    "WeChat",
    "微信",
    "com.tencent.xinWeChat",
    "Alipay",
    "支付宝",
    "KeePassXC",
    "LastPass",
    "Dashlane",
    "China Merchants Bank",
    "招商银行",
    "ICBC",
    "中国工商银行",
];

pub(crate) static CARD_ID_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("storage lock poisoned")]
    LockPoisoned,
    #[error("validation error: {0}")]
    Validation(String),
    #[error("invalid stored data: {0}")]
    CorruptData(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

pub struct Storage {
    pub(crate) conn: Mutex<Connection>,
    recovery_notice: Mutex<Option<String>>,
}

impl Storage {
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        let (conn, recovery_notice) = backup::open_and_check_with_recovery(path)?;
        Self::init_connection(conn, recovery_notice)
    }

    pub fn open_in_memory() -> Result<Self, StorageError> {
        let conn = Connection::open_in_memory()?;
        Self::init_connection(conn, None)
    }

    fn init_connection(
        conn: Connection,
        recovery_notice: Option<String>,
    ) -> Result<Self, StorageError> {
        conn.execute_batch(
            "PRAGMA busy_timeout = 5000;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;",
        )?;
        let storage = Self {
            conn: Mutex::new(conn),
            recovery_notice: Mutex::new(recovery_notice),
        };
        storage.migrate()?;
        storage.seed_defaults()?;
        Ok(storage)
    }

    pub fn recovery_notice(&self) -> Option<String> {
        self.recovery_notice.lock().ok().and_then(|g| g.clone())
    }

    pub fn quick_check(&self) -> Result<(), StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        backup::run_quick_check(&conn)
    }

    pub fn backup_to(&self, dest: &Path) -> Result<(), StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        backup::backup_connection_to_path(&conn, dest)
    }

    pub fn restore_from(&self, backup_path: &Path) -> Result<(), StorageError> {
        {
            let mut conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
            backup::restore_connection_from_path(&mut conn, backup_path)?;
        }
        self.migrate()?;
        self.seed_defaults()?;
        Ok(())
    }

    pub fn migrate(&self) -> Result<(), StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute_batch(INIT_MIGRATION_SQL)?;
        conn.execute_batch(WORD_LOOKUP_MIGRATION_SQL)?;
        conn.execute_batch(PHASE2_WORD_LOOKUP_MIGRATION_SQL)?;
        conn.execute_batch(VOCAB_REVIEW_MIGRATION_SQL)?;
        conn.execute_batch(FSRS_REVIEW_LOGS_MIGRATION_SQL)?;
        conn.execute_batch(ANALYSIS_ALTERNATIVES_MIGRATION_SQL)?;
        conn.execute_batch(SENSE_FLASHCARDS_MIGRATION_SQL)?;
        Self::init_api_key_refs_schema(&conn)?;
        Self::backfill_v030_contexts_once(&conn)?;
        Ok(())
    }

    fn backfill_v030_contexts_once(conn: &Connection) -> Result<(), StorageError> {
        const BACKFILL_KEY: &str = "migration_003_v030_backfill_done";
        let already_done: Option<String> = conn
            .query_row(
                "SELECT value FROM app_preferences WHERE key = ?1",
                params![BACKFILL_KEY],
                |row| row.get(0),
            )
            .optional()?;
        if already_done.as_deref() == Some("1") {
            return Ok(());
        }

        let mut stmt = conn.prepare(
            "SELECT id, word_lower, trim(source_sentence), context_note, source_app,
                    lookup_count, first_looked_up_at, last_looked_up_at
             FROM word_lookups
             WHERE source_sentence IS NOT NULL AND trim(source_sentence) != ''",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, i64>(6)?,
                    row.get::<_, i64>(7)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);

        for (id, word_lower, sentence, note, source_app, count, first_seen, last_seen) in rows {
            let hash = compute_context_hash(Some(&sentence));
            conn.execute(
                "INSERT OR IGNORE INTO word_lookup_contexts (
                    id, word_lower, context_hash, source_sentence, context_note, source_app,
                    seen_count, first_seen_at, last_seen_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    format!("wlc-mig-{id}"),
                    word_lower,
                    hash,
                    sentence,
                    note,
                    source_app,
                    count,
                    first_seen,
                    last_seen,
                ],
            )?;
        }

        let now = unix_timestamp_secs();
        conn.execute(
            "INSERT INTO app_preferences (key, value, updated_at)
             VALUES (?1, '1', ?2)
             ON CONFLICT(key) DO UPDATE SET value = '1', updated_at = excluded.updated_at",
            params![BACKFILL_KEY, now],
        )?;
        Ok(())
    }

    pub fn seed_defaults(&self) -> Result<(), StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let now = unix_timestamp_secs();

        let defaults = default_providers();
        for provider in &defaults {
            let (id, kind, name, base_url, api_key_ref, model) =
                providers::split_provider_fields(provider);
            conn.execute(
                "INSERT OR IGNORE INTO providers (id, kind, name, base_url, api_key_ref, model, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![id, kind, name, base_url, api_key_ref, model, now],
            )?;
        }

        const LEGACY_PROVIDER_UPGRADES: &[(&str, &str, &str, &str, &str, &str)] = &[
            (
                "prov-openai",
                "openai-compatible",
                "Cloud OpenAI",
                "https://api.openai.com/v1",
                "key:openai",
                "gpt-4.1-mini",
            ),
            (
                "prov-anthropic",
                "anthropic",
                "Cloud Anthropic",
                "https://api.anthropic.com",
                "key:anthropic",
                "claude-sonnet-4-5",
            ),
            (
                "provider-openrouter",
                "openai-compatible",
                "Cloud · OpenRouter (Claude Sonnet 4)",
                "https://openrouter.ai/api/v1",
                "openrouter",
                "anthropic/claude-sonnet-4",
            ),
            (
                "provider-deepseek",
                "openai-compatible",
                "Cloud · DeepSeek (deepseek-chat)",
                "https://api.deepseek.com/v1",
                "deepseek",
                "deepseek-chat",
            ),
            (
                "provider-gemini",
                "openai-compatible",
                "Cloud · Gemini (gemini-2.5-flash)",
                "https://generativelanguage.googleapis.com/v1beta/openai",
                "gemini",
                "gemini-2.5-flash",
            ),
        ];

        for &(
            id,
            legacy_kind,
            legacy_name,
            legacy_base_url,
            legacy_api_key_ref,
            legacy_model,
        ) in LEGACY_PROVIDER_UPGRADES
        {
            let Some(target) = defaults
                .iter()
                .find(|provider| providers::split_provider_fields(provider).0 == id)
            else {
                continue;
            };
            let (_, _, new_name, _, _, new_model) = providers::split_provider_fields(target);
            conn.execute(
                "UPDATE providers
                 SET name = ?2, model = ?3, updated_at = ?9
                 WHERE id = ?1
                   AND kind = ?4
                   AND name = ?5
                   AND base_url = ?6
                   AND api_key_ref = ?7
                   AND model = ?8",
                params![
                    id,
                    new_name,
                    new_model,
                    legacy_kind,
                    legacy_name,
                    legacy_base_url,
                    legacy_api_key_ref,
                    legacy_model,
                    now
                ],
            )?;
        }

        for action in default_actions() {
            let render_mode = providers::render_mode_to_str(action.render_mode);
            let is_built_in = if action.is_built_in { 1i64 } else { 0i64 };
            conn.execute(
                "INSERT OR IGNORE INTO custom_actions
                 (id, name, system_prompt, is_built_in, render_mode, html_template, css_template, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    action.id,
                    action.name,
                    action.system_prompt,
                    is_built_in,
                    render_mode,
                    action.html_template,
                    action.css_template,
                    now
                ],
            )?;
        }

        Ok(())
    }

    pub(crate) fn with_conn<T>(
        &self,
        f: impl FnOnce(&Connection) -> Result<T, StorageError>,
    ) -> Result<T, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        f(&conn)
    }

    pub fn get_ankiconnect_config(
        &self,
    ) -> Result<crate::ankiconnect::AnkiConnectConfig, StorageError> {
        let defaults = crate::ankiconnect::AnkiConnectConfig::default();
        let url = self
            .get_preference(PREF_ANKICONNECT_URL)?
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or(defaults.url);
        let deck = self
            .get_preference(PREF_ANKICONNECT_DECK)?
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or(defaults.deck);
        let model = self
            .get_preference(PREF_ANKICONNECT_MODEL)?
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or(defaults.model);
        Ok(crate::ankiconnect::AnkiConnectConfig { url, deck, model })
    }

    pub fn set_ankiconnect_config(
        &self,
        config: &crate::ankiconnect::AnkiConnectConfig,
    ) -> Result<crate::ankiconnect::AnkiConnectConfig, StorageError> {
        let url = crate::ankiconnect::validate_ankiconnect_url(&config.url)
            .map_err(StorageError::Validation)?;
        let deck = config.deck.trim().to_string();
        let model = config.model.trim().to_string();
        if deck.is_empty() {
            return Err(StorageError::Validation("AnkiConnect deck cannot be empty".into()));
        }
        if model.is_empty() {
            return Err(StorageError::Validation("AnkiConnect model cannot be empty".into()));
        }
        self.set_preference(PREF_ANKICONNECT_URL, &url)?;
        self.set_preference(PREF_ANKICONNECT_DECK, &deck)?;
        self.set_preference(PREF_ANKICONNECT_MODEL, &model)?;
        Ok(crate::ankiconnect::AnkiConnectConfig { url, deck, model })
    }
}

pub(crate) fn unix_timestamp_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub(crate) fn unix_timestamp_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::types::{ProviderConfig, RenderMode};

    #[test]
    fn migration_and_seeding_are_idempotent() {
        let storage = Storage::open_in_memory().expect("open in-memory storage");
        storage.migrate().expect("second migrate must succeed");
        storage.seed_defaults().expect("second seed must succeed");

        let providers = storage.list_providers().expect("list providers");
        assert_eq!(providers.len(), 14);
        assert!(providers.iter().any(|p| matches!(p, ProviderConfig::Ollama { id, .. } if id == "prov-ollama")));
        assert!(providers.iter().any(|p| matches!(p, ProviderConfig::OpenaiCompatible { id, .. } if id == "prov-lmstudio")));
        assert!(providers.iter().any(|p| matches!(p, ProviderConfig::OpenaiCompatible { id, model, .. } if id == "prov-openai" && model == "gpt-6.2-sol")));
        assert!(providers.iter().any(|p| matches!(p, ProviderConfig::Anthropic { id, model, .. } if id == "prov-anthropic-haiku-55" && model == "claude-haiku-5-5")));
        assert_eq!(
            storage.get_provider("provider-openrouter").expect("get openrouter"),
            Some(ProviderConfig::OpenaiCompatible {
                id: "provider-openrouter".into(),
                name: "OpenRouter · Claude Sonnet 5.5".into(),
                base_url: "https://openrouter.ai/api/v1".into(),
                api_key_ref: "openrouter".into(),
                model: "anthropic/claude-sonnet-5.5".into(),
            })
        );
        assert_eq!(
            storage.get_provider("provider-deepseek").expect("get deepseek"),
            Some(ProviderConfig::OpenaiCompatible {
                id: "provider-deepseek".into(),
                name: "DeepSeek · DeepSeek V4.1 Flash".into(),
                base_url: "https://api.deepseek.com/v1".into(),
                api_key_ref: "deepseek".into(),
                model: "deepseek-v4.1-flash-1017".into(),
            })
        );
        assert_eq!(
            storage.get_provider("provider-gemini").expect("get gemini"),
            Some(ProviderConfig::OpenaiCompatible {
                id: "provider-gemini".into(),
                name: "Google · Gemini 3.8 Flash".into(),
                base_url: "https://generativelanguage.googleapis.com/v1beta/openai".into(),
                api_key_ref: "gemini".into(),
                model: "gemini-3.8-flash".into(),
            })
        );

        let actions = storage.list_actions().expect("list actions");
        assert_eq!(actions.len(), 2);
        assert!(actions.iter().any(|a| a.id == "act-english-structure" && a.render_mode == RenderMode::Unified3Layer));
        assert!(actions.iter().any(|a| a.id == "act-compact-html" && a.render_mode == RenderMode::CustomHtml));
    }

    #[test]
    fn persists_state_across_db_reopen() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "grammatical_analysis_storage_test_{}_{}",
            std::process::id(),
            unix_timestamp_millis()
        ));
        let db_path = tmp_dir.join("app.db");

        {
            let storage = Storage::open(&db_path).expect("open db first time");
            storage
                .upsert_provider(&ProviderConfig::Ollama {
                    id: "prov-ollama".into(),
                    name: "Local Ollama Custom".into(),
                    base_url: "http://127.0.0.1:11434".into(),
                    model: "qwen2.5:7b".into(),
                })
                .expect("update ollama");
            storage
                .upsert_api_key_ref("key:openai")
                .expect("save key ref");
            storage
                .save_history(&HistoryEntryInput {
                    source_text: "Persisted sentence.".into(),
                    provider_id: "prov-ollama".into(),
                    action_id: "act-english-structure".into(),
                    raw_json: "{\"meaning\":\"持久化的句子。\"}".into(),
                    latency_ms: 210,
                })
                .expect("save history");
        }

        {
            let reopened = Storage::open(&db_path).expect("reopen db");
            let ollama = reopened
                .get_provider("prov-ollama")
                .expect("read ollama")
                .expect("ollama exists");
            assert_eq!(
                ollama,
                ProviderConfig::Ollama {
                    id: "prov-ollama".into(),
                    name: "Local Ollama Custom".into(),
                    base_url: "http://127.0.0.1:11434".into(),
                    model: "qwen2.5:7b".into(),
                }
            );
            assert_eq!(
                reopened.list_api_key_refs().expect("read key refs"),
                vec!["key:openai".to_string()]
            );
            let history = reopened.list_history(10, 0).expect("read history");
            assert_eq!(history.len(), 1);
            assert_eq!(history[0].source_text, "Persisted sentence.");
        }

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn v030_backfill_deduplicates_and_reopen_preserves_rolling_5_cap() {
        let dir = std::env::temp_dir().join(format!("ga-mig-reopen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("test.sqlite");

        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(INIT_MIGRATION_SQL).unwrap();
            conn.execute_batch(WORD_LOOKUP_MIGRATION_SQL).unwrap();
            conn.execute(
                "INSERT INTO word_lookups (
                    id, word, word_lower, lemma, context_note, source_sentence, source_app,
                    lookup_count, first_looked_up_at, last_looked_up_at
                 ) VALUES (
                    'wl-legacy-1', 'sanction', 'sanction', 'sanction', '批准',
                    'The board refused to sanction the overrun.', 'Safari', 1, 1000, 1000
                 )",
                [],
            )
            .unwrap();
        }

        {
            let storage = Storage::open(&db_path).unwrap();
            storage
                .record_word_lookup(&WordLookupInput {
                    word: "sanction".into(),
                    lemma: "sanction".into(),
                    context_note: "批准".into(),
                    source_sentence: Some("The board refused to sanction the overrun.".into()),
                    source_app: "Safari".into(),
                })
                .unwrap();
            let contexts = storage.list_word_lookup_contexts("sanction").unwrap();
            assert_eq!(contexts.len(), 1, "v0.3.0 sentence must deduplicate");

            for i in 0..6 {
                storage
                    .record_word_lookup(&WordLookupInput {
                        word: "sanction".into(),
                        lemma: "sanction".into(),
                        context_note: format!("释义 {i}"),
                        source_sentence: Some(format!("Distinct sentence {i}.")),
                        source_app: "Safari".into(),
                    })
                    .unwrap();
            }
            assert_eq!(
                storage.list_word_lookup_contexts("sanction").unwrap().len(),
                DEFAULT_MAX_WORD_CONTEXTS
            );
        }

        let reopened = Storage::open(&db_path).unwrap();
        let after_reopen = reopened.list_word_lookup_contexts("sanction").unwrap();
        assert_eq!(
            after_reopen.len(),
            DEFAULT_MAX_WORD_CONTEXTS,
            "reopen must not resurrect evicted contexts"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
