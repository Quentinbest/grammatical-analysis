use std::sync::Arc;

use tauri::ipc::Channel;
use tauri::State;

use crate::dict::{DictStatus, OfflineLookupOutcome};
use crate::domain::types::{AnalysisStreamEvent, ProviderConfig};
use crate::llm::{create_provider_with_client, CancellationToken, LlmProvider};
use crate::os::selection_monitor::SelectionAssistantState;
use crate::storage::{Storage, WordLookupContextEntry, WordLookupEntry, WordLookupInput};
use crate::word_lookup::{
    build_word_escalation_prompt, build_word_followup_prompt, build_word_lookup_prompt,
    extract_escalate_reason, extract_note_and_lemma_from_json, format_escalated_model_label,
    resolve_word_escalation_provider_id, resolve_word_followup_provider_id,
    resolve_word_lookup_provider_id, DictionaryAnchors, EscalateReason, RunWordEscalationInput,
    RunWordFollowupInput, RunWordLookupInput, WordEscalationStreamEvent, WordFollowupStreamEvent,
    WordLookupStreamEvent, MAX_DICTIONARY_ANCHOR_CHARS, WORD_ESCALATION_POPOVER_REQUEST_PREFIX,
    WORD_ESCALATION_REQUEST_PREFIX, WORD_FOLLOWUP_MAIN_REQUEST_PREFIX,
    WORD_FOLLOWUP_POPOVER_REQUEST_PREFIX, WORD_FOLLOWUP_REQUEST_PREFIX,
};

use super::state::{provider_model_name, resolve_api_key, AppState, InFlightGuard};

const WORD_ESCALATION_MAIN_REQUEST_PREFIX: &str = "word-esc-main-";

pub(crate) fn resolve_main_strong_provider_from_storage(
    storage: &Storage,
    requested_provider_id: Option<&str>,
) -> Option<String> {
    let requested = requested_provider_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if requested.is_some() {
        return requested;
    }
    let provider_ids: Vec<String> = storage
        .list_providers()
        .ok()
        .unwrap_or_default()
        .into_iter()
        .map(|p| match p {
            ProviderConfig::Ollama { id, .. }
            | ProviderConfig::OpenaiCompatible { id, .. }
            | ProviderConfig::Anthropic { id, .. } => id,
        })
        .collect();
    let persisted_provider_id = storage
        .get_selected_provider_id()
        .ok()
        .flatten()
        .filter(|id| provider_ids.iter().any(|existing| existing == id));
    persisted_provider_id.or_else(|| provider_ids.into_iter().next())
}

pub(crate) fn resolve_escalation_provider_from_storage(
    storage: &Storage,
    requested_main_provider_id: Option<&str>,
    requested_l2_provider_id: Option<&str>,
) -> (Option<String>, Option<String>) {
    let main_strong_provider =
        resolve_main_strong_provider_from_storage(storage, requested_main_provider_id);
    let dedicated_word_provider = storage.get_word_lookup_provider_id().ok().flatten();
    let effective_l2_provider_id = requested_l2_provider_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            resolve_word_lookup_provider_id(
                dedicated_word_provider.as_deref(),
                main_strong_provider.as_deref(),
            )
        });
    let escalation_pref = storage.get_word_escalation_provider_id().ok().flatten();
    let l3_provider_id = resolve_word_escalation_provider_id(
        escalation_pref.as_deref(),
        main_strong_provider.as_deref(),
        effective_l2_provider_id.as_deref(),
    );
    (effective_l2_provider_id, l3_provider_id)
}

