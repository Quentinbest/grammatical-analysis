use std::collections::HashMap;

use rusqlite::{params, OptionalExtension};

use crate::domain::types::{CustomAction, ProviderConfig, RenderMode};

use super::{
    unix_timestamp_secs, Storage, StorageError, DEFAULT_PRIVACY_BLACKLIST_APPS,
    DEFAULT_PROVIDERS_JSON, PREF_HEURISTIC_GLOSS_MODE, PREF_MAIN_WINDOW_SIZE_PRESET,
    PREF_PRIVACY_BLACKLIST_APPS, PREF_SELECTED_PROVIDER_ID, PREF_WORD_ESCALATION_PROVIDER_ID,
    PREF_WORD_LOOKUP_PROVIDER_ID,
};

impl Storage {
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

    pub fn list_preferences(&self) -> Result<HashMap<String, String>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let mut stmt = conn.prepare("SELECT key, value FROM app_preferences")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut map = HashMap::new();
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
        self.set_preference(
            PREF_HEURISTIC_GLOSS_MODE,
            if enabled { "true" } else { "false" },
        )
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

pub(crate) fn split_provider_fields(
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

pub(crate) fn render_mode_to_str(mode: RenderMode) -> &'static str {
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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn crud_round_trips_for_providers_api_keys_and_actions() {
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
            .upsert_api_key_ref("key:deepseek")
            .expect("upsert api key ref");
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
