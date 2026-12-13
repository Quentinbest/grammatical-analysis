pub mod fsrs;

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::domain::types::{CustomAction, ProviderConfig, RenderMode};
pub use fsrs::{word_card_id, FsrsCardState, FsrsRating, MS_PER_DAY, WORD_CARD_PREFIX};

pub const INIT_MIGRATION_SQL: &str = include_str!("../../migrations/001_init.sql");
pub const WORD_LOOKUP_MIGRATION_SQL: &str = include_str!("../../migrations/002_word_lookup.sql");
pub const PHASE2_WORD_LOOKUP_MIGRATION_SQL: &str =
    include_str!("../../migrations/003_phase2_word_lookup.sql");
pub const VOCAB_REVIEW_MIGRATION_SQL: &str =
    include_str!("../../migrations/004_vocab_review.sql");
pub const DEFAULT_PROVIDERS_JSON: &str = include_str!("../../../src/domain/default-providers.json");

pub const PREF_WORD_LOOKUP_PROVIDER_ID: &str = "word_lookup_provider_id";
pub const PREF_SELECTED_PROVIDER_ID: &str = "selected_provider_id";
pub const PREF_WORD_ESCALATION_PROVIDER_ID: &str = "word_escalation_provider_id";
pub const PREF_PRIVACY_BLACKLIST_APPS: &str = "privacy_blacklist_apps";
pub const PREF_HEURISTIC_GLOSS_MODE: &str = "heuristic_gloss_mode";
pub const PREF_MAIN_WINDOW_SIZE_PRESET: &str = "main_window_size_preset";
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