fn collect_dictionary_anchors(
    state: &AppState,
    word: &str,
    lemma_opt: Option<&str>,
    offline_hint: Option<String>,
) -> DictionaryAnchors {
    let kaikki_entry = state
        .kaikki
        .lookup(word)
        .ok()
        .flatten()
        .or_else(|| lemma_opt.and_then(|l| state.kaikki.lookup(l).ok().flatten()));
    let kaikki_senses = kaikki_entry
        .map(|entry| {
            entry
                .senses
                .into_iter()
                .take(8)
                .filter_map(|sense| {
                    let gloss = sense.gloss.trim();
                    if gloss.is_empty() {
                        return None;
                    }
                    let pos = sense.pos.trim();
                    if pos.is_empty() {
                        Some(gloss.to_string())
                    } else {
                        Some(format!("({pos}) {gloss}"))
                    }
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let mdict_anchor = state
        .mdict
        .lookup_first_enabled_plain_text(word, MAX_DICTIONARY_ANCHOR_CHARS)
        .ok()
        .flatten()
        .or_else(|| {
            lemma_opt.and_then(|l| {
                state
                    .mdict
                    .lookup_first_enabled_plain_text(l, MAX_DICTIONARY_ANCHOR_CHARS)
                    .ok()
                    .flatten()
            })
        });
    let (mdict_source, mdict_text) = match mdict_anchor {
        Some((source, text)) => (Some(source), Some(text)),
        None => (None, None),
    };

    DictionaryAnchors {
        kaikki_senses,
        mdict_source,
        mdict_text,
        ecdict_senses: offline_hint,
    }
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

    if request.request_id.starts_with("wp-req-") {
        state.cancel_word_in_flight_prefix(WORD_ESCALATION_POPOVER_REQUEST_PREFIX);
    } else {
        state.cancel_word_in_flight_prefix(WORD_ESCALATION_MAIN_REQUEST_PREFIX);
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
            lemma: offline_lemma.clone(),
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
    let main_strong_provider =
        resolve_main_strong_provider_from_storage(&state.storage, request.provider_id.as_deref());
    let resolved_provider_id = resolve_word_lookup_provider_id(
        dedicated_word_provider.as_deref(),
        main_strong_provider.as_deref(),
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

    let escalation_pref = state
        .storage
        .get_word_escalation_provider_id()
        .ok()
        .flatten();
    let l3_available = resolve_word_escalation_provider_id(
        escalation_pref.as_deref(),
        main_strong_provider.as_deref(),
        Some(&provider_id),
    )
    .is_some();

    if !request.force_refresh {
        if let Ok(Some(cached_entry)) = state
            .storage
            .get_word_lookup_cache(word, request.context_sentence.as_deref())
        {
            if cached_entry.provider_id == provider_id {
                if let Some((lemma, note)) = extract_note_and_lemma_from_json(&cached_entry.raw_json)
                {
                    let _ = state.storage.update_word_lookup_context(
                        word,
                        &lemma,
                        &note,
                        request.context_sentence.as_deref(),
                    );
                }
                let already_escalated = cached_entry.model.contains(" -> ");
                let _ = channel.send(WordLookupStreamEvent::Completed {
                    raw_json: cached_entry.raw_json,
                    latency_ms: 0,
                    cached: true,
                    model_label: cached_entry.model,
                    escalation_available: l3_available && !already_escalated,
                    l2_provider_id: Some(provider_id.clone()),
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
    let api_key = resolve_api_key(state.secrets.as_ref(), &provider).map_err(|msg| {
        let _ = channel.send(WordLookupStreamEvent::Failed {
            code: "api-key".into(),
            message: msg.clone(),
        });
        msg
    })?;

    let lemma_opt = (!offline_lemma.is_empty()).then_some(offline_lemma.as_str());
    let anchors = collect_dictionary_anchors(&state, word, lemma_opt, offline_hint);

    let prompt_req = build_word_lookup_prompt(
        word,
        request.context_sentence.as_deref(),
        lemma_opt,
        request.source_app.as_deref(),
        &anchors,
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
                    escalation_available: l3_available,
                    l2_provider_id: Some(provider_id_for_cb.clone()),
                });
            }
            AnalysisStreamEvent::Failed { code, message } => {
                let _ = channel.send(WordLookupStreamEvent::Failed { code, message });
            }
        })
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn cancel_word_lookup(request_id: String, state: State<'_, AppState>) -> Result<(), String> {
    let _ = state.cancel_word_in_flight(&request_id);
    Ok(())
}

pub(crate) fn normalize_followup_request_id(request_id: &str) -> String {
    let trimmed = request_id.trim();
    if trimmed.starts_with(WORD_FOLLOWUP_REQUEST_PREFIX) {
        trimmed.to_string()
    } else {
        format!("{WORD_FOLLOWUP_REQUEST_PREFIX}{trimmed}")
    }
}

pub(crate) fn followup_cancellation_prefix(normalized_request_id: &str) -> &'static str {
    if normalized_request_id.starts_with(WORD_FOLLOWUP_POPOVER_REQUEST_PREFIX) {
        WORD_FOLLOWUP_POPOVER_REQUEST_PREFIX
    } else if normalized_request_id.starts_with(WORD_FOLLOWUP_MAIN_REQUEST_PREFIX) {
        WORD_FOLLOWUP_MAIN_REQUEST_PREFIX
    } else {
        WORD_FOLLOWUP_REQUEST_PREFIX
    }
}

pub(crate) fn register_word_followup_token(
    state: &AppState,
    raw_request_id: &str,
) -> (String, CancellationToken) {
    let request_id = normalize_followup_request_id(raw_request_id);
    let cancel_prefix = followup_cancellation_prefix(&request_id);
    state.cancel_word_in_flight_prefix(cancel_prefix);
    let cancel = CancellationToken::new();
    state.register_word_in_flight(&request_id, cancel.clone());
    (request_id, cancel)
}

pub(crate) fn resolve_followup_provider_from_storage(
    storage: &crate::storage::Storage,
    requested_provider_id: Option<&str>,
) -> Option<String> {
    let fallback_provider_id = resolve_main_strong_provider_from_storage(storage, None);
    resolve_word_followup_provider_id(requested_provider_id, fallback_provider_id.as_deref())
}

#[tauri::command]
pub async fn run_word_followup(
    request: RunWordFollowupInput,
    channel: Channel<WordFollowupStreamEvent>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let word = request.word.trim();
    if word.is_empty() {
        let msg = "word cannot be empty".to_string();
        let _ = channel.send(WordFollowupStreamEvent::Failed {
            code: "invalid-input".into(),
            message: msg.clone(),
        });
        return Err(msg);
    }

    let question = request.question.trim();
    if question.is_empty() {
        let msg = "question cannot be empty".to_string();
        let _ = channel.send(WordFollowupStreamEvent::Failed {
            code: "invalid-input".into(),
            message: msg.clone(),
        });
        return Err(msg);
    }

    let (request_id, cancel) = register_word_followup_token(&state, &request.request_id);
    let _guard = InFlightGuard {
        registry: &state.word_in_flight,
        request_id,
    };

    if cancel.is_cancelled() {
        let _ = channel.send(WordFollowupStreamEvent::Failed {
            code: "cancelled".into(),
            message: "word followup cancelled".into(),
        });
        return Ok(());
    }

    let Some(provider_id) =
        resolve_followup_provider_from_storage(&state.storage, request.provider_id.as_deref())
    else {
        let msg = "no LLM provider configured for follow-up".to_string();
        let _ = channel.send(WordFollowupStreamEvent::Failed {
            code: "provider-not-found".into(),
            message: msg.clone(),
        });
        return Err(msg);
    };

    let provider = match state.storage.get_provider(&provider_id) {
        Ok(Some(p)) => p,
        Ok(None) => {
            let msg = format!("provider not found: {provider_id}");
            let _ = channel.send(WordFollowupStreamEvent::Failed {
                code: "provider-not-found".into(),
                message: msg.clone(),
            });
            return Err(msg);
        }
        Err(err) => {
            let msg = err.to_string();
            let _ = channel.send(WordFollowupStreamEvent::Failed {
                code: "storage".into(),
                message: msg.clone(),
            });
            return Err(msg);
        }
    };
    let model_label = provider_model_name(&provider).to_string();
    let api_key = resolve_api_key(state.secrets.as_ref(), &provider).map_err(|msg| {
        let _ = channel.send(WordFollowupStreamEvent::Failed {
            code: "api-key".into(),
            message: msg.clone(),
        });
        msg
    })?;

    let prompt_req = build_word_followup_prompt(
        word,
        request.context_sentence.as_deref(),
        request.lemma.as_deref(),
        request.current_meaning.as_deref(),
        question,
        cancel,
    );

    let http_client = state.http_client().map_err(|err| {
        let _ = channel.send(WordFollowupStreamEvent::Failed {
            code: "http-client".into(),
            message: err.to_string(),
        });
        err.to_string()
    })?;
    let client = create_provider_with_client(http_client, &provider, api_key).map_err(|err| {
        let _ = channel.send(WordFollowupStreamEvent::Failed {
            code: "provider-init".into(),
            message: err.to_string(),
        });
        err.to_string()
    })?;

    let model_for_cb = model_label.clone();
    client
        .stream_analysis(prompt_req, |event| match event {
            AnalysisStreamEvent::RetrievalReady { .. } => {}
            AnalysisStreamEvent::TokenDelta { chunk } => {
                let _ = channel.send(WordFollowupStreamEvent::TokenDelta { chunk });
            }
            AnalysisStreamEvent::Completed {
                raw_json,
                latency_ms,
            } => {
                let _ = channel.send(WordFollowupStreamEvent::Completed {
                    answer: raw_json,
                    latency_ms,
                    model_label: model_for_cb.clone(),
                });
            }
            AnalysisStreamEvent::Failed { code, message } => {
                let _ = channel.send(WordFollowupStreamEvent::Failed { code, message });
            }
        })
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn cancel_word_followup(request_id: String, state: State<'_, AppState>) -> Result<(), String> {
    let normalized = normalize_followup_request_id(&request_id);
    let _ = state.cancel_word_in_flight(&normalized);
    Ok(())
}

pub(crate) fn normalize_escalation_request_id(request_id: &str) -> String {
    let trimmed = request_id.trim();
    if trimmed.starts_with(WORD_ESCALATION_REQUEST_PREFIX) {
        trimmed.to_string()
    } else {
        format!("{WORD_ESCALATION_REQUEST_PREFIX}{trimmed}")
    }
}

pub(crate) fn escalation_cancellation_prefix(normalized_request_id: &str) -> &'static str {
    if normalized_request_id.starts_with(WORD_ESCALATION_POPOVER_REQUEST_PREFIX) {
        WORD_ESCALATION_POPOVER_REQUEST_PREFIX
    } else if normalized_request_id.starts_with(WORD_ESCALATION_MAIN_REQUEST_PREFIX) {
        WORD_ESCALATION_MAIN_REQUEST_PREFIX
    } else {
        WORD_ESCALATION_REQUEST_PREFIX
    }
}

pub(crate) fn register_word_escalation_token(
    state: &AppState,
    raw_request_id: &str,
) -> (String, CancellationToken) {
    let request_id = normalize_escalation_request_id(raw_request_id);
    let cancel_prefix = escalation_cancellation_prefix(&request_id);
    state.cancel_word_in_flight_prefix(cancel_prefix);
    let cancel = CancellationToken::new();
    state.register_word_in_flight(&request_id, cancel.clone());
    (request_id, cancel)
}

pub(crate) fn persist_word_escalation_completion(
    storage: &Storage,
    cancel: &CancellationToken,
    word: &str,
    context_sentence: Option<&str>,
    l2_provider_id: &str,
    upgraded_model: &str,
    raw_json: &str,
) -> bool {
    if cancel.is_cancelled() {
        return false;
    }
    let Some((lemma, note)) = extract_note_and_lemma_from_json(raw_json) else {
        return false;
    };
    let _ = storage.update_word_lookup_context(word, &lemma, &note, context_sentence);
    let _ = storage.upgrade_word_lookup_cache(
        word,
        context_sentence,
        l2_provider_id,
        upgraded_model,
        raw_json,
    );
    true
}

#[tauri::command]
pub async fn run_word_escalation(
    request: RunWordEscalationInput,
    channel: Channel<WordEscalationStreamEvent>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let word = request.word.trim();
    if word.is_empty() {
        let msg = "word cannot be empty".to_string();
        let _ = channel.send(WordEscalationStreamEvent::Failed {
            code: "invalid-input".into(),
            message: msg.clone(),
        });
        return Err(msg);
    }

    let (request_id, cancel) = register_word_escalation_token(&state, &request.request_id);
    let _guard = InFlightGuard {
        registry: &state.word_in_flight,
        request_id,
    };

    if cancel.is_cancelled() {
        let _ = channel.send(WordEscalationStreamEvent::Failed {
            code: "cancelled".into(),
            message: "word escalation cancelled".into(),
        });
        return Ok(());
    }

    let (effective_l2_provider_id, resolved_l3_provider_id) =
        resolve_escalation_provider_from_storage(
            &state.storage,
            request.main_provider_id.as_deref(),
            request.l2_provider_id.as_deref(),
        );

    let Some(l3_provider_id) = resolved_l3_provider_id else {
        let msg = "word escalation is disabled or L3 provider matches L2 provider".to_string();
        let _ = channel.send(WordEscalationStreamEvent::Failed {
            code: "escalation-unavailable".into(),
            message: msg.clone(),
        });
        return Err(msg);
    };

    let provider = match state.storage.get_provider(&l3_provider_id) {
        Ok(Some(p)) => p,
        Ok(None) => {
            let msg = format!("provider not found: {l3_provider_id}");
            let _ = channel.send(WordEscalationStreamEvent::Failed {
                code: "provider-not-found".into(),
                message: msg.clone(),
            });
            return Err(msg);
        }
        Err(err) => {
            let msg = err.to_string();
            let _ = channel.send(WordEscalationStreamEvent::Failed {
                code: "storage".into(),
                message: msg.clone(),
            });
            return Err(msg);
        }
    };
    let l3_model_label = provider_model_name(&provider).to_string();
    let upgraded_model_label =
        format_escalated_model_label(request.l2_model_label.as_deref(), &l3_model_label);
    let api_key = resolve_api_key(state.secrets.as_ref(), &provider).map_err(|msg| {
        let _ = channel.send(WordEscalationStreamEvent::Failed {
            code: "api-key".into(),
            message: msg.clone(),
        });
        msg
    })?;

    let (offline_lemma, offline_hint) = match state.dict.lookup(word) {
        Ok(OfflineLookupOutcome::Hit { entry }) => (
            entry
                .matched_lemma
                .clone()
                .unwrap_or_else(|| entry.word.to_ascii_lowercase()),
            Some(entry.translation),
        ),
        _ => (String::new(), None),
    };
    let lemma_opt = request
        .lemma
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| (!offline_lemma.is_empty()).then_some(offline_lemma.as_str()));
    let anchors = collect_dictionary_anchors(&state, word, lemma_opt, offline_hint);

    let reason = request.escalate_reason.unwrap_or_else(|| {
        request
            .l2_raw_json
            .as_deref()
            .map(extract_escalate_reason)
            .unwrap_or(EscalateReason::None)
    });

    let prompt_req = build_word_escalation_prompt(
        word,
        request.context_sentence.as_deref(),
        lemma_opt,
        request.source_app.as_deref(),
        &anchors,
        request.l2_raw_json.as_deref(),
        reason,
        cancel.clone(),
    );

    let http_client = state.http_client().map_err(|err| {
        let _ = channel.send(WordEscalationStreamEvent::Failed {
            code: "http-client".into(),
            message: err.to_string(),
        });
        err.to_string()
    })?;
    let client = create_provider_with_client(http_client, &provider, api_key).map_err(|err| {
        let _ = channel.send(WordEscalationStreamEvent::Failed {
            code: "provider-init".into(),
            message: err.to_string(),
        });
        err.to_string()
    })?;

    let storage_for_cb = Arc::clone(&state.storage);
    let cancel_for_cb = cancel.clone();
    let word_for_cb = word.to_string();
    let sentence_for_cb = request.context_sentence.clone();
    let cache_provider_id = effective_l2_provider_id.unwrap_or_else(|| l3_provider_id.clone());
    let upgraded_model_for_cb = upgraded_model_label.clone();

    client
        .stream_analysis(prompt_req, |event| match event {
            AnalysisStreamEvent::RetrievalReady { .. } => {}
            AnalysisStreamEvent::TokenDelta { chunk } => {
                let _ = channel.send(WordEscalationStreamEvent::TokenDelta { chunk });
            }
            AnalysisStreamEvent::Completed {
                raw_json,
                latency_ms,
            } => {
                let _ = persist_word_escalation_completion(
                    &storage_for_cb,
                    &cancel_for_cb,
                    &word_for_cb,
                    sentence_for_cb.as_deref(),
                    &cache_provider_id,
                    &upgraded_model_for_cb,
                    &raw_json,
                );
                let _ = channel.send(WordEscalationStreamEvent::Completed {
                    raw_json,
                    latency_ms,
                    model_label: upgraded_model_for_cb.clone(),
                });
            }
            AnalysisStreamEvent::Failed { code, message } => {
                let _ = channel.send(WordEscalationStreamEvent::Failed { code, message });
            }
        })
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn cancel_word_escalation(request_id: String, state: State<'_, AppState>) -> Result<(), String> {
    let normalized = normalize_escalation_request_id(&request_id);
    let _ = state.cancel_word_in_flight(&normalized);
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
pub fn list_word_lookup_contexts(
    word: String,
    state: State<'_, AppState>,
) -> Result<Vec<WordLookupContextEntry>, String> {
    state
        .storage
        .list_word_lookup_contexts(&word)
        .map_err(|e| e.to_string())
}
