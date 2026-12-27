use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use crate::dict::kaikki::{KaikkiManager, DEFAULT_KAIKKI_FILENAME};
use crate::dict::mdict::MdictRegistry;
use crate::dict::{DictManager, DEFAULT_DICT_FILENAME};
use crate::domain::types::{ProviderConfig, RetrievalHit};
use crate::llm::{build_http_client, CancellationToken, ProviderError};
use crate::os::deep_link::{DeepLinkGuard, PendingDeepLinkQueue};
use crate::retrieval::{KnowledgeService, PromptBuilder, PromptConfig};
use crate::storage::{SecretStore, Storage};
#[cfg(test)]
use crate::storage::InMemorySecretStore;
#[cfg(not(test))]
use crate::storage::{KeychainSecretStore, DEFAULT_KEYCHAIN_SERVICE};

#[derive(Debug, Clone)]
enum InFlightEntry {
    Active(CancellationToken),
    PreCancelled,
}

const MAX_PRE_CANCELLED_ENTRIES: usize = 64;

pub(super) struct InFlightRegistry {
    map: Mutex<HashMap<String, InFlightEntry>>,
}

impl InFlightRegistry {
    pub(super) fn new() -> Self {
        Self {
            map: Mutex::new(HashMap::new()),
        }
    }

    pub(super) fn register(&self, request_id: &str, token: CancellationToken) {
        if let Ok(mut map) = self.map.lock() {
            match map.insert(request_id.to_string(), InFlightEntry::Active(token.clone())) {
                Some(InFlightEntry::PreCancelled) => token.cancel(),
                Some(InFlightEntry::Active(prev)) => prev.cancel(),
                None => {}
            }
        }
    }

    pub(super) fn cancel(&self, request_id: &str) -> bool {
        if let Ok(mut map) = self.map.lock() {
            match map.remove(request_id) {
                Some(InFlightEntry::Active(token)) => {
                    token.cancel();
                    return true;
                }
                Some(InFlightEntry::PreCancelled) => {
                    map.insert(request_id.to_string(), InFlightEntry::PreCancelled);
                    return true;
                }
                None => {
                    let pre_cancelled_count = map
                        .values()
                        .filter(|v| matches!(v, InFlightEntry::PreCancelled))
                        .count();
                    if pre_cancelled_count >= MAX_PRE_CANCELLED_ENTRIES {
                        map.retain(|_, v| !matches!(v, InFlightEntry::PreCancelled));
                    }
                    map.insert(request_id.to_string(), InFlightEntry::PreCancelled);
                    return true;
                }
            }
        }
        false
    }

    pub(super) fn remove(&self, request_id: &str) {
        if let Ok(mut map) = self.map.lock() {
            map.remove(request_id);
        }
    }

    pub(super) fn cancel_with_prefix(&self, prefix: &str) -> usize {
        let mut cancelled = 0;
        if let Ok(mut map) = self.map.lock() {
            let matching_keys: Vec<String> = map
                .iter()
                .filter_map(|(key, entry)| {
                    if key.starts_with(prefix) && matches!(entry, InFlightEntry::Active(_)) {
                        Some(key.clone())
                    } else {
                        None
                    }
                })
                .collect();
            for key in matching_keys {
                if let Some(InFlightEntry::Active(token)) = map.remove(&key) {
                    token.cancel();
                    cancelled += 1;
                }
            }
        }
        cancelled
    }
}

pub(super) struct InFlightGuard<'a> {
    pub(super) registry: &'a InFlightRegistry,
    pub(super) request_id: String,
}

impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        self.registry.remove(&self.request_id);
    }
}