static CARD_ID_COUNTER: AtomicU64 = AtomicU64::new(1);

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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordLookupInput {
    pub word: String,
    pub lemma: String,
    pub context_note: String,
    pub source_sentence: Option<String>,
    pub source_app: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordLookupEntry {
    pub id: String,
    pub word: String,
    pub word_lower: String,
    pub lemma: String,
    pub context_note: String,
    pub source_sentence: Option<String>,
    pub source_app: String,
    pub lookup_count: u64,
    pub first_looked_up_at: i64,
    pub last_looked_up_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordLookupContextEntry {
    pub id: String,
    pub word_lower: String,
    pub context_hash: String,
    pub source_sentence: String,
    pub context_note: String,
    pub source_app: String,
    pub seen_count: u64,
    pub first_seen_at: i64,
    pub last_seen_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordLookupWithContexts {
    #[serde(flatten)]
    pub entry: WordLookupEntry,
    pub contexts: Vec<WordLookupContextEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DueReviewWord {
    #[serde(flatten)]
    pub entry: WordLookupEntry,
    pub fsrs: FsrsCardState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviousWordLookup {
    pub source_app: String,
    pub last_seen_at: i64,
    pub source_sentence: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordLookupCacheEntry {
    pub word_lower: String,
    pub context_hash: String,
    pub provider_id: String,
    pub model: String,
    pub raw_json: String,
    pub created_at: i64,
    pub last_hit_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedDictRecord {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub mdx_path: String,
    pub mdd_path: Option<String>,
    pub idx_path: String,
    pub entry_count: u64,
    pub enabled: bool,
    pub sort_order: i64,
    pub created_at: i64,
}

pub fn compute_context_hash(sentence: Option<&str>) -> String {
    let normalized = sentence
        .unwrap_or("")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let digest = Sha256::digest(normalized.as_bytes());
    let mut hex = String::with_capacity(32);
    for byte in &digest[..16] {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

pub struct Storage {
    conn: Mutex<Connection>,
}

impl Storage {
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        Self::init_connection(conn)
    }

    pub fn open_in_memory() -> Result<Self, StorageError> {
        let conn = Connection::open_in_memory()?;
        Self::init_connection(conn)
    }

    fn init_connection(conn: Connection) -> Result<Self, StorageError> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;",
        )?;
        let storage = Self {
            conn: Mutex::new(conn),
        };
        storage.migrate()?;
        storage.seed_defaults()?;
        Ok(storage)
    }

    pub fn migrate(&self) -> Result<(), StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute_batch(INIT_MIGRATION_SQL)?;
        conn.execute_batch(WORD_LOOKUP_MIGRATION_SQL)?;
        conn.execute_batch(PHASE2_WORD_LOOKUP_MIGRATION_SQL)?;
        conn.execute_batch(VOCAB_REVIEW_MIGRATION_SQL)?;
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
            let (id, kind, name, base_url, api_key_ref, model) = split_provider_fields(provider);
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
                .find(|provider| split_provider_fields(provider).0 == id)
            else {
                continue;
            };
            let (_, _, new_name, _, _, new_model) = split_provider_fields(target);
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
            let render_mode = render_mode_to_str(action.render_mode);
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

    pub fn list_providers(&self) -> Result<Vec<ProviderConfig>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let mut stmt = conn.prepare(
            "SELECT id, kind, name, base_url, api_key_ref, model
             FROM providers
             ORDER BY rowid ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
            ))
        })?;

        let mut providers = Vec::new();
        for row in rows {
            let (id, kind, name, base_url, api_key_ref, model) = row?;
            providers.push(build_provider(id, &kind, name, base_url, api_key_ref, model)?);
        }
        Ok(providers)
    }

    pub fn get_provider(&self, id: &str) -> Result<Option<ProviderConfig>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let row = conn
            .query_row(
                "SELECT id, kind, name, base_url, api_key_ref, model FROM providers WHERE id = ?1",
                params![id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                    ))
                },
            )
            .optional()?;

        match row {
            Some((id, kind, name, base_url, api_key_ref, model)) => {
                Ok(Some(build_provider(id, &kind, name, base_url, api_key_ref, model)?))
            }
            None => Ok(None),
        }
    }

    pub fn upsert_provider(&self, config: &ProviderConfig) -> Result<(), StorageError> {
        let (id, kind, name, base_url, api_key_ref, model) = split_provider_fields(config);
        if id.trim().is_empty() {
            return Err(StorageError::Validation("provider id cannot be empty".into()));
        }
        if name.trim().is_empty() {
            return Err(StorageError::Validation("provider name cannot be empty".into()));
        }
        if base_url.trim().is_empty() {
            return Err(StorageError::Validation("provider baseUrl cannot be empty".into()));
        }
        if model.trim().is_empty() {
            return Err(StorageError::Validation("provider model cannot be empty".into()));
        }

        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute(
            "INSERT INTO providers (id, kind, name, base_url, api_key_ref, model, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
               kind = excluded.kind,
               name = excluded.name,
               base_url = excluded.base_url,
               api_key_ref = excluded.api_key_ref,
               model = excluded.model,
               updated_at = excluded.updated_at",
            params![id, kind, name, base_url, api_key_ref, model, unix_timestamp_secs()],
        )?;
        Ok(())
    }

    pub fn set_api_key(&self, key_ref: &str, secret_value: &str) -> Result<(), StorageError> {
        let trimmed_ref = key_ref.trim();
        if trimmed_ref.is_empty() {
            return Err(StorageError::Validation("api key ref cannot be empty".into()));
        }
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let trimmed_secret = secret_value.trim();
        if trimmed_secret.is_empty() {
            conn.execute("DELETE FROM api_keys WHERE key_ref = ?1", params![trimmed_ref])?;
        } else {
            conn.execute(
                "INSERT INTO api_keys (key_ref, secret_value, updated_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(key_ref) DO UPDATE SET
                   secret_value = excluded.secret_value,
                   updated_at = excluded.updated_at",
                params![trimmed_ref, trimmed_secret, unix_timestamp_secs()],
            )?;
        }
        Ok(())
    }

    pub fn get_api_key(&self, key_ref: &str) -> Result<Option<String>, StorageError> {
        let trimmed_ref = key_ref.trim();
        if trimmed_ref.is_empty() {
            return Ok(None);
        }
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let secret = conn
            .query_row(
                "SELECT secret_value FROM api_keys WHERE key_ref = ?1",
                params![trimmed_ref],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        Ok(secret)
    }

    pub fn list_api_key_refs(&self) -> Result<Vec<String>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let mut stmt = conn.prepare("SELECT key_ref FROM api_keys ORDER BY key_ref ASC")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut refs = Vec::new();
        for row in rows {
            refs.push(row?);
        }
        Ok(refs)
    }

    pub fn list_actions(&self) -> Result<Vec<CustomAction>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let mut stmt = conn.prepare(
            "SELECT id, name, system_prompt, is_built_in, render_mode, html_template, css_template
             FROM custom_actions
             ORDER BY is_built_in DESC, rowid ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
            ))
        })?;

        let mut actions = Vec::new();
        for row in rows {
            let (id, name, system_prompt, is_built_in, render_mode, html_template, css_template) =
                row?;
            actions.push(CustomAction {
                id,
                name,
                system_prompt,
                is_built_in: is_built_in != 0,
                render_mode: str_to_render_mode(&render_mode)?,
                html_template,
                css_template,
            });
        }
        Ok(actions)
    }

    pub fn get_action(&self, id: &str) -> Result<Option<CustomAction>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let row = conn
            .query_row(
                "SELECT id, name, system_prompt, is_built_in, render_mode, html_template, css_template
                 FROM custom_actions WHERE id = ?1",
                params![id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, Option<String>>(5)?,
                        row.get::<_, Option<String>>(6)?,
                    ))
                },
            )
            .optional()?;

        match row {
            Some((id, name, system_prompt, is_built_in, render_mode, html_template, css_template)) => {
                Ok(Some(CustomAction {
                    id,
                    name,
                    system_prompt,
                    is_built_in: is_built_in != 0,
                    render_mode: str_to_render_mode(&render_mode)?,
                    html_template,
                    css_template,
                }))
            }
            None => Ok(None),
        }
    }

    pub fn upsert_action(&self, action: &CustomAction) -> Result<(), StorageError> {
        if action.id.trim().is_empty() {
            return Err(StorageError::Validation("action id cannot be empty".into()));
        }
        if action.name.trim().is_empty() {
            return Err(StorageError::Validation("action name cannot be empty".into()));
        }

        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute(
            "INSERT INTO custom_actions
             (id, name, system_prompt, is_built_in, render_mode, html_template, css_template, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               system_prompt = excluded.system_prompt,
               is_built_in = excluded.is_built_in,
               render_mode = excluded.render_mode,
               html_template = excluded.html_template,
               css_template = excluded.css_template,
               updated_at = excluded.updated_at",
            params![
                action.id,
                action.name,
                action.system_prompt,
                if action.is_built_in { 1i64 } else { 0i64 },
                render_mode_to_str(action.render_mode),
                action.html_template,
                action.css_template,
                unix_timestamp_secs()
            ],
        )?;
        Ok(())
    }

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

    pub fn record_word_lookup(
        &self,
        entry: &WordLookupInput,
    ) -> Result<WordLookupEntry, StorageError> {
        let trimmed_word = entry.word.trim();
        if trimmed_word.is_empty() {
            return Err(StorageError::Validation("word cannot be empty".into()));
        }
        let word_lower = trimmed_word.to_ascii_lowercase();
        let trimmed_lemma = entry.lemma.trim();
        let trimmed_note = entry.context_note.trim();
        let trimmed_app = entry.source_app.trim();
        let clean_sentence = entry
            .source_sentence
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let now = unix_timestamp_millis();
        let seq = CARD_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
        let id = format!("wl-{now}-{seq:06}");

        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute(
            "INSERT INTO word_lookups (
                id, word, word_lower, lemma, context_note, source_sentence, source_app,
                lookup_count, first_looked_up_at, last_looked_up_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?8)
             ON CONFLICT(word_lower) DO UPDATE SET
                word = excluded.word,
                lemma = CASE WHEN excluded.lemma != '' THEN excluded.lemma ELSE word_lookups.lemma END,
                context_note = CASE
                    WHEN excluded.context_note != '' THEN excluded.context_note
                    ELSE word_lookups.context_note
                END,
                source_sentence = CASE
                    WHEN excluded.context_note != '' THEN excluded.source_sentence
                    WHEN word_lookups.context_note = '' AND excluded.source_sentence IS NOT NULL THEN excluded.source_sentence
                    ELSE word_lookups.source_sentence
                END,
                source_app = CASE WHEN excluded.source_app != '' THEN excluded.source_app ELSE word_lookups.source_app END,
                lookup_count = word_lookups.lookup_count + 1,
                last_looked_up_at = excluded.last_looked_up_at",
            params![
                id,
                trimmed_word,
                word_lower,
                trimmed_lemma,
                trimmed_note,
                clean_sentence,
                trimmed_app,
                now
            ],
        )?;

        if let Some(sentence) = clean_sentence {
            upsert_context_row(
                &conn,
                &word_lower,
                sentence,
                trimmed_note,
                trimmed_app,
                now,
                DEFAULT_MAX_WORD_CONTEXTS,
            )?;
        }

        let saved = conn.query_row(
            "SELECT id, word, word_lower, lemma, context_note, source_sentence, source_app,
                    lookup_count, first_looked_up_at, last_looked_up_at
             FROM word_lookups
             WHERE word_lower = ?1",
            params![word_lower],
            |row| {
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
            },
        )?;
        Ok(saved)
    }

    pub fn update_word_lookup_context(
        &self,
        word: &str,
        lemma: &str,
        context_note: &str,
        source_sentence: Option<&str>,
    ) -> Result<(), StorageError> {
        let word_lower = word.trim().to_ascii_lowercase();
        if word_lower.is_empty() {
            return Ok(());
        }
        let trimmed_lemma = lemma.trim();
        let trimmed_note = context_note.trim();
        let clean_sentence = source_sentence.map(str::trim).filter(|s| !s.is_empty());
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute(
            "UPDATE word_lookups
             SET lemma = CASE WHEN ?2 != '' THEN ?2 ELSE lemma END,
                 context_note = CASE
                     WHEN ?3 = '' THEN context_note
                     WHEN ?4 IS NOT NULL THEN ?3
                     WHEN source_sentence IS NULL OR context_note = '' THEN ?3
                     ELSE context_note
                 END,
                 source_sentence = CASE
                     WHEN ?3 != '' AND ?4 IS NOT NULL THEN ?4
                     ELSE source_sentence
                 END
             WHERE word_lower = ?1",
            params![word_lower, trimmed_lemma, trimmed_note, clean_sentence],
        )?;
        if let Some(sentence) = clean_sentence {
            if !trimmed_note.is_empty() {
                let context_hash = compute_context_hash(Some(sentence));
                let updated = conn.execute(
                    "UPDATE word_lookup_contexts
                     SET context_note = ?3
                     WHERE word_lower = ?1 AND context_hash = ?2",
                    params![word_lower, context_hash, trimmed_note],
                )?;
                if updated == 0 {
                    upsert_context_row(
                        &conn,
                        &word_lower,
                        sentence,
                        trimmed_note,
                        "",
                        unix_timestamp_millis(),
                        DEFAULT_MAX_WORD_CONTEXTS,
                    )?;
                }
            }
        }
        Ok(())
    }

    pub fn list_word_lookups(
        &self,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<WordLookupEntry>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let effective_limit = if limit == 0 { -1i64 } else { i64::from(limit) };
        let mut stmt = conn.prepare(
            "SELECT id, word, word_lower, lemma, context_note, source_sentence, source_app,
                    lookup_count, first_looked_up_at, last_looked_up_at
             FROM word_lookups
             ORDER BY last_looked_up_at DESC, rowid DESC
             LIMIT ?1 OFFSET ?2",
        )?;
        let rows = stmt.query_map(params![effective_limit, i64::from(offset)], |row| {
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
        })?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(row?);
        }
        Ok(entries)
    }

    pub fn delete_word_lookup(&self, id: &str) -> Result<bool, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let word_lower: Option<String> = conn
            .query_row(
                "SELECT word_lower FROM word_lookups WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;
        let affected = conn.execute("DELETE FROM word_lookups WHERE id = ?1", params![id])?;
        if let Some(wl) = word_lower {
            let card_id = word_card_id(&wl);
            conn.execute("DELETE FROM fsrs_state WHERE card_id = ?1", params![card_id])?;
        }
        Ok(affected > 0)
    }

    pub fn list_blindspot_word_lookups(
        &self,
        min_count: u32,
        limit: u32,
    ) -> Result<Vec<WordLookupEntry>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let effective_limit = if limit == 0 { -1i64 } else { i64::from(limit) };
        let mut stmt = conn.prepare(
            "SELECT id, word, word_lower, lemma, context_note, source_sentence, source_app,
                    lookup_count, first_looked_up_at, last_looked_up_at
             FROM word_lookups
             WHERE lookup_count >= ?1
             ORDER BY lookup_count DESC, last_looked_up_at DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![i64::from(min_count.max(1)), effective_limit], |row| {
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
        })?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(row?);
        }
        Ok(entries)
    }

    pub fn list_recent_word_lookups_with_contexts(
        &self,
        since_ms: i64,
        limit: u32,
        contexts_per_word: u32,
    ) -> Result<Vec<WordLookupWithContexts>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let effective_limit = if limit == 0 { -1i64 } else { i64::from(limit) };
        let ctx_limit = if contexts_per_word == 0 {
            DEFAULT_MAX_WORD_CONTEXTS as i64
        } else {
            i64::from(contexts_per_word)
        };
        let mut word_stmt = conn.prepare(
            "SELECT id, word, word_lower, lemma, context_note, source_sentence, source_app,
                    lookup_count, first_looked_up_at, last_looked_up_at
             FROM word_lookups
             WHERE last_looked_up_at >= ?1
             ORDER BY last_looked_up_at DESC, rowid DESC
             LIMIT ?2",
        )?;
        let words: Vec<WordLookupEntry> = word_stmt
            .query_map(params![since_ms, effective_limit], |row| {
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
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(word_stmt);

        let mut ctx_stmt = conn.prepare(
            "SELECT id, word_lower, context_hash, source_sentence, context_note, source_app,
                    seen_count, first_seen_at, last_seen_at
             FROM word_lookup_contexts
             WHERE word_lower = ?1
             ORDER BY last_seen_at DESC, rowid DESC
             LIMIT ?2",
        )?;

        let mut out = Vec::with_capacity(words.len());
        for entry in words {
            let contexts = ctx_stmt
                .query_map(params![entry.word_lower, ctx_limit], |row| {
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
                })?
                .collect::<Result<Vec<_>, _>>()?;
            out.push(WordLookupWithContexts { entry, contexts });
        }
        Ok(out)
    }

    pub fn list_due_review_words(
        &self,
        now_ms: i64,
        limit: u32,
    ) -> Result<Vec<DueReviewWord>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let effective_limit = if limit == 0 { -1i64 } else { i64::from(limit) };
        let mut stmt = conn.prepare(
            "SELECT w.id, w.word, w.word_lower, w.lemma, w.context_note, w.source_sentence,
                    w.source_app, w.lookup_count, w.first_looked_up_at, w.last_looked_up_at,
                    f.card_id, f.stability, f.difficulty, f.due_at, f.reps, f.lapses, f.updated_at
             FROM fsrs_state f
             INNER JOIN word_lookups w ON w.word_lower = substr(f.card_id, 6)
             WHERE f.due_at <= ?1
               AND f.card_id >= 'word:'
               AND f.card_id < 'word;'
             ORDER BY f.due_at ASC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![now_ms, effective_limit], |row| {
            Ok(DueReviewWord {
                entry: WordLookupEntry {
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
                },
                fsrs: FsrsCardState {
                    card_id: row.get(10)?,
                    stability: row.get(11)?,
                    difficulty: row.get(12)?,
                    due_at: row.get(13)?,
                    reps: row.get::<_, i64>(14)?.max(0) as u64,
                    lapses: row.get::<_, i64>(15)?.max(0) as u64,
                    updated_at: row.get(16)?,
                },
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_word_fsrs_state(&self, word: &str) -> Result<Option<FsrsCardState>, StorageError> {
        let word_lower = word.trim().to_ascii_lowercase();
        if word_lower.is_empty() {
            return Ok(None);
        }
        let card_id = word_card_id(&word_lower);
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let row = conn
            .query_row(
                "SELECT card_id, stability, difficulty, due_at, reps, lapses, updated_at
                 FROM fsrs_state
                 WHERE card_id = ?1",
                params![card_id],
                |row| {
                    Ok(FsrsCardState {
                        card_id: row.get(0)?,
                        stability: row.get(1)?,
                        difficulty: row.get(2)?,
                        due_at: row.get(3)?,
                        reps: row.get::<_, i64>(4)?.max(0) as u64,
                        lapses: row.get::<_, i64>(5)?.max(0) as u64,
                        updated_at: row.get(6)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn upsert_word_review_rating(
        &self,
        word: &str,
        rating: FsrsRating,
        now_ms: i64,
    ) -> Result<FsrsCardState, StorageError> {
        let word_lower = word.trim().to_ascii_lowercase();
        if word_lower.is_empty() {
            return Err(StorageError::Validation("word cannot be empty".into()));
        }
        let card_id = word_card_id(&word_lower);
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let existing = conn
            .query_row(
                "SELECT card_id, stability, difficulty, due_at, reps, lapses, updated_at
                 FROM fsrs_state
                 WHERE card_id = ?1",
                params![card_id],
                |row| {
                    Ok(FsrsCardState {
                        card_id: row.get(0)?,
                        stability: row.get(1)?,
                        difficulty: row.get(2)?,
                        due_at: row.get(3)?,
                        reps: row.get::<_, i64>(4)?.max(0) as u64,
                        lapses: row.get::<_, i64>(5)?.max(0) as u64,
                        updated_at: row.get(6)?,
                    })
                },
            )
            .optional()?;

        let next = fsrs::schedule_review(&card_id, existing.as_ref(), rating, now_ms);
        conn.execute(
            "INSERT INTO fsrs_state (card_id, stability, difficulty, due_at, reps, lapses, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(card_id) DO UPDATE SET
               stability = excluded.stability,
               difficulty = excluded.difficulty,
               due_at = excluded.due_at,
               reps = excluded.reps,
               lapses = excluded.lapses,
               updated_at = excluded.updated_at",
            params![
                next.card_id,
                next.stability,
                next.difficulty,
                next.due_at,
                next.reps as i64,
                next.lapses as i64,
                next.updated_at,
            ],
        )?;
        Ok(next)
    }

    pub fn get_previous_word_lookup(
        &self,
        word: &str,
    ) -> Result<Option<PreviousWordLookup>, StorageError> {
        let word_lower = word.trim().to_ascii_lowercase();
        if word_lower.is_empty() {
            return Ok(None);
        }
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let row = conn
            .query_row(
                "SELECT source_app, last_looked_up_at, source_sentence
                 FROM word_lookups
                 WHERE word_lower = ?1",
                params![word_lower],
                |row| {
                    Ok(PreviousWordLookup {
                        source_app: row.get(0)?,
                        last_seen_at: row.get(1)?,
                        source_sentence: row.get(2)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn list_word_lookup_contexts(
        &self,
        word: &str,
    ) -> Result<Vec<WordLookupContextEntry>, StorageError> {
        let word_lower = word.trim().to_ascii_lowercase();
        if word_lower.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let mut stmt = conn.prepare(
            "SELECT id, word_lower, context_hash, source_sentence, context_note, source_app,
                    seen_count, first_seen_at, last_seen_at
             FROM word_lookup_contexts
             WHERE word_lower = ?1
             ORDER BY last_seen_at DESC, rowid DESC",
        )?;
        let rows = stmt.query_map(params![word_lower], |row| {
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
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_preference(&self, key: &str) -> Result<Option<String>, StorageError> {
        let trimmed = key.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let value = conn
            .query_row(
                "SELECT value FROM app_preferences WHERE key = ?1",
                params![trimmed],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        Ok(value)
    }

    pub fn set_preference(&self, key: &str, value: &str) -> Result<(), StorageError> {
        let trimmed = key.trim();
        if trimmed.is_empty() {
            return Err(StorageError::Validation("preference key cannot be empty".into()));
        }
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute(
            "INSERT INTO app_preferences (key, value, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET
               value = excluded.value,
               updated_at = excluded.updated_at",
            params![trimmed, value, unix_timestamp_secs()],
        )?;
        Ok(())
    }

    pub fn list_preferences(&self) -> Result<std::collections::HashMap<String, String>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let mut stmt = conn.prepare("SELECT key, value FROM app_preferences")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut map = std::collections::HashMap::new();
        for row in rows {
            let (k, v) = row?;
            map.insert(k, v);
        }
        Ok(map)
    }

    pub fn get_privacy_blacklist(&self) -> Result<Vec<String>, StorageError> {
        if let Some(raw) = self.get_preference(PREF_PRIVACY_BLACKLIST_APPS)? {
            if let Ok(parsed) = serde_json::from_str::<Vec<String>>(&raw) {
                return Ok(parsed);
            }
        }
        Ok(DEFAULT_PRIVACY_BLACKLIST_APPS
            .iter()
            .map(|s| (*s).to_string())
            .collect())
    }

    pub fn set_privacy_blacklist(&self, apps: &[String]) -> Result<Vec<String>, StorageError> {
        let cleaned: Vec<String> = apps
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let encoded = serde_json::to_string(&cleaned)
            .map_err(|e| StorageError::Validation(e.to_string()))?;
        self.set_preference(PREF_PRIVACY_BLACKLIST_APPS, &encoded)?;
        Ok(cleaned)
    }

    pub fn get_word_lookup_provider_id(&self) -> Result<Option<String>, StorageError> {
        Ok(self
            .get_preference(PREF_WORD_LOOKUP_PROVIDER_ID)?
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty()))
    }

    pub fn get_selected_provider_id(&self) -> Result<Option<String>, StorageError> {
        Ok(self
            .get_preference(PREF_SELECTED_PROVIDER_ID)?
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty()))
    }

    pub fn set_selected_provider_id(
        &self,
        provider_id: Option<&str>,
    ) -> Result<Option<String>, StorageError> {
        let cleaned = provider_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        self.set_preference(PREF_SELECTED_PROVIDER_ID, cleaned.as_deref().unwrap_or(""))?;
        Ok(cleaned)
    }

    pub fn get_word_escalation_provider_id(&self) -> Result<Option<String>, StorageError> {
        Ok(self
            .get_preference(PREF_WORD_ESCALATION_PROVIDER_ID)?
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty()))
    }

    pub fn set_word_escalation_provider_id(
        &self,
        provider_id: Option<&str>,
    ) -> Result<(), StorageError> {
        let value = provider_id.map(str::trim).unwrap_or("");
        self.set_preference(PREF_WORD_ESCALATION_PROVIDER_ID, value)
    }

    pub fn get_heuristic_gloss_mode(&self) -> Result<bool, StorageError> {
        Ok(self
            .get_preference(PREF_HEURISTIC_GLOSS_MODE)?
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "true" | "1" | "on"))
            .unwrap_or(false))
    }

    pub fn set_heuristic_gloss_mode(&self, enabled: bool) -> Result<(), StorageError> {
        self.set_preference(PREF_HEURISTIC_GLOSS_MODE, if enabled { "true" } else { "false" })
    }

    pub fn get_main_window_size_preset(&self) -> Result<String, StorageError> {
        let raw = self.get_preference(PREF_MAIN_WINDOW_SIZE_PRESET)?;
        let preset = raw
            .as_deref()
            .map(crate::os::floating_window::MainWindowSizePreset::parse)
            .unwrap_or(crate::os::floating_window::MainWindowSizePreset::Single);
        Ok(preset.as_str().to_string())
    }

    pub fn set_main_window_size_preset(&self, preset: &str) -> Result<(), StorageError> {
        let normalized = crate::os::floating_window::MainWindowSizePreset::parse(preset).as_str();
        self.set_preference(PREF_MAIN_WINDOW_SIZE_PRESET, normalized)
    }

    pub fn get_word_lookup_cache(
        &self,
        word: &str,
        context_sentence: Option<&str>,
    ) -> Result<Option<WordLookupCacheEntry>, StorageError> {
        let word_lower = word.trim().to_ascii_lowercase();
        if word_lower.is_empty() {
            return Ok(None);
        }
        let context_hash = compute_context_hash(context_sentence);
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let entry = conn
            .query_row(
                "SELECT word_lower, context_hash, provider_id, model, raw_json, created_at, last_hit_at
                 FROM word_lookup_cache
                 WHERE word_lower = ?1 AND context_hash = ?2",
                params![word_lower, context_hash],
                |row| {
                    Ok(WordLookupCacheEntry {
                        word_lower: row.get(0)?,
                        context_hash: row.get(1)?,
                        provider_id: row.get(2)?,
                        model: row.get(3)?,
                        raw_json: row.get(4)?,
                        created_at: row.get(5)?,
                        last_hit_at: row.get(6)?,
                    })
                },
            )
            .optional()?;
        if entry.is_some() {
            let now = unix_timestamp_millis();
            let _ = conn.execute(
                "UPDATE word_lookup_cache SET last_hit_at = ?3
                 WHERE word_lower = ?1 AND context_hash = ?2",
                params![word_lower, context_hash, now],
            );
        }
        Ok(entry)
    }

    pub fn put_word_lookup_cache(
        &self,
        word: &str,
        context_sentence: Option<&str>,
        provider_id: &str,
        model: &str,
        raw_json: &str,
    ) -> Result<(), StorageError> {
        let word_lower = word.trim().to_ascii_lowercase();
        if word_lower.is_empty() || raw_json.trim().is_empty() {
            return Ok(());
        }
        let context_hash = compute_context_hash(context_sentence);
        let now = unix_timestamp_millis();
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute(
            "INSERT INTO word_lookup_cache (word_lower, context_hash, provider_id, model, raw_json, created_at, last_hit_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
             ON CONFLICT(word_lower, context_hash) DO UPDATE SET
               provider_id = excluded.provider_id,
               model = excluded.model,
               raw_json = excluded.raw_json,
               last_hit_at = excluded.last_hit_at",
            params![word_lower, context_hash, provider_id, model, raw_json, now],
        )?;
        conn.execute(
            "DELETE FROM word_lookup_cache
             WHERE (word_lower, context_hash) IN (
                 SELECT word_lower, context_hash FROM word_lookup_cache
                 ORDER BY last_hit_at DESC
                 LIMIT -1 OFFSET ?1
             )",
            params![MAX_WORD_CACHE_ROWS as i64],
        )?;
        Ok(())
    }

    pub fn upgrade_word_lookup_cache(
        &self,
        word: &str,
        context_sentence: Option<&str>,
        l2_provider_id: &str,
        upgraded_model: &str,
        upgraded_raw_json: &str,
    ) -> Result<(), StorageError> {
        let word_lower = word.trim().to_ascii_lowercase();
        if word_lower.is_empty() || upgraded_raw_json.trim().is_empty() {
            return Ok(());
        }
        let context_hash = compute_context_hash(context_sentence);
        let now = unix_timestamp_millis();
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute(
            "INSERT INTO word_lookup_cache (word_lower, context_hash, provider_id, model, raw_json, created_at, last_hit_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
             ON CONFLICT(word_lower, context_hash) DO UPDATE SET
               model = excluded.model,
               raw_json = excluded.raw_json,
               last_hit_at = excluded.last_hit_at",
            params![
                word_lower,
                context_hash,
                l2_provider_id,
                upgraded_model,
                upgraded_raw_json,
                now
            ],
        )?;
        conn.execute(
            "DELETE FROM word_lookup_cache
             WHERE (word_lower, context_hash) IN (
                 SELECT word_lower, context_hash FROM word_lookup_cache
                 ORDER BY last_hit_at DESC
                 LIMIT -1 OFFSET ?1
             )",
            params![MAX_WORD_CACHE_ROWS as i64],
        )?;
        Ok(())
    }

    pub fn upsert_imported_dictionary(&self, rec: &ImportedDictRecord) -> Result<(), StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute(
            "INSERT INTO imported_dictionaries (
                id, kind, title, mdx_path, mdd_path, idx_path, entry_count, enabled, sort_order, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(id) DO UPDATE SET
                title = excluded.title,
                mdx_path = excluded.mdx_path,
                mdd_path = excluded.mdd_path,
                idx_path = excluded.idx_path,
                entry_count = excluded.entry_count,
                enabled = excluded.enabled,
                sort_order = excluded.sort_order",
            params![
                rec.id,
                rec.kind,
                rec.title,
                rec.mdx_path,
                rec.mdd_path,
                rec.idx_path,
                rec.entry_count as i64,
                if rec.enabled { 1i64 } else { 0i64 },
                rec.sort_order,
                rec.created_at
            ],
        )?;
        Ok(())
    }

    pub fn list_imported_dictionaries(&self) -> Result<Vec<ImportedDictRecord>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let mut stmt = conn.prepare(
            "SELECT id, kind, title, mdx_path, mdd_path, idx_path, entry_count, enabled, sort_order, created_at
             FROM imported_dictionaries
             ORDER BY sort_order ASC, created_at ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(ImportedDictRecord {
                id: row.get(0)?,
                kind: row.get(1)?,
                title: row.get(2)?,
                mdx_path: row.get(3)?,
                mdd_path: row.get(4)?,
                idx_path: row.get(5)?,
                entry_count: row.get::<_, i64>(6)?.max(0) as u64,
                enabled: row.get::<_, i64>(7)? != 0,
                sort_order: row.get(8)?,
                created_at: row.get(9)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn delete_imported_dictionary(&self, id: &str) -> Result<Option<ImportedDictRecord>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let existing = conn
            .query_row(
                "SELECT id, kind, title, mdx_path, mdd_path, idx_path, entry_count, enabled, sort_order, created_at
                 FROM imported_dictionaries WHERE id = ?1",
                params![id],
                |row| {
                    Ok(ImportedDictRecord {
                        id: row.get(0)?,
                        kind: row.get(1)?,
                        title: row.get(2)?,
                        mdx_path: row.get(3)?,
                        mdd_path: row.get(4)?,
                        idx_path: row.get(5)?,
                        entry_count: row.get::<_, i64>(6)?.max(0) as u64,
                        enabled: row.get::<_, i64>(7)? != 0,
                        sort_order: row.get(8)?,
                        created_at: row.get(9)?,
                    })
                },
            )
            .optional()?;
        if existing.is_some() {
            conn.execute("DELETE FROM imported_dictionaries WHERE id = ?1", params![id])?;
        }
        Ok(existing)
    }

    pub fn set_imported_dictionary_enabled(&self, id: &str, enabled: bool) -> Result<bool, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let affected = conn.execute(
            "UPDATE imported_dictionaries SET enabled = ?2 WHERE id = ?1",
            params![id, if enabled { 1i64 } else { 0i64 }],
        )?;
        Ok(affected > 0)
    }
}

fn upsert_context_row(
    conn: &Connection,
    word_lower: &str,
    sentence: &str,
    context_note: &str,
    source_app: &str,
    now: i64,
    max_contexts: usize,
) -> Result<(), StorageError> {
    let context_hash = compute_context_hash(Some(sentence));
    let seq = CARD_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let id = format!("wlc-{now}-{seq:06}");
    conn.execute(
        "INSERT INTO word_lookup_contexts (
            id, word_lower, context_hash, source_sentence, context_note, source_app,
            seen_count, first_seen_at, last_seen_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?7)
         ON CONFLICT(word_lower, context_hash) DO UPDATE SET
            context_note = CASE
                WHEN excluded.context_note != '' THEN excluded.context_note
                ELSE word_lookup_contexts.context_note
            END,
            source_app = CASE
                WHEN excluded.source_app != '' THEN excluded.source_app
                ELSE word_lookup_contexts.source_app
            END,
            seen_count = word_lookup_contexts.seen_count + 1,
            last_seen_at = excluded.last_seen_at",
        params![id, word_lower, context_hash, sentence, context_note, source_app, now],
    )?;
    conn.execute(
        "DELETE FROM word_lookup_contexts
         WHERE word_lower = ?1
           AND id NOT IN (
               SELECT id FROM word_lookup_contexts
               WHERE word_lower = ?1
               ORDER BY last_seen_at DESC, rowid DESC
               LIMIT ?2
           )",
        params![word_lower, max_contexts as i64],
    )?;
    Ok(())
}

pub fn default_providers() -> Vec<ProviderConfig> {
    serde_json::from_str(DEFAULT_PROVIDERS_JSON)
        .expect("src/domain/default-providers.json must deserialize into Vec<ProviderConfig>")
}

pub fn default_actions() -> Vec<CustomAction> {
    vec![
        CustomAction {
            id: "act-english-structure".into(),
            name: "English Structure Analysis".into(),
            system_prompt: "Analyze English sentence syntax using Xuan Yuan-yu's grammar framework and return valid StructuredGrammarCard JSON.".into(),
            is_built_in: true,
            render_mode: RenderMode::Unified3Layer,
            html_template: None,
            css_template: None,
        },
        CustomAction {
            id: "act-compact-html".into(),
            name: "Compact HTML Card".into(),
            system_prompt: "Provide a concise Simplified Chinese grammatical breakdown (sentence backbone, clauses, and natural translation) in clean plain text or HTML snippets.".into(),
            is_built_in: true,
            render_mode: RenderMode::CustomHtml,
            html_template: Some(
                "<section class=\"compact-card\">\n  <header class=\"compact-source\">{{sourceText}}</header>\n  <div class=\"compact-body\">{{content}}</div>\n</section>".into(),
            ),
            css_template: Some(
                ".compact-card { padding: 16px 18px; border-radius: 12px; border: 1px solid rgba(148,163,184,0.28); line-height: 1.65; }\n.compact-source { font-weight: 600; font-size: 15px; margin-bottom: 10px; }\n.compact-body { font-size: 13.5px; white-space: pre-wrap; opacity: 0.92; }".into(),
            ),
        },
    ]
}

fn split_provider_fields(
    config: &ProviderConfig,
) -> (&str, &'static str, &str, &str, &str, &str) {
    match config {
        ProviderConfig::Ollama {
            id,
            name,
            base_url,
            model,
        } => (id, "ollama", name, base_url, "", model),
        ProviderConfig::OpenaiCompatible {
            id,
            name,
            base_url,
            api_key_ref,
            model,
        } => (id, "openai-compatible", name, base_url, api_key_ref, model),
        ProviderConfig::Anthropic {
            id,
            name,
            base_url,
            api_key_ref,
            model,
        } => (id, "anthropic", name, base_url, api_key_ref, model),
    }
}

fn build_provider(
    id: String,
    kind: &str,
    name: String,
    base_url: String,
    api_key_ref: String,
    model: String,
) -> Result<ProviderConfig, StorageError> {
    match kind {
        "ollama" => Ok(ProviderConfig::Ollama {
            id,
            name,
            base_url,
            model,
        }),
        "openai-compatible" => Ok(ProviderConfig::OpenaiCompatible {
            id,
            name,
            base_url,
            api_key_ref,
            model,
        }),
        "anthropic" => Ok(ProviderConfig::Anthropic {
            id,
            name,
            base_url,
            api_key_ref,
            model,
        }),
        other => Err(StorageError::CorruptData(format!(
            "unknown provider kind: {other}"
        ))),
    }
}

fn render_mode_to_str(mode: RenderMode) -> &'static str {
    match mode {
        RenderMode::Unified3Layer => "unified-3layer",
        RenderMode::CustomHtml => "custom-html",
    }
}

fn str_to_render_mode(raw: &str) -> Result<RenderMode, StorageError> {
    match raw {
        "unified-3layer" => Ok(RenderMode::Unified3Layer),
        "custom-html" => Ok(RenderMode::CustomHtml),
        other => Err(StorageError::CorruptData(format!(
            "unknown render mode: {other}"
        ))),
    }
}

fn unix_timestamp_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn unix_timestamp_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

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
    fn upgrades_legacy_unedited_default_models_while_preserving_custom_edits() {
        let storage = Storage::open_in_memory().expect("open storage");

        storage
            .upsert_provider(&ProviderConfig::OpenaiCompatible {
                id: "prov-openai".into(),
                name: "Cloud OpenAI".into(),
                base_url: "https://api.openai.com/v1".into(),
                api_key_ref: "key:openai".into(),
                model: "gpt-4.1-mini".into(),
            })
            .expect("insert legacy openai");
        storage
            .upsert_provider(&ProviderConfig::Anthropic {
                id: "prov-anthropic".into(),
                name: "My Custom Claude".into(),
                base_url: "https://api.anthropic.com".into(),
                api_key_ref: "key:anthropic".into(),
                model: "my-custom-claude-endpoint".into(),
            })
            .expect("insert custom anthropic");
        storage
            .upsert_provider(&ProviderConfig::OpenaiCompatible {
                id: "provider-deepseek".into(),
                name: "Corp DeepSeek Proxy".into(),
                base_url: "https://proxy.corp.internal/v1".into(),
                api_key_ref: "key:corp-deepseek".into(),
                model: "deepseek-chat".into(),
            })
            .expect("insert customized deepseek with legacy model");
        storage
            .upsert_provider(&ProviderConfig::OpenaiCompatible {
                id: "provider-gemini".into(),
                name: "Google · Gemini 3.8 Flash".into(),
                base_url: "https://generativelanguage.googleapis.com/v1beta/openai".into(),
                api_key_ref: "gemini".into(),
                model: "gemini-2.5-flash".into(),
            })
            .expect("insert user-pinned legacy gemini model");

        storage.seed_defaults().expect("re-run seed_defaults");

        assert_eq!(
            storage.get_provider("prov-openai").expect("get openai"),
            Some(ProviderConfig::OpenaiCompatible {
                id: "prov-openai".into(),
                name: "OpenAI · GPT-6.2 Sol".into(),
                base_url: "https://api.openai.com/v1".into(),
                api_key_ref: "key:openai".into(),
                model: "gpt-6.2-sol".into(),
            })
        );
        assert_eq!(
            storage.get_provider("prov-anthropic").expect("get anthropic"),
            Some(ProviderConfig::Anthropic {
                id: "prov-anthropic".into(),
                name: "My Custom Claude".into(),
                base_url: "https://api.anthropic.com".into(),
                api_key_ref: "key:anthropic".into(),
                model: "my-custom-claude-endpoint".into(),
            })
        );
        assert_eq!(
            storage
                .get_provider("provider-deepseek")
                .expect("get customized deepseek"),
            Some(ProviderConfig::OpenaiCompatible {
                id: "provider-deepseek".into(),
                name: "Corp DeepSeek Proxy".into(),
                base_url: "https://proxy.corp.internal/v1".into(),
                api_key_ref: "key:corp-deepseek".into(),
                model: "deepseek-chat".into(),
            })
        );
        assert_eq!(
            storage
                .get_provider("provider-gemini")
                .expect("get pinned gemini"),
            Some(ProviderConfig::OpenaiCompatible {
                id: "provider-gemini".into(),
                name: "Google · Gemini 3.8 Flash".into(),
                base_url: "https://generativelanguage.googleapis.com/v1beta/openai".into(),
                api_key_ref: "gemini".into(),
                model: "gemini-2.5-flash".into(),
            })
        );
    }

    #[test]
    fn crud_round_trips_for_providers_api_keys_actions_and_history() {
        let storage = Storage::open_in_memory().expect("open storage");

        let custom_provider = ProviderConfig::OpenaiCompatible {
            id: "prov-deepseek".into(),
            name: "DeepSeek".into(),
            base_url: "https://api.deepseek.com/v1".into(),
            api_key_ref: "key:deepseek".into(),
            model: "deepseek-chat".into(),
        };
        storage
            .upsert_provider(&custom_provider)
            .expect("insert provider");
        assert_eq!(
            storage.get_provider("prov-deepseek").expect("get provider"),
            Some(custom_provider)
        );

        let updated_provider = ProviderConfig::OpenaiCompatible {
            id: "prov-deepseek".into(),
            name: "DeepSeek V3".into(),
            base_url: "https://api.deepseek.com/v1".into(),
            api_key_ref: "key:deepseek".into(),
            model: "deepseek-reasoner".into(),
        };
        storage
            .upsert_provider(&updated_provider)
            .expect("update provider");
        assert_eq!(
            storage.get_provider("prov-deepseek").expect("get updated"),
            Some(updated_provider)
        );

        storage
            .set_api_key("key:deepseek", "sk-secret-123")
            .expect("set api key");
        assert_eq!(
            storage.get_api_key("key:deepseek").expect("get api key"),
            Some("sk-secret-123".to_string())
        );
        assert_eq!(
            storage.list_api_key_refs().expect("list refs"),
            vec!["key:deepseek".to_string()]
        );

        let custom_action = CustomAction {
            id: "act-vocab".into(),
            name: "Clause Highlighter".into(),
            system_prompt: "Highlight clauses.".into(),
            is_built_in: false,
            render_mode: RenderMode::CustomHtml,
            html_template: Some("<article>{{content}}</article>".into()),
            css_template: Some("article { padding: 8px; }".into()),
        };
        storage.upsert_action(&custom_action).expect("insert action");
        assert_eq!(
            storage.get_action("act-vocab").expect("get action"),
            Some(custom_action)
        );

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
                .set_api_key("key:openai", "sk-persisted")
                .expect("save key");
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
                reopened.get_api_key("key:openai").expect("read key"),
                Some("sk-persisted".to_string())
            );
            let history = reopened.list_history(10, 0).expect("read history");
            assert_eq!(history.len(), 1);
            assert_eq!(history[0].source_text, "Persisted sentence.");
        }

        let _ = std::fs::remove_dir_all(&tmp_dir);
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
    fn word_lookups_upsert_increments_count_preserves_context_and_deletes() {
        let storage = Storage::open_in_memory().expect("in-memory db");

        let first = storage
            .record_word_lookup(&WordLookupInput {
                word: "Sanction".into(),
                lemma: "sanction".into(),
                context_note: "批准；认可".into(),
                source_sentence: Some("The board refused to sanction the overrun.".into()),
                source_app: "Google Chrome".into(),
            })
            .expect("first lookup");
        assert_eq!(first.word_lower, "sanction");
        assert_eq!(first.lookup_count, 1);
        assert_eq!(first.context_note, "批准；认可");

        let second = storage
            .record_word_lookup(&WordLookupInput {
                word: "sanction".into(),
                lemma: "".into(),
                context_note: "".into(),
                source_sentence: None,
                source_app: "".into(),
            })
            .expect("second lookup");
        assert_eq!(second.id, first.id);
        assert_eq!(second.lookup_count, 2);
        assert_eq!(second.lemma, "sanction");
        assert_eq!(second.context_note, "批准；认可");
        assert_eq!(
            second.source_sentence.as_deref(),
            Some("The board refused to sanction the overrun.")
        );
        assert_eq!(second.source_app, "Google Chrome");

        storage
            .update_word_lookup_context(
                "sanction",
                "sanction",
                "制裁（无上下文通用义）",
                None,
            )
            .expect("context-free update must not overwrite existing contextual pair");
        let after_no_ctx = storage.list_word_lookups(0, 0).expect("list all lookups");
        assert_eq!(after_no_ctx.len(), 1);
        assert_eq!(after_no_ctx[0].context_note, "批准；认可");
        assert_eq!(
            after_no_ctx[0].source_sentence.as_deref(),
            Some("The board refused to sanction the overrun.")
        );

        storage
            .update_word_lookup_context(
                "sanction",
                "sanction",
                "制裁",
                Some("The council voted to impose a sanction."),
            )
            .expect("contextual update replaces sentence and note together");
        let listed = storage.list_word_lookups(10, 0).expect("list lookups");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].context_note, "制裁");
        assert_eq!(
            listed[0].source_sentence.as_deref(),
            Some("The council voted to impose a sanction.")
        );
        assert_eq!(listed[0].lookup_count, 2);

        assert!(storage.delete_word_lookup(&first.id).expect("delete lookup"));
        assert!(storage.list_word_lookups(10, 0).expect("list after delete").is_empty());
    }

    #[test]
    fn phase2_migration_backfills_v030_and_enforces_rolling_contexts_and_cache() {
        let storage = Storage::open_in_memory().expect("in-memory db");
        storage.migrate().expect("re-running migration is idempotent");

        assert!(storage.get_previous_word_lookup("sanction").expect("prev").is_none());

        let _ = storage
            .record_word_lookup(&WordLookupInput {
                word: "sanction".into(),
                lemma: "sanction".into(),
                context_note: "批准".into(),
                source_sentence: Some("The board refused to sanction the overrun.".into()),
                source_app: "Safari".into(),
            })
            .expect("first lookup");

        let prev = storage
            .get_previous_word_lookup("sanction")
            .expect("prev lookup")
            .expect("should have previous");
        assert_eq!(prev.source_app, "Safari");
        assert_eq!(
            prev.source_sentence.as_deref(),
            Some("The board refused to sanction the overrun.")
        );

        let _ = storage
            .record_word_lookup(&WordLookupInput {
                word: "sanction".into(),
                lemma: "sanction".into(),
                context_note: "批准（复查）".into(),
                source_sentence: Some("  The   board refused to\nsanction the overrun. ".into()),
                source_app: "Preview".into(),
            })
            .expect("whitespace-identical sentence deduplicates");
        assert_eq!(
            storage
                .list_word_lookup_contexts("sanction")
                .expect("contexts")
                .len(),
            1
        );

        for i in 0..6 {
            let _ = storage
                .record_word_lookup(&WordLookupInput {
                    word: "sanction".into(),
                    lemma: "sanction".into(),
                    context_note: format!("释义 {i}"),
                    source_sentence: Some(format!("Distinct sentence number {i}.")),
                    source_app: "Code".into(),
                })
                .expect("distinct lookup");
        }
        let contexts = storage
            .list_word_lookup_contexts("sanction")
            .expect("capped contexts");
        assert_eq!(contexts.len(), DEFAULT_MAX_WORD_CONTEXTS);
        assert_eq!(contexts[0].source_sentence, "Distinct sentence number 5.");

        storage
            .put_word_lookup_cache(
                "sanction",
                Some("The board refused to sanction the overrun."),
                "prov-fast",
                "gpt-4.1-nano",
                r#"{"context_meaning":"批准"}"#,
            )
            .expect("put cache");
        let cached = storage
            .get_word_lookup_cache(
                "SANCTION",
                Some("  The  board refused to sanction the overrun. "),
            )
            .expect("get cache")
            .expect("cache hit");
        assert_eq!(cached.model, "gpt-4.1-nano");
        assert_eq!(cached.raw_json, r#"{"context_meaning":"批准"}"#);

        let default_bl = storage.get_privacy_blacklist().expect("default blacklist");
        assert!(default_bl.iter().any(|a| a == "1Password"));
        assert!(default_bl.iter().any(|a| a == "Keychain Access"));
        let saved_bl = storage
            .set_privacy_blacklist(&["1Password".into(), "  ".into(), "WeChat".into()])
            .expect("set blacklist");
        assert_eq!(saved_bl, vec!["1Password", "WeChat"]);
        assert_eq!(
            storage.get_privacy_blacklist().expect("read blacklist"),
            vec!["1Password", "WeChat"]
        );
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

    #[test]
    fn blindspot_and_recent_with_contexts_queries_filter_and_order_correctly() {
        let storage = Storage::open_in_memory().unwrap();
        let now = unix_timestamp_millis();

        for i in 0..4 {
            storage
                .record_word_lookup(&WordLookupInput {
                    word: "ubiquitous".into(),
                    lemma: "ubiquitous".into(),
                    context_note: "无处不在的".into(),
                    source_sentence: Some(format!("Sensors are ubiquitous in case {i}.")),
                    source_app: "Safari".into(),
                })
                .unwrap();
        }
        for i in 0..3 {
            storage
                .record_word_lookup(&WordLookupInput {
                    word: "ephemeral".into(),
                    lemma: "ephemeral".into(),
                    context_note: "短暂的".into(),
                    source_sentence: Some(format!("Fame is ephemeral ({i}).")),
                    source_app: "Chrome".into(),
                })
                .unwrap();
        }
        storage
            .record_word_lookup(&WordLookupInput {
                word: "rare".into(),
                lemma: "rare".into(),
                context_note: "稀有的".into(),
                source_sentence: Some("A rare sighting.".into()),
                source_app: "Safari".into(),
            })
            .unwrap();

        {
            let conn = storage.conn.lock().unwrap();
            let ten_days_ago = now - 10 * MS_PER_DAY;
            conn.execute(
                "UPDATE word_lookups SET last_looked_up_at = ?1 WHERE word_lower = 'rare'",
                params![ten_days_ago],
            )
            .unwrap();
        }

        let blindspots = storage.list_blindspot_word_lookups(3, 10).unwrap();
        assert_eq!(blindspots.len(), 2);
        assert_eq!(blindspots[0].word_lower, "ubiquitous");
        assert_eq!(blindspots[0].lookup_count, 4);
        assert_eq!(blindspots[1].word_lower, "ephemeral");
        assert_eq!(blindspots[1].lookup_count, 3);

        let recent = storage
            .list_recent_word_lookups_with_contexts(now - 7 * MS_PER_DAY, 10, 2)
            .unwrap();
        assert_eq!(recent.len(), 2);
        assert!(recent.iter().all(|w| w.entry.word_lower != "rare"));
        let ubiq = recent.iter().find(|w| w.entry.word_lower == "ubiquitous").unwrap();
        assert_eq!(ubiq.contexts.len(), 2);
    }

    #[test]
    fn delete_word_lookup_cascades_to_fsrs_state() {
        let storage = Storage::open_in_memory().unwrap();
        let now = unix_timestamp_millis();

        let first = storage
            .record_word_lookup(&WordLookupInput {
                word: "Mitigate".into(),
                lemma: "mitigate".into(),
                context_note: "缓解".into(),
                source_sentence: Some("Policies mitigate risk.".into()),
                source_app: "Safari".into(),
            })
            .unwrap();
        let _second = storage
            .record_word_lookup(&WordLookupInput {
                word: "Candor".into(),
                lemma: "candor".into(),
                context_note: "坦诚".into(),
                source_sentence: Some("She spoke with candor.".into()),
                source_app: "Safari".into(),
            })
            .unwrap();

        storage
            .upsert_word_review_rating("mitigate", FsrsRating::Again, now)
            .unwrap();
        storage
            .upsert_word_review_rating("candor", FsrsRating::Again, now)
            .unwrap();

        assert!(storage.get_word_fsrs_state("mitigate").unwrap().is_some());
        assert!(storage.get_word_fsrs_state("candor").unwrap().is_some());

        let deleted = storage.delete_word_lookup(&first.id).unwrap();
        assert!(deleted);
        assert!(
            storage.get_word_fsrs_state("mitigate").unwrap().is_none(),
            "deleting word_lookup must cascade-delete its fsrs_state row"
        );
        assert!(
            storage.get_word_fsrs_state("candor").unwrap().is_some(),
            "unrelated fsrs_state rows must stay intact"
        );
    }

    #[test]
    fn vocab_review_queries_meet_10ms_p99_on_1000_seeded_rows() {
        let storage = Storage::open_in_memory().unwrap();
        let now = 1_750_000_000_000i64;

        {
            let mut conn = storage.conn.lock().unwrap();
            let tx = conn.transaction().unwrap();
            for i in 0..1000i64 {
                let word = format!("term{i:04}");
                let count = (i % 7) + 1;
                let ts = now - (i * 60_000);
                tx.execute(
                    "INSERT INTO word_lookups (
                        id, word, word_lower, lemma, context_note, source_sentence, source_app,
                        lookup_count, first_looked_up_at, last_looked_up_at
                     ) VALUES (?1, ?2, ?2, ?2, '释义', 'Sample context sentence.', 'Safari', ?3, ?4, ?4)",
                    params![format!("wl-seed-{i:04}"), word, count, ts],
                )
                .unwrap();

                let due_offset = if i % 2 == 0 {
                    -((i + 1) * 1_000)
                } else {
                    (i + 1) * 60_000
                };
                tx.execute(
                    "INSERT INTO fsrs_state (
                        card_id, stability, difficulty, due_at, reps, lapses, updated_at
                     ) VALUES (?1, 3.7, 5.1, ?2, 1, 0, ?3)",
                    params![format!("word:{word}"), now + due_offset, ts],
                )
                .unwrap();
            }
            tx.commit().unwrap();
        }

        let iterations = 100usize;
        let mut blindspot_us = Vec::with_capacity(iterations);
        let mut due_us = Vec::with_capacity(iterations);

        for _ in 0..iterations {
            let t0 = std::time::Instant::now();
            let b = storage.list_blindspot_word_lookups(3, 50).unwrap();
            blindspot_us.push(t0.elapsed().as_micros());
            assert_eq!(b.len(), 50);

            let t1 = std::time::Instant::now();
            let d = storage.list_due_review_words(now, 50).unwrap();
            due_us.push(t1.elapsed().as_micros());
            assert_eq!(d.len(), 50);
            assert!(d.windows(2).all(|w| w[0].fsrs.due_at <= w[1].fsrs.due_at));
        }

        blindspot_us.sort_unstable();
        due_us.sort_unstable();
        let blindspot_p99_ms = blindspot_us[98] as f64 / 1000.0;
        let due_p99_ms = due_us[98] as f64 / 1000.0;

        eprintln!(
            "[bench 1000 rows] list_blindspot_word_lookups p99={blindspot_p99_ms:.3}ms, list_due_review_words p99={due_p99_ms:.3}ms"
        );
        assert!(
            blindspot_p99_ms <= 10.0,
            "list_blindspot_word_lookups p99 {blindspot_p99_ms:.3}ms exceeded 10ms"
        );
        assert!(
            due_p99_ms <= 10.0,
            "list_due_review_words p99 {due_p99_ms:.3}ms exceeded 10ms"
        );
    }

    #[test]
    fn main_window_size_preset_defaults_to_single_and_persists_across_reopen() {
        let db_path = std::env::temp_dir().join(format!(
            "ga-main-window-size-preset-{}.db",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&db_path);

        {
            let storage = Storage::open(&db_path).expect("open db");
            assert_eq!(storage.get_main_window_size_preset().unwrap(), "single");

            storage.set_main_window_size_preset("dual").unwrap();
            assert_eq!(storage.get_main_window_size_preset().unwrap(), "dual");

            storage.set_main_window_size_preset("invalid-preset").unwrap();
            assert_eq!(storage.get_main_window_size_preset().unwrap(), "single");

            storage.set_main_window_size_preset("max").unwrap();
            assert_eq!(storage.get_main_window_size_preset().unwrap(), "max");
        }

        {
            let reopened = Storage::open(&db_path).expect("reopen db");
            assert_eq!(reopened.get_main_window_size_preset().unwrap(), "max");
        }

        let _ = std::fs::remove_file(&db_path);
    }
}
