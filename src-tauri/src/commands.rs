use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Deserialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::dict::kaikki::{
    KaikkiDictEntry, KaikkiManager, DEFAULT_KAIKKI_FILENAME, KAIKKI_DOWNLOAD_PROGRESS_EVENT,
};
use crate::dict::mdict::{
    group_dropped_mdx_files, MdictEntryPayload, MdictRegistry, MdxImportProgress,
    MDX_IMPORT_PROGRESS_EVENT,
};
use crate::dict::{DictManager, DictStatus, OfflineLookupOutcome, DEFAULT_DICT_FILENAME};
use crate::domain::types::{
    AnalysisStreamEvent, CustomAction, ProviderConfig, RenderMode, RetrievalHit,
};
use crate::llm::{
    build_http_client, create_provider_with_client, AnalysisPromptRequest, CancellationToken,
    LlmProvider, ProviderError,
};
use crate::os::clipboard::{
    capture_selected_text, ClipboardPort, SystemClipboard, TargetedSystemClipboard,
    DEFAULT_POLL_TIMEOUT_MS,
};
use crate::os::floating_window::{
    show_floating_window_near_cursor, Point, DEFAULT_WINDOW_MARGIN, SELECTION_PILL_WINDOW_LABEL,
};
use crate::os::hotkey::{
    build_selection_error_payload, emit_selection_captured, emit_selection_error, HotkeyError,
    SelectionCapturedPayload,
};
use crate::os::lookup_popover::{
    focus_word_popover_window, hide_word_popover, show_word_popover_near_cursor,
    WORD_POPOVER_WINDOW_LABEL,
};
use crate::os::tray::show_and_focus_main;
pub use crate::os::selection_monitor::SelectionAssistantStatus;
use crate::os::selection_monitor::{
    apply_popup_enabled, extract_context_sentence, hide_pill_window, PendingSelection,
    SelectionAssistantState, SelectionMode, WordLookupTriggerPayload, WORD_LOOKUP_TRIGGER_EVENT,
};
use crate::retrieval::{
    load_default_retriever, retrieve_book_context, Bm25BookRetriever, PromptBuilder, PromptConfig,
};
use crate::storage::{
    HistoryEntry, HistoryEntryInput, ImportedDictRecord, Storage, WordLookupContextEntry,
    WordLookupEntry, WordLookupInput, PREF_PRIVACY_BLACKLIST_APPS,
};
use crate::word_lookup::{
    build_word_lookup_prompt, extract_note_and_lemma_from_json, resolve_word_lookup_provider_id,
    RunWordLookupInput, WordLookupStreamEvent, DICT_DOWNLOAD_PROGRESS_EVENT,
};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunAnalysisInput {
    pub request_id: String,
    pub source_text: String,
    pub provider_id: String,
    pub action_id: String,
}

#[derive(Debug, Clone)]
enum InFlightEntry {
    Active(CancellationToken),
    PreCancelled,
}

const MAX_PRE_CANCELLED_ENTRIES: usize = 64;

struct InFlightRegistry {
    map: Mutex<HashMap<String, InFlightEntry>>,
}

impl InFlightRegistry {
    fn new() -> Self {
        Self {
            map: Mutex::new(HashMap::new()),
        }
    }

    fn register(&self, request_id: &str, token: CancellationToken) {
        if let Ok(mut map) = self.map.lock() {
            match map.insert(request_id.to_string(), InFlightEntry::Active(token.clone())) {
                Some(InFlightEntry::PreCancelled) => token.cancel(),
                Some(InFlightEntry::Active(prev)) => prev.cancel(),
                None => {}
            }
        }
    }

    fn cancel(&self, request_id: &str) -> bool {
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

    fn remove(&self, request_id: &str) {
        if let Ok(mut map) = self.map.lock() {
            map.remove(request_id);
        }
    }

    pub fn cancel_with_prefix(&self, prefix: &str) -> usize {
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

struct InFlightGuard<'a> {
    registry: &'a InFlightRegistry,
    request_id: String,
}

impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        self.registry.remove(&self.request_id);
    }
}