pub struct AppState {
    pub storage: Arc<Storage>,
    pub secrets: Arc<dyn SecretStore>,
    pub dict: Arc<DictManager>,
    pub kaikki: Arc<KaikkiManager>,
    pub mdict: Arc<MdictRegistry>,
    pub knowledge: Arc<KnowledgeService>,
    resource_dir: Option<PathBuf>,
    prompt_builder: OnceLock<Option<PromptBuilder>>,
    pub(super) http_client: OnceLock<reqwest::Client>,
    pub(super) in_flight: InFlightRegistry,
    pub(super) word_in_flight: InFlightRegistry,
    schema_unsupported: Mutex<HashSet<(String, String, String)>>,
    pub deep_link_guard: Mutex<DeepLinkGuard>,
    pub pending_deep_links: Mutex<PendingDeepLinkQueue>,
}

fn default_secret_store() -> Arc<dyn SecretStore> {
    #[cfg(test)]
    {
        Arc::new(InMemorySecretStore::new())
    }
    #[cfg(not(test))]
    {
        Arc::new(KeychainSecretStore::new(DEFAULT_KEYCHAIN_SERVICE))
    }
}

impl AppState {
    pub fn new(storage: Arc<Storage>) -> Self {
        Self::with_resource_dir(storage, None)
    }

    pub fn with_resource_dir(storage: Arc<Storage>, resource_dir: Option<PathBuf>) -> Self {
        let default_dict_path = std::env::temp_dir()
            .join("grammatical-analysis")
            .join("dict")
            .join(DEFAULT_DICT_FILENAME);
        Self::with_paths(storage, resource_dir, default_dict_path)
    }

    pub fn with_paths(
        storage: Arc<Storage>,
        resource_dir: Option<PathBuf>,
        dict_path: PathBuf,
    ) -> Self {
        Self::with_paths_and_secrets(storage, resource_dir, dict_path, default_secret_store())
    }

    pub fn with_paths_and_secrets(
        storage: Arc<Storage>,
        resource_dir: Option<PathBuf>,
        dict_path: PathBuf,
        secrets: Arc<dyn SecretStore>,
    ) -> Self {
        let dict_dir = dict_path.parent().unwrap_or_else(|| Path::new("."));
        let kaikki_path = dict_dir.join(DEFAULT_KAIKKI_FILENAME);
        let mdict_index_dir = dict_dir.join("mdx");
        let mdict = Arc::new(MdictRegistry::new(mdict_index_dir));
        let _ = mdict.load_from_storage(&storage);
        let default_corpus_dir = resolve_resource_dir(resource_dir.as_deref(), "knowledge/cards");
        let knowledge = Arc::new(KnowledgeService::new(default_corpus_dir));
        Self {
            storage,
            secrets,
            dict: Arc::new(DictManager::new(dict_path)),
            kaikki: Arc::new(KaikkiManager::new(kaikki_path)),
            mdict,
            knowledge,
            resource_dir,
            prompt_builder: OnceLock::new(),
            http_client: OnceLock::new(),
            in_flight: InFlightRegistry::new(),
            word_in_flight: InFlightRegistry::new(),
            schema_unsupported: Mutex::new(HashSet::new()),
            deep_link_guard: Mutex::new(DeepLinkGuard::new()),
            pending_deep_links: Mutex::new(PendingDeepLinkQueue::new()),
        }
    }

    pub fn is_schema_unsupported(&self, provider_id: &str, base_url: &str, model: &str) -> bool {
        self.schema_unsupported.lock().ok().is_some_and(|set| {
            set.contains(&(
                provider_id.to_string(),
                base_url.trim().to_string(),
                model.to_string(),
            ))
        })
    }

    pub fn mark_schema_unsupported(&self, provider_id: &str, base_url: &str, model: &str) {
        if let Ok(mut set) = self.schema_unsupported.lock() {
            set.insert((
                provider_id.to_string(),
                base_url.trim().to_string(),
                model.to_string(),
            ));
        }
    }

    pub(super) fn http_client(&self) -> Result<reqwest::Client, ProviderError> {
        if let Some(client) = self.http_client.get() {
            return Ok(client.clone());
        }
        let built = build_http_client()?;
        let _ = self.http_client.set(built.clone());
        Ok(self.http_client.get().cloned().unwrap_or(built))
    }

    pub fn retrieve_context(&self, source_text: &str, limit: usize) -> Vec<RetrievalHit> {
        self.knowledge.retrieve(source_text, limit)
    }

    pub(super) fn prompt_builder(&self) -> Option<&PromptBuilder> {
        self.prompt_builder
            .get_or_init(|| {
                resolve_resource_dir(self.resource_dir.as_deref(), "prompts")
                    .and_then(|dir| PromptBuilder::from_dir(&dir, PromptConfig::default()).ok())
            })
            .as_ref()
    }

    pub(super) fn register_in_flight(&self, request_id: &str, token: CancellationToken) {
        self.in_flight.register(request_id, token);
    }

    pub(super) fn cancel_in_flight(&self, request_id: &str) -> bool {
        self.in_flight.cancel(request_id)
    }

    #[cfg(test)]
    pub(super) fn remove_in_flight(&self, request_id: &str) {
        self.in_flight.remove(request_id);
    }

    pub(super) fn register_word_in_flight(&self, request_id: &str, token: CancellationToken) {
        self.word_in_flight.register(request_id, token);
    }

    pub(super) fn cancel_word_in_flight(&self, request_id: &str) -> bool {
        self.word_in_flight.cancel(request_id)
    }

    pub fn cancel_word_in_flight_prefix(&self, prefix: &str) -> usize {
        self.word_in_flight.cancel_with_prefix(prefix)
    }
}

pub(super) fn resolve_resource_dir(
    runtime_resource_dir: Option<&Path>,
    relative: &str,
) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(res_dir) = runtime_resource_dir {
        candidates.push(res_dir.join(relative));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join(relative));
        if let Some(parent) = cwd.parent() {
            candidates.push(parent.join(relative));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(relative));
            if let Some(res) = dir.parent().map(|p| p.join("Resources").join(relative)) {
                candidates.push(res);
            }
        }
    }
    let manifest_parent = Path::new(env!("CARGO_MANIFEST_DIR")).parent();
    if let Some(root) = manifest_parent {
        candidates.push(root.join(relative));
    }

    candidates.into_iter().find(|p| p.is_dir())
}

pub(super) fn resolve_api_key(
    secrets: &dyn SecretStore,
    provider: &ProviderConfig,
) -> Result<Option<String>, String> {
    let key_ref = match provider {
        ProviderConfig::Ollama { .. } => return Ok(None),
        ProviderConfig::OpenaiCompatible { api_key_ref, .. }
        | ProviderConfig::Anthropic { api_key_ref, .. } => api_key_ref.as_str(),
    };

    let trimmed = key_ref.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return Ok(None);
    }

    if let Some(stored) = secrets
        .get(trimmed)
        .map_err(|e| e.to_string())?
        .filter(|v| !v.trim().is_empty())
    {
        return Ok(Some(stored));
    }

    let env_fallback = match (provider, trimmed.to_ascii_lowercase().as_str()) {
        (ProviderConfig::OpenaiCompatible { .. }, "openai" | "key:openai") => {
            Some("OPENAI_API_KEY")
        }
        (ProviderConfig::Anthropic { .. }, "anthropic" | "key:anthropic") => {
            Some("ANTHROPIC_API_KEY")
        }
        (_, "openrouter" | "key:openrouter") => Some("OPENROUTER_API_KEY"),
        (_, "deepseek" | "key:deepseek") => Some("DEEPSEEK_API_KEY"),
        (_, "gemini" | "key:gemini") => Some("GEMINI_API_KEY"),
        _ => None,
    };

    Ok(env_fallback.and_then(|var| {
        std::env::var(var)
            .ok()
            .filter(|v| !v.trim().is_empty())
    }))
}

pub(super) fn provider_model_name(provider: &ProviderConfig) -> &str {
    match provider {
        ProviderConfig::Ollama { model, .. }
        | ProviderConfig::OpenaiCompatible { model, .. }
        | ProviderConfig::Anthropic { model, .. } => model.as_str(),
    }
}