pub struct AppState {
    pub storage: Arc<Storage>,
    pub dict: Arc<DictManager>,
    pub kaikki: Arc<KaikkiManager>,
    pub mdict: Arc<MdictRegistry>,
    resource_dir: Option<PathBuf>,
    retriever: OnceLock<Option<Bm25BookRetriever>>,
    prompt_builder: OnceLock<Option<PromptBuilder>>,
    http_client: OnceLock<reqwest::Client>,
    in_flight: InFlightRegistry,
    word_in_flight: InFlightRegistry,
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
        let dict_dir = dict_path.parent().unwrap_or_else(|| Path::new("."));
        let kaikki_path = dict_dir.join(DEFAULT_KAIKKI_FILENAME);
        let mdict_index_dir = dict_dir.join("mdx");
        let mdict = Arc::new(MdictRegistry::new(mdict_index_dir));
        let _ = mdict.load_from_storage(&storage);
        Self {
            storage,
            dict: Arc::new(DictManager::new(dict_path)),
            kaikki: Arc::new(KaikkiManager::new(kaikki_path)),
            mdict,
            resource_dir,
            retriever: OnceLock::new(),
            prompt_builder: OnceLock::new(),
            http_client: OnceLock::new(),
            in_flight: InFlightRegistry::new(),
            word_in_flight: InFlightRegistry::new(),
        }
    }

    fn http_client(&self) -> Result<reqwest::Client, ProviderError> {
        if let Some(client) = self.http_client.get() {
            return Ok(client.clone());
        }
        let built = build_http_client()?;
        let _ = self.http_client.set(built.clone());
        Ok(self.http_client.get().cloned().unwrap_or(built))
    }

    pub fn retrieve_context(&self, source_text: &str, limit: usize) -> Vec<RetrievalHit> {
        let retriever = self.retriever.get_or_init(|| {
            resolve_resource_dir(self.resource_dir.as_deref(), "knowledge/book")
                .and_then(|dir| load_default_retriever(&dir).ok())
        });
        match retriever {
            Some(index) => retrieve_book_context(index, source_text, limit),
            None => Vec::new(),
        }
    }

    fn prompt_builder(&self) -> Option<&PromptBuilder> {
        self.prompt_builder
            .get_or_init(|| {
                resolve_resource_dir(self.resource_dir.as_deref(), "prompts")
                    .and_then(|dir| PromptBuilder::from_dir(&dir, PromptConfig::default()).ok())
            })
            .as_ref()
    }

    fn register_in_flight(&self, request_id: &str, token: CancellationToken) {
        self.in_flight.register(request_id, token);
    }

    fn cancel_in_flight(&self, request_id: &str) -> bool {
        self.in_flight.cancel(request_id)
    }

    #[cfg(test)]
    fn remove_in_flight(&self, request_id: &str) {
        self.in_flight.remove(request_id);
    }

    fn register_word_in_flight(&self, request_id: &str, token: CancellationToken) {
        self.word_in_flight.register(request_id, token);
    }

    fn cancel_word_in_flight(&self, request_id: &str) -> bool {
        self.word_in_flight.cancel(request_id)
    }

    pub fn cancel_word_in_flight_prefix(&self, prefix: &str) -> usize {
        self.word_in_flight.cancel_with_prefix(prefix)
    }
}

fn resolve_resource_dir(runtime_resource_dir: Option<&Path>, relative: &str) -> Option<PathBuf> {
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

fn resolve_api_key(storage: &Storage, provider: &ProviderConfig) -> Result<Option<String>, String> {
    let key_ref = match provider {
        ProviderConfig::Ollama { .. } => return Ok(None),
        ProviderConfig::OpenaiCompatible { api_key_ref, .. }
        | ProviderConfig::Anthropic { api_key_ref, .. } => api_key_ref.as_str(),
    };

    let trimmed = key_ref.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return Ok(None);
    }

    if let Some(stored) = storage.get_api_key(trimmed).map_err(|e| e.to_string())? {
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

fn build_prompt_request(
    state: &AppState,
    action: &CustomAction,
    source_text: &str,
    hits: &[RetrievalHit],
    cancel: CancellationToken,
) -> AnalysisPromptRequest {
    let (system_prompt, user_prompt) = match action.render_mode {
        RenderMode::Unified3Layer => {
            if let Some(builder) = state.prompt_builder() {
                let assembled = builder.build(source_text, hits);
                let custom = action.system_prompt.trim();
                let sys = if custom.is_empty() {
                    assembled.system_prompt
                } else {
                    format!("{custom}\n\n{}", assembled.system_prompt)
                };
                (sys, assembled.user_prompt)
            } else {
                (
                    action.system_prompt.clone(),
                    format!("Analyze the following English text and return ONLY valid JSON:\n\n{source_text}"),
                )
            }
        }
        RenderMode::CustomHtml => {
            let mut sys = action.system_prompt.clone();
            if !hits.is_empty() {
                sys.push_str("\n\n## Textbook Reference Excerpts");
                for hit in hits {
                    sys.push_str(&format!(
                        "\n- [{} | {}] {}",
                        hit.chapter, hit.section, hit.excerpt
                    ));
                }
            }
            (sys, source_text.trim().to_string())
        }
    };

    let mut req = AnalysisPromptRequest::new(system_prompt, user_prompt);
    req.cancel = cancel;
    req
}

#[tauri::command]
pub async fn run_analysis(
    request: RunAnalysisInput,
    channel: Channel<AnalysisStreamEvent>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let source_text = request.source_text.trim();
    if source_text.is_empty() {
        let msg = "sourceText cannot be empty".to_string();
        let _ = channel.send(AnalysisStreamEvent::Failed {
            code: "invalid-input".into(),
            message: msg.clone(),
        });
        return Err(msg);
    }

    let cancel = CancellationToken::new();
    state.register_in_flight(&request.request_id, cancel.clone());
    let _guard = InFlightGuard {
        registry: &state.in_flight,
        request_id: request.request_id.clone(),
    };

    if cancel.is_cancelled() {
        let _ = channel.send(AnalysisStreamEvent::Failed {
            code: "cancelled".into(),
            message: "analysis request cancelled".into(),
        });
        return Ok(());
    }

    let provider = state
        .storage
        .get_provider(&request.provider_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("provider not found: {}", request.provider_id))?;

    let action = state
        .storage
        .get_action(&request.action_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("action not found: {}", request.action_id))?;

    let api_key = resolve_api_key(&state.storage, &provider)?;
    let hits = state.retrieve_context(source_text, 4);
    if cancel.is_cancelled() {
        let _ = channel.send(AnalysisStreamEvent::Failed {
            code: "cancelled".into(),
            message: "analysis request cancelled".into(),
        });
        return Ok(());
    }
    let _ = channel.send(AnalysisStreamEvent::RetrievalReady { hits: hits.clone() });

    let prompt_req = build_prompt_request(&state, &action, source_text, &hits, cancel);
    let http_client = state.http_client().map_err(|err| {
        let _ = channel.send(err.to_failed_event());
        err.to_string()
    })?;
    let client = create_provider_with_client(http_client, &provider, api_key).map_err(|err| {
        let _ = channel.send(err.to_failed_event());
        err.to_string()
    })?;

    client
        .stream_analysis(prompt_req, |event| {
            let _ = channel.send(event);
        })
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn cancel_analysis(request_id: String, state: State<'_, AppState>) -> Result<(), String> {
    let _ = state.cancel_in_flight(&request_id);
    Ok(())
}

#[tauri::command]
pub fn get_dictionary_status(state: State<'_, AppState>) -> Result<DictStatus, String> {
    Ok(state.dict.status())
}

#[tauri::command]
pub fn lookup_offline_word(
    word: String,
    state: State<'_, AppState>,
) -> Result<OfflineLookupOutcome, String> {
    state.dict.lookup(&word).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn download_dictionary(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<DictStatus, String> {
    let http_client = state.http_client().map_err(|e| e.to_string())?;
    let app_handle = app.clone();
    state
        .dict
        .ensure_downloaded(&http_client, move |status| {
            let _ = app_handle.emit(DICT_DOWNLOAD_PROGRESS_EVENT, &status);
        })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn run_word_lookup(
    request: RunWordLookupInput,
    channel: Channel<WordLookupStreamEvent>,
    state: State<'_, AppState>,
    assistant: State<'_, Arc<SelectionAssistantState>>,
) -> Result<(), String> {
    let word = request.word.trim();
    if word.is_empty() {
        let msg = "word cannot be empty".to_string();
        let _ = channel.send(WordLookupStreamEvent::Failed {
            code: "invalid-input".into(),
            message: msg.clone(),
        });
        return Err(msg);
    }

    if assistant.is_app_blacklisted(request.source_app.as_deref(), None) {
        let msg = "lookup skipped for privacy-blacklisted application".to_string();
        let _ = channel.send(WordLookupStreamEvent::Failed {
            code: "privacy-blocked".into(),
            message: msg.clone(),
        });
        return Ok(());
    }

    let cancel = CancellationToken::new();
    state.register_word_in_flight(&request.request_id, cancel.clone());
    let _guard = InFlightGuard {
        registry: &state.word_in_flight,
        request_id: request.request_id.clone(),
    };

    if cancel.is_cancelled() {
        let _ = channel.send(WordLookupStreamEvent::Failed {
            code: "cancelled".into(),
            message: "word lookup cancelled".into(),
        });
        return Ok(());
    }

    let previous_lookup = state.storage.get_previous_word_lookup(word).ok().flatten();

    let (outcome, dict_status) = match state.dict.lookup(word) {
        Ok(outcome) => (outcome, state.dict.status()),
        Err(err) => (
            OfflineLookupOutcome::DictionaryNotInstalled,
            DictStatus::Error {
                message: err.to_string(),
            },
        ),
    };

    let (offline_lemma, offline_hint) = match &outcome {
        OfflineLookupOutcome::Hit { entry } => (
            entry
                .matched_lemma
                .clone()
                .unwrap_or_else(|| entry.word.to_ascii_lowercase()),
            Some(entry.translation.clone()),
        ),
        _ => (String::new(), None),
    };

    let saved_count = state
        .storage
        .record_word_lookup(&WordLookupInput {
            word: word.to_string(),
            lemma: offline_lemma,
            context_note: String::new(),
            source_sentence: request.context_sentence.clone(),
            source_app: request.source_app.clone().unwrap_or_default(),
        })
        .ok()
        .map(|row| row.lookup_count);

    let dedicated_word_provider = state
        .storage
        .get_word_lookup_provider_id()
        .ok()
        .flatten();
    let default_fallback = if request.provider_id.is_none() && dedicated_word_provider.is_none() {
        state
            .storage
            .list_providers()
            .ok()
            .and_then(|list| list.into_iter().next())
            .map(|p| match p {
                ProviderConfig::Ollama { id, .. }
                | ProviderConfig::OpenaiCompatible { id, .. }
                | ProviderConfig::Anthropic { id, .. } => id,
            })
    } else {
        None
    };
    let effective_fallback = request
        .provider_id
        .as_deref()
        .or(default_fallback.as_deref());
    let resolved_provider_id = resolve_word_lookup_provider_id(
        dedicated_word_provider.as_deref(),
        effective_fallback,
    );

    let _ = channel.send(WordLookupStreamEvent::OfflineReady {
        outcome,
        dict_status,
        lookup_count: saved_count,
        previous_lookup,
        llm_skipped: resolved_provider_id.is_none(),
    });

    let Some(provider_id) = resolved_provider_id else {
        return Ok(());
    };

    if !request.force_refresh {
        if let Ok(Some(cached_entry)) = state
            .storage
            .get_word_lookup_cache(word, request.context_sentence.as_deref())
        {
            if cached_entry.provider_id == provider_id {
                if let Some((lemma, note)) = extract_note_and_lemma_from_json(&cached_entry.raw_json) {
                    let _ = state.storage.update_word_lookup_context(
                        word,
                        &lemma,
                        &note,
                        request.context_sentence.as_deref(),
                    );
                }
                let _ = channel.send(WordLookupStreamEvent::Completed {
                    raw_json: cached_entry.raw_json,
                    latency_ms: 0,
                    cached: true,
                    model_label: cached_entry.model,
                });
                return Ok(());
            }
        }
    }

    let provider = match state.storage.get_provider(&provider_id) {
        Ok(Some(p)) => p,
        Ok(None) => {
            let msg = format!("provider not found: {provider_id}");
            let _ = channel.send(WordLookupStreamEvent::Failed {
                code: "provider-not-found".into(),
                message: msg.clone(),
            });
            return Err(msg);
        }
        Err(err) => {
            let msg = err.to_string();
            let _ = channel.send(WordLookupStreamEvent::Failed {
                code: "storage".into(),
                message: msg.clone(),
            });
            return Err(msg);
        }
    };
    let model_label = provider_model_name(&provider).to_string();
    let api_key = resolve_api_key(&state.storage, &provider).map_err(|msg| {
        let _ = channel.send(WordLookupStreamEvent::Failed {
            code: "api-key".into(),
            message: msg.clone(),
        });
        msg
    })?;

    let prompt_req = build_word_lookup_prompt(
        word,
        request.context_sentence.as_deref(),
        offline_hint.as_deref(),
        cancel.clone(),
    );

    let http_client = state.http_client().map_err(|err| {
        let _ = channel.send(WordLookupStreamEvent::Failed {
            code: "http-client".into(),
            message: err.to_string(),
        });
        err.to_string()
    })?;
    let client = create_provider_with_client(http_client, &provider, api_key).map_err(|err| {
        let _ = channel.send(WordLookupStreamEvent::Failed {
            code: "provider-init".into(),
            message: err.to_string(),
        });
        err.to_string()
    })?;

    let storage_for_cb = Arc::clone(&state.storage);
    let cancel_for_cb = cancel.clone();
    let word_for_cb = word.to_string();
    let sentence_for_cb = request.context_sentence.clone();
    let provider_id_for_cb = provider_id.clone();
    let model_for_cb = model_label.clone();
    client
        .stream_analysis(prompt_req, |event| match event {
            AnalysisStreamEvent::RetrievalReady { .. } => {}
            AnalysisStreamEvent::TokenDelta { chunk } => {
                let _ = channel.send(WordLookupStreamEvent::TokenDelta { chunk });
            }
            AnalysisStreamEvent::Completed {
                raw_json,
                latency_ms,
            } => {
                if !cancel_for_cb.is_cancelled() {
                    if let Some((lemma, note)) = extract_note_and_lemma_from_json(&raw_json) {
                        let _ = storage_for_cb.update_word_lookup_context(
                            &word_for_cb,
                            &lemma,
                            &note,
                            sentence_for_cb.as_deref(),
                        );
                        let _ = storage_for_cb.put_word_lookup_cache(
                            &word_for_cb,
                            sentence_for_cb.as_deref(),
                            &provider_id_for_cb,
                            &model_for_cb,
                            &raw_json,
                        );
                    }
                }
                let _ = channel.send(WordLookupStreamEvent::Completed {
                    raw_json,
                    latency_ms,
                    cached: false,
                    model_label: model_for_cb.clone(),
                });
            }
            AnalysisStreamEvent::Failed { code, message } => {
                let _ = channel.send(WordLookupStreamEvent::Failed { code, message });
            }
        })
        .await
        .map_err(|err| err.to_string())
}

fn provider_model_name(provider: &ProviderConfig) -> &str {
    match provider {
        ProviderConfig::Ollama { model, .. }
        | ProviderConfig::OpenaiCompatible { model, .. }
        | ProviderConfig::Anthropic { model, .. } => model.as_str(),
    }
}

#[tauri::command]
pub fn list_word_lookup_contexts(
    word: String,
    state: State<'_, AppState>,
) -> Result<Vec<WordLookupContextEntry>, String> {
    state
        .storage
        .list_word_lookup_contexts(&word)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_app_preferences(
    state: State<'_, AppState>,
) -> Result<HashMap<String, String>, String> {
    state.storage.list_preferences().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_app_preference(
    key: String,
    value: String,
    state: State<'_, AppState>,
    assistant: State<'_, Arc<SelectionAssistantState>>,
) -> Result<(), String> {
    state
        .storage
        .set_preference(&key, &value)
        .map_err(|e| e.to_string())?;
    if key.trim() == PREF_PRIVACY_BLACKLIST_APPS {
        if let Ok(apps) = serde_json::from_str::<Vec<String>>(&value) {
            assistant.set_privacy_blacklist(&apps);
        }
    }
    Ok(())
}

#[tauri::command]
pub fn get_privacy_blacklist(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    state
        .storage
        .get_privacy_blacklist()
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_privacy_blacklist(
    apps: Vec<String>,
    state: State<'_, AppState>,
    assistant: State<'_, Arc<SelectionAssistantState>>,
) -> Result<Vec<String>, String> {
    let saved = state
        .storage
        .set_privacy_blacklist(&apps)
        .map_err(|e| e.to_string())?;
    assistant.set_privacy_blacklist(&saved);
    Ok(saved)
}

#[tauri::command]
pub fn list_imported_dictionaries(
    state: State<'_, AppState>,
) -> Result<Vec<ImportedDictRecord>, String> {
    state
        .storage
        .list_imported_dictionaries()
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn pick_mdx_files() -> Result<Vec<String>, String> {
    #[cfg(target_os = "macos")]
    {
        tokio::task::spawn_blocking(|| {
            let script = r#"
                set chosen to choose file of type {"mdx", "mdd"} with prompt "选择 MDict 词典文件 (.mdx / .mdd)" with multiple selections allowed
                set outLines to ""
                repeat with f in chosen
                    set outLines to outLines & (POSIX path of f) & linefeed
                end repeat
                return outLines
            "#;
            let output = std::process::Command::new("osascript")
                .args(["-e", script])
                .output()
                .map_err(|e| format!("failed to open Finder: {e}"))?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                if stderr.contains("-128") || stderr.to_ascii_lowercase().contains("cancel") {
                    return Ok(Vec::new());
                }
                return Err(stderr.trim().to_string());
            }
            let stdout = String::from_utf8_lossy(&output.stdout);
            Ok(stdout
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect())
        })
        .await
        .map_err(|e| e.to_string())?
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("native Finder file picker is only supported on macOS".into())
    }
}

#[tauri::command]
pub async fn import_mdx_paths(
    paths: Vec<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<ImportedDictRecord>, String> {
    let grouped = group_dropped_mdx_files(&paths);
    if grouped.mdx_pairs.is_empty() && grouped.standalone_mdds.is_empty() {
        let msg = "未检测到 .mdx 或 .mdd 词典文件".to_string();
        let _ = app.emit(
            MDX_IMPORT_PROGRESS_EVENT,
            &MdxImportProgress {
                stage: "error".into(),
                message: msg.clone(),
                percent: 0,
                current: 0,
                total: 0,
            },
        );
        return Err(msg);
    }
    let mdict = Arc::clone(&state.mdict);
    let storage = Arc::clone(&state.storage);
    let app_for_task = app.clone();
    let results = tokio::task::spawn_blocking(move || -> Result<Vec<ImportedDictRecord>, String> {
        let mut imported =
            Vec::with_capacity(grouped.mdx_pairs.len() + grouped.standalone_mdds.len());
        for (mdx, mdd) in grouped.mdx_pairs {
            let app_emit = app_for_task.clone();
            match mdict.import_mdx_with_progress(&storage, &mdx, mdd.as_deref(), move |progress| {
                let _ = app_emit.emit(MDX_IMPORT_PROGRESS_EVENT, &progress);
            }) {
                Ok(rec) => imported.push(rec),
                Err(err) => {
                    let _ = app_for_task.emit(
                        MDX_IMPORT_PROGRESS_EVENT,
                        &MdxImportProgress {
                            stage: "error".into(),
                            message: err.to_string(),
                            percent: 0,
                            current: 0,
                            total: 0,
                        },
                    );
                    return Err(err.to_string());
                }
            }
        }
        for mdd in grouped.standalone_mdds {
            let app_emit = app_for_task.clone();
            match mdict.attach_mdd_with_progress(&storage, &mdd, move |progress| {
                let _ = app_emit.emit(MDX_IMPORT_PROGRESS_EVENT, &progress);
            }) {
                Ok(rec) => imported.push(rec),
                Err(err) => {
                    let _ = app_for_task.emit(
                        MDX_IMPORT_PROGRESS_EVENT,
                        &MdxImportProgress {
                            stage: "error".into(),
                            message: err.to_string(),
                            percent: 0,
                            current: 0,
                            total: 0,
                        },
                    );
                    return Err(err.to_string());
                }
            }
        }
        Ok(imported)
    })
    .await
    .map_err(|e| e.to_string())??;
    let _ = app.emit("dict://catalog-updated", ());
    Ok(results)
}

#[tauri::command]
pub async fn import_mdx_dictionary(
    mdx_path: String,
    mdd_path: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ImportedDictRecord, String> {
    let mdx = PathBuf::from(mdx_path.trim());
    let mdd = mdd_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let mdict = Arc::clone(&state.mdict);
    let storage = Arc::clone(&state.storage);
    let app_for_task = app.clone();
    let imported = tokio::task::spawn_blocking(move || {
        let app_emit = app_for_task.clone();
        mdict.import_mdx_with_progress(&storage, &mdx, mdd.as_deref(), move |progress| {
            let _ = app_emit.emit(MDX_IMPORT_PROGRESS_EVENT, &progress);
        })
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    let _ = app.emit("dict://catalog-updated", ());
    Ok(imported)
}

#[tauri::command]
pub fn remove_imported_dictionary(
    dict_id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let removed = state
        .mdict
        .remove(&state.storage, &dict_id)
        .map_err(|e| e.to_string())?;
    if removed {
        let _ = app.emit("dict://catalog-updated", ());
    }
    Ok(removed)
}

#[tauri::command]
pub fn set_imported_dictionary_enabled(
    dict_id: String,
    enabled: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let updated = state
        .storage
        .set_imported_dictionary_enabled(&dict_id, enabled)
        .map_err(|e| e.to_string())?;
    let _ = state.mdict.load_from_storage(&state.storage);
    if updated {
        let _ = app.emit("dict://catalog-updated", ());
    }
    Ok(updated)
}

#[tauri::command]
pub fn lookup_mdx_entry(
    dict_id: String,
    word: String,
    state: State<'_, AppState>,
) -> Result<Option<MdictEntryPayload>, String> {
    state
        .mdict
        .lookup_entry(&dict_id, &word)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_kaikki_status(state: State<'_, AppState>) -> Result<DictStatus, String> {
    Ok(state.kaikki.status())
}

#[tauri::command]
pub fn lookup_kaikki_word(
    word: String,
    state: State<'_, AppState>,
) -> Result<Option<KaikkiDictEntry>, String> {
    state.kaikki.lookup(&word).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn download_kaikki_dictionary(
    url: String,
    expected_sha256: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<DictStatus, String> {
    let http_client = state.http_client().map_err(|e| e.to_string())?;
    let app_handle = app.clone();
    state
        .kaikki
        .download_from_url(&http_client, &url, &expected_sha256, move |status| {
            let _ = app_handle.emit(KAIKKI_DOWNLOAD_PROGRESS_EVENT, &status);
        })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn cancel_word_lookup(request_id: String, state: State<'_, AppState>) -> Result<(), String> {
    let _ = state.cancel_word_in_flight(&request_id);
    Ok(())
}

#[tauri::command]
pub fn list_word_lookups(
    limit: u32,
    offset: u32,
    state: State<'_, AppState>,
) -> Result<Vec<WordLookupEntry>, String> {
    state
        .storage
        .list_word_lookups(limit, offset)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_word_lookup(id: String, state: State<'_, AppState>) -> Result<bool, String> {
    state
        .storage
        .delete_word_lookup(&id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_providers(state: State<'_, AppState>) -> Result<Vec<ProviderConfig>, String> {
    state.storage.list_providers().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn upsert_provider(config: ProviderConfig, state: State<'_, AppState>) -> Result<(), String> {
    state
        .storage
        .upsert_provider(&config)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_api_key(
    key_ref: String,
    secret_value: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state
        .storage
        .set_api_key(&key_ref, &secret_value)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_api_key_refs(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    state.storage.list_api_key_refs().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_actions(state: State<'_, AppState>) -> Result<Vec<CustomAction>, String> {
    state.storage.list_actions().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn upsert_action(action: CustomAction, state: State<'_, AppState>) -> Result<(), String> {
    state
        .storage
        .upsert_action(&action)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_history(
    entry: HistoryEntryInput,
    state: State<'_, AppState>,
) -> Result<String, String> {
    state
        .storage
        .save_history(&entry)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_history(
    limit: u32,
    offset: u32,
    state: State<'_, AppState>,
) -> Result<Vec<HistoryEntry>, String> {
    state
        .storage
        .list_history(limit, offset)
        .map_err(|e| e.to_string())
}

const DEFERRED_COPY_FOCUS_SETTLE_DELAY: Duration = Duration::from_millis(80);

#[tauri::command]
pub fn read_clipboard_text() -> Result<Option<String>, String> {
    SystemClipboard.read_text().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_selection_assistant_status(
    assistant: State<'_, Arc<SelectionAssistantState>>,
) -> Result<SelectionAssistantStatus, String> {
    Ok(assistant.status())
}

#[tauri::command]
pub fn set_selection_popup_enabled(
    enabled: bool,
    app: AppHandle,
    assistant: State<'_, Arc<SelectionAssistantState>>,
) -> Result<SelectionAssistantStatus, String> {
    Ok(apply_popup_enabled(&app, &assistant, enabled))
}

#[tauri::command]
pub fn dismiss_selection_pill(
    app: AppHandle,
    assistant: State<'_, Arc<SelectionAssistantState>>,
) -> Result<(), String> {
    assistant.clear_pending();
    hide_pill_window(&app);
    Ok(())
}

#[tauri::command]
pub fn open_settings_window(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("settings") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
    Ok(())
}

#[tauri::command]
pub fn close_settings_window(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("settings") {
        let _ = win.hide();
    }
    Ok(())
}

#[tauri::command]
pub fn focus_main_window(app: AppHandle) -> Result<(), String> {
    show_and_focus_main(&app);
    Ok(())
}

#[tauri::command]
pub fn dismiss_word_popover(app: AppHandle) -> Result<(), String> {
    hide_word_popover(&app);
    Ok(())
}

#[tauri::command]
pub fn focus_word_popover(app: AppHandle) -> Result<(), String> {
    focus_word_popover_window(&app)
}

#[tauri::command]
pub fn handoff_sentence_to_main(sentence: String, app: AppHandle) -> Result<(), String> {
    hide_word_popover(&app);
    let cleaned = sentence.trim().to_string();
    if !cleaned.is_empty() {
        let payload = SelectionCapturedPayload {
            text: cleaned,
            cursor: Point { x: 240, y: 180 },
            hotkey: "WordPopover".into(),
            latency_ms: 0,
        };
        let _ = emit_selection_captured(&app, &payload);
    }
    show_and_focus_main(&app);
    Ok(())
}

#[tauri::command]
pub fn confirm_selection_pill(
    mode: Option<SelectionMode>,
    app: AppHandle,
    assistant: State<'_, Arc<SelectionAssistantState>>,
) -> Result<(), String> {
    let selected_mode = mode.unwrap_or(SelectionMode::Grammar);
    let pending = assistant.take_pending();
    if let Some(pill) = app.get_webview_window(SELECTION_PILL_WINDOW_LABEL) {
        let _ = pill.hide();
    } else {
        hide_pill_window(&app);
    }

    let Some(pending) = pending else {
        return Ok(());
    };

    let app_handle = app.clone();
    std::thread::spawn(move || {
        let trigger_started = Instant::now();
        let (cursor, resolved) = match pending {
            PendingSelection::Resolved {
                text,
                context_sentence,
                source_app,
                cursor,
            } => (cursor, Some((text, context_sentence, source_app, 0u64))),
            PendingSelection::DeferredCopy {
                cursor,
                source_pid,
                source_app,
                context_window,
            } => {
                std::thread::sleep(DEFERRED_COPY_FOCUS_SETTLE_DELAY);
                let clipboard = TargetedSystemClipboard {
                    target_pid: source_pid,
                };
                match capture_selected_text(&clipboard, DEFAULT_POLL_TIMEOUT_MS) {
                    Ok(text) => {
                        let latency_ms = trigger_started.elapsed().as_millis() as u64;
                        let context_sentence = context_window
                            .as_deref()
                            .and_then(|win| extract_context_sentence(win, &text));
                        (cursor, Some((text, context_sentence, source_app, latency_ms)))
                    }
                    Err(err) => {
                        let payload = build_selection_error_payload(
                            &HotkeyError::CaptureFailed(err),
                            "SelectionPill",
                        );
                        if let Err(emit_err) = emit_selection_error(&app_handle, &payload) {
                            eprintln!("failed to emit selection://error: {emit_err}");
                        }
                        (cursor, None)
                    }
                }
            }
        };

        if let Some((text, context_sentence, source_app, latency_ms)) = resolved {
            match selected_mode {
                SelectionMode::Grammar => {
                    let payload = SelectionCapturedPayload {
                        text,
                        cursor,
                        hotkey: "SelectionPill".into(),
                        latency_ms,
                    };
                    if let Err(err) = emit_selection_captured(&app_handle, &payload) {
                        eprintln!("failed to emit selection://captured: {err}");
                    }
                }
                SelectionMode::Word => {
                    let payload = WordLookupTriggerPayload {
                        word: text,
                        context_sentence,
                        source_app,
                        cursor,
                        latency_ms,
                    };
                    let target_label = if app_handle
                        .get_webview_window(WORD_POPOVER_WINDOW_LABEL)
                        .is_some()
                    {
                        WORD_POPOVER_WINDOW_LABEL
                    } else {
                        "main"
                    };
                    if let Err(err) =
                        app_handle.emit_to(target_label, WORD_LOOKUP_TRIGGER_EVENT, &payload)
                    {
                        eprintln!("failed to emit selection://word-lookup: {err}");
                    }
                }
            }
        }

        let main_app = app_handle.clone();
        if let Err(err) = app_handle.run_on_main_thread(move || match selected_mode {
            SelectionMode::Word => {
                if let Some(popover) = main_app.get_webview_window(WORD_POPOVER_WINDOW_LABEL) {
                    if let Err(place_err) =
                        show_word_popover_near_cursor(&popover, cursor, DEFAULT_WINDOW_MARGIN)
                    {
                        eprintln!("word popover placement failed: {place_err}");
                    }
                } else if let Some(win) = main_app.get_webview_window("main") {
                    let _ = show_floating_window_near_cursor(
                        &win,
                        cursor,
                        DEFAULT_WINDOW_MARGIN,
                        trigger_started,
                    );
                }
            }
            SelectionMode::Grammar => {
                if let Some(win) = main_app.get_webview_window("main") {
                    if let Err(place_err) = show_floating_window_near_cursor(
                        &win,
                        cursor,
                        DEFAULT_WINDOW_MARGIN,
                        trigger_started,
                    ) {
                        eprintln!("main window placement after pill confirm failed: {place_err}");
                    }
                }
            }
        }) {
            eprintln!("failed to dispatch window show to main thread: {err}");
        }
    });

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_assistant_status_serializes_camel_case_fields() {
        let state = SelectionAssistantState::new();
        state.set_resident_in_tray(true);
        let status = state.status();
        let json = serde_json::to_value(status).expect("serialize status");
        assert_eq!(json.get("popupEnabled").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(json.get("residentInTray").and_then(|v| v.as_bool()), Some(true));
        assert!(json.get("accessibilityTrusted").and_then(|v| v.as_bool()).is_some());
    }

    #[test]
    fn resolve_api_key_does_not_leak_openai_env_to_custom_provider() {
        let storage = Storage::open_in_memory().expect("in-memory db");
        let custom_provider = ProviderConfig::OpenaiCompatible {
            id: "prov-custom-thirdparty".into(),
            name: "Third Party".into(),
            base_url: "https://thirdparty.example/v1".into(),
            api_key_ref: "key:custom-thirdparty".into(),
            model: "custom-model".into(),
        };

        std::env::set_var("OPENAI_API_KEY", "sk-openai-personal-secret");
        let resolved = resolve_api_key(&storage, &custom_provider).expect("resolve");
        assert_eq!(resolved, None);

        let openai_provider = ProviderConfig::OpenaiCompatible {
            id: "prov-openai".into(),
            name: "Cloud OpenAI".into(),
            base_url: "https://api.openai.com/v1".into(),
            api_key_ref: "key:openai".into(),
            model: "gpt-4.1-mini".into(),
        };
        let resolved_openai = resolve_api_key(&storage, &openai_provider).expect("resolve openai");
        assert_eq!(
            resolved_openai.as_deref(),
            Some("sk-openai-personal-secret")
        );
    }

    #[test]
    fn cancel_in_flight_before_register_cancels_subsequent_token() {
        let storage = Arc::new(Storage::open_in_memory().expect("in-memory db"));
        let state = AppState::new(storage);

        assert!(state.cancel_in_flight("req-early-cancel"));
        let token = CancellationToken::new();
        state.register_in_flight("req-early-cancel", token.clone());
        assert!(token.is_cancelled());
        state.remove_in_flight("req-early-cancel");
    }

    #[test]
    fn resolve_resource_dir_prefers_runtime_resource_dir() {
        let temp_root = std::env::temp_dir().join(format!(
            "ga-resource-dir-test-{}",
            std::process::id()
        ));
        let prompts_dir = temp_root.join("prompts");
        std::fs::create_dir_all(&prompts_dir).expect("create temp prompts dir");

        let resolved = resolve_resource_dir(Some(&temp_root), "prompts");
        assert_eq!(resolved.as_deref(), Some(prompts_dir.as_path()));

        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[test]
    fn app_state_initializes_and_caches_shared_http_client() {
        let storage = Arc::new(Storage::open_in_memory().expect("in-memory db"));
        let state = AppState::new(storage);

        assert!(state.http_client.get().is_none());
        let _first = state.http_client().expect("first http client init");
        assert!(state.http_client.get().is_some());
        let _second = state.http_client().expect("cached http client reuse");
    }

    #[test]
    fn cancel_with_prefix_cancels_matching_active_entries_only() {
        let storage = Arc::new(Storage::open_in_memory().expect("in-memory db"));
        let state = AppState::new(storage);

        let wp1 = CancellationToken::new();
        let wp2 = CancellationToken::new();
        let other = CancellationToken::new();

        state.register_word_in_flight("wp-req-1", wp1.clone());
        state.register_word_in_flight("wp-req-2", wp2.clone());
        state.register_word_in_flight("word-req-1", other.clone());

        let cancelled = state.cancel_word_in_flight_prefix("wp-req-");
        assert_eq!(cancelled, 2);
        assert!(wp1.is_cancelled());
        assert!(wp2.is_cancelled());
        assert!(!other.is_cancelled());

        assert_eq!(state.cancel_word_in_flight_prefix("wp-req-"), 0);
    }
}
