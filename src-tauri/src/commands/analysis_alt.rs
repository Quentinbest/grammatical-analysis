use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::State;

use crate::domain::types::{AnalysisStreamEvent, ProviderConfig};
use crate::llm::schema::alternative_parse_json_schema;
use crate::llm::{create_provider_with_client, AnalysisPromptRequest, CancellationToken};
use crate::retrieval::prompt_builder::build_alternative_parse_prompt;
use crate::storage::{CachedAlternativeParse, Storage};

use super::analysis::stream_with_schema_fallback;
use super::state::{resolve_api_key, AppState, InFlightGuard};

pub const ALT_PARSE_REQUEST_PREFIX: &str = "alt-parse-";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunAlternativeParseInput {
    pub request_id: String,
    pub source_text: String,
    pub primary_hash: String,
    pub primary_summary: String,
    pub ambiguity_note: Option<String>,
    pub provider_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum AlternativeParseStreamEvent {
    #[serde(rename_all = "camelCase")]
    TokenDelta { chunk: String },
    #[serde(rename_all = "camelCase")]
    Completed {
        raw_json: String,
        latency_ms: u64,
        cached: bool,
    },
    #[serde(rename_all = "camelCase")]
    Failed { code: String, message: String },
}

pub(crate) fn normalize_alt_request_id(request_id: &str) -> String {
    let trimmed = request_id.trim();
    if trimmed.starts_with(ALT_PARSE_REQUEST_PREFIX) {
        trimmed.to_string()
    } else {
        format!("{ALT_PARSE_REQUEST_PREFIX}{trimmed}")
    }
}

fn provider_identity(provider: &ProviderConfig) -> (String, String, String) {
    match provider {
        ProviderConfig::Ollama {
            id,
            base_url,
            model,
            ..
        }
        | ProviderConfig::OpenaiCompatible {
            id,
            base_url,
            model,
            ..
        }
        | ProviderConfig::Anthropic {
            id,
            base_url,
            model,
            ..
        } => (id.clone(), base_url.clone(), model.clone()),
    }
}

pub(crate) fn resolve_alt_provider(
    storage: &Storage,
    requested_provider_id: Option<&str>,
) -> Result<ProviderConfig, String> {
    if let Some(pid) = requested_provider_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return storage
            .get_provider(pid)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("provider not found: {pid}"));
    }

    if let Ok(Some(selected_id)) = storage.get_selected_provider_id() {
        if let Ok(Some(provider)) = storage.get_provider(&selected_id) {
            return Ok(provider);
        }
    }

    let providers = storage.list_providers().map_err(|e| e.to_string())?;
    providers
        .into_iter()
        .next()
        .ok_or_else(|| "no provider configured".to_string())
}

const MAX_ALT_CLAUSE_DEPTH: usize = 6;

fn strip_json_fence(raw_json: &str) -> &str {
    let trimmed = raw_json.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        let after_lang = rest
            .find('\n')
            .map(|idx| &rest[idx + 1..])
            .unwrap_or(rest);
        if let Some(inner) = after_lang.strip_suffix("```") {
            return inner.trim();
        }
    }
    trimmed
}

fn is_valid_sentence_pattern(val: Option<&serde_json::Value>) -> bool {
    match val {
        None => true,
        Some(v) if v.is_null() => true,
        Some(v) => matches!(
            v.as_str(),
            Some("S+V" | "S+V+O" | "S+V+O+O" | "S+V+C" | "S+V+O+C")
        ),
    }
}

fn is_valid_role(val: Option<&serde_json::Value>) -> bool {
    matches!(
        val.and_then(|v| v.as_str()),
        Some("subj" | "pred" | "obj" | "comp" | "mod")
    )
}

fn is_non_empty_str(obj: &serde_json::Map<String, serde_json::Value>, key: &str) -> bool {
    obj.get(key)
        .and_then(|v| v.as_str())
        .is_some_and(|s| !s.trim().is_empty())
}

fn is_valid_optional_str(obj: &serde_json::Map<String, serde_json::Value>, key: &str) -> bool {
    obj.get(key).is_none_or(|v| v.is_null() || v.is_string())
}

fn is_valid_optional_bool(obj: &serde_json::Map<String, serde_json::Value>, key: &str) -> bool {
    obj.get(key).is_none_or(|v| v.is_null() || v.is_boolean())
}

fn is_valid_optional_gap_index(obj: &serde_json::Map<String, serde_json::Value>, key: &str) -> bool {
    obj.get(key)
        .is_none_or(|v| v.is_null() || matches!(v.as_u64(), Some(1 | 2 | 3)))
}

fn is_valid_token_obj(obj: &serde_json::Map<String, serde_json::Value>) -> bool {
    is_non_empty_str(obj, "id")
        && is_non_empty_str(obj, "text")
        && is_valid_role(obj.get("role"))
        && obj.get("note").is_some_and(|v| v.is_string())
        && is_valid_optional_str(obj, "subLabel")
        && is_valid_optional_bool(obj, "star")
        && is_valid_optional_gap_index(obj, "antecedentIndex")
}

fn is_valid_connector_obj(obj: &serde_json::Map<String, serde_json::Value>) -> bool {
    is_non_empty_str(obj, "id")
        && is_non_empty_str(obj, "text")
        && is_non_empty_str(obj, "badge")
        && obj.get("note").is_some_and(|v| v.is_string())
        && is_valid_optional_str(obj, "subLabel")
        && is_valid_optional_bool(obj, "star")
}

fn is_valid_clause_obj(obj: &serde_json::Map<String, serde_json::Value>, depth: usize) -> bool {
    if depth > MAX_ALT_CLAUSE_DEPTH
        || !is_non_empty_str(obj, "id")
        || !is_non_empty_str(obj, "badge")
        || !is_valid_sentence_pattern(obj.get("pattern"))
        || !is_valid_optional_str(obj, "connector")
        || !is_valid_optional_str(obj, "omittedHint")
        || !is_valid_optional_bool(obj, "star")
    {
        return false;
    }
    let Some(items) = obj.get("items").and_then(|v| v.as_array()) else {
        return false;
    };
    !items.is_empty() && items.iter().all(|item| is_valid_clause_item(item, depth))
}

fn is_valid_clause_item(val: &serde_json::Value, depth: usize) -> bool {
    let Some(obj) = val.as_object() else {
        return false;
    };
    match obj.get("kind").and_then(|v| v.as_str()) {
        Some("sub-token") => is_valid_token_obj(obj),
        Some("gap") => {
            is_non_empty_str(obj, "id")
                && matches!(obj.get("index").and_then(|v| v.as_u64()), Some(1 | 2 | 3))
                && obj.get("note").is_some_and(|v| v.is_string())
        }
        Some("connector") => is_valid_connector_obj(obj),
        Some("clause") => is_valid_clause_obj(obj, depth + 1),
        _ => false,
    }
}

fn is_valid_sentence_part(val: &serde_json::Value) -> bool {
    let Some(obj) = val.as_object() else {
        return false;
    };
    match obj.get("kind").and_then(|v| v.as_str()) {
        Some("token") => is_valid_token_obj(obj),
        Some("connector") => is_valid_connector_obj(obj),
        Some("punct") => is_non_empty_str(obj, "text"),
        Some("clause") => is_valid_clause_obj(obj, 1),
        _ => false,
    }
}

pub(crate) fn is_valid_alternative_parse_json(raw_json: &str) -> bool {
    let stripped = strip_json_fence(raw_json);
    let Ok(val) = serde_json::from_str::<serde_json::Value>(stripped) else {
        return false;
    };
    let Some(obj) = val.as_object() else {
        return false;
    };
    let Some(has_alt) = obj.get("hasAlternative").and_then(|v| v.as_bool()) else {
        return false;
    };
    if !obj.get("explanation").is_some_and(|v| v.is_string()) {
        return false;
    }
    if has_alt {
        let Some(alt) = obj.get("alternative").and_then(|v| v.as_object()) else {
            return false;
        };
        let has_valid_parts = alt
            .get("parts")
            .and_then(|v| v.as_array())
            .is_some_and(|arr| !arr.is_empty() && arr.iter().all(is_valid_sentence_part));
        has_valid_parts
            && is_non_empty_str(alt, "label")
            && is_non_empty_str(alt, "meaning")
            && is_non_empty_str(alt, "recombination")
            && is_valid_sentence_pattern(alt.get("sentencePattern"))
    } else {
        obj.get("alternative").is_none_or(|v| v.is_null())
    }
}

#[tauri::command]
pub async fn run_alternative_parse(
    request: RunAlternativeParseInput,
    channel: Channel<AlternativeParseStreamEvent>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let source_text = request.source_text.trim();
    let primary_hash = request.primary_hash.trim();
    if source_text.is_empty() || primary_hash.is_empty() {
        let msg = "sourceText and primaryHash cannot be empty".to_string();
        let _ = channel.send(AlternativeParseStreamEvent::Failed {
            code: "invalid-input".into(),
            message: msg.clone(),
        });
        return Err(msg);
    }

    let request_id = normalize_alt_request_id(&request.request_id);
    let cancel = CancellationToken::new();
    state.register_in_flight(&request_id, cancel.clone());
    let _guard = InFlightGuard {
        registry: &state.in_flight,
        request_id: request_id.clone(),
    };

    if cancel.is_cancelled() {
        let _ = channel.send(AlternativeParseStreamEvent::Failed {
            code: "cancelled".into(),
            message: "alternative parse request cancelled".into(),
        });
        return Ok(());
    }

    let provider = resolve_alt_provider(&state.storage, request.provider_id.as_deref())?;
    let (provider_id, provider_base_url, provider_model) = provider_identity(&provider);

    if let Ok(Some(cached)) = state.storage.get_analysis_alternative(
        source_text,
        primary_hash,
        &provider_id,
        &provider_model,
    ) {
        let _ = channel.send(AlternativeParseStreamEvent::Completed {
            raw_json: cached.raw_json,
            latency_ms: 0,
            cached: true,
        });
        return Ok(());
    }

    let api_key = resolve_api_key(state.secrets.as_ref(), &provider)?;
    let (system_prompt, user_prompt) = build_alternative_parse_prompt(
        source_text,
        &request.primary_summary,
        request.ambiguity_note.as_deref(),
    );

    let mut prompt_req = AnalysisPromptRequest::new(system_prompt, user_prompt);
    prompt_req.cancel = cancel.clone();
    prompt_req.structured_output = Some(alternative_parse_json_schema());

    let http_client = state.http_client().map_err(|err| {
        let _ = channel.send(AlternativeParseStreamEvent::Failed {
            code: "network".into(),
            message: err.to_string(),
        });
        err.to_string()
    })?;
    let client = create_provider_with_client(http_client, &provider, api_key).map_err(|err| {
        let _ = channel.send(AlternativeParseStreamEvent::Failed {
            code: "protocol".into(),
            message: err.to_string(),
        });
        err.to_string()
    })?;

    stream_with_schema_fallback(
        &state,
        &provider_id,
        &provider_base_url,
        &provider_model,
        &client,
        prompt_req,
        |event| match event {
            AnalysisStreamEvent::RetrievalReady { .. } => {}
            AnalysisStreamEvent::TokenDelta { chunk } => {
                let _ = channel.send(AlternativeParseStreamEvent::TokenDelta { chunk });
            }
            AnalysisStreamEvent::Completed {
                raw_json,
                latency_ms,
            } => {
                if !cancel.is_cancelled() && is_valid_alternative_parse_json(&raw_json) {
                    let _ = state.storage.put_analysis_alternative(
                        source_text,
                        primary_hash,
                        &provider_id,
                        &provider_model,
                        &raw_json,
                    );
                }
                let _ = channel.send(AlternativeParseStreamEvent::Completed {
                    raw_json,
                    latency_ms,
                    cached: false,
                });
            }
            AnalysisStreamEvent::Failed { code, message } => {
                let _ = channel.send(AlternativeParseStreamEvent::Failed { code, message });
            }
        },
    )
    .await
}

#[tauri::command]
pub fn cancel_alternative_parse(
    request_id: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let normalized = normalize_alt_request_id(&request_id);
    let _ = state.cancel_in_flight(&normalized);
    Ok(())
}

#[tauri::command]
pub fn get_cached_alternative_parse(
    source_text: String,
    primary_hash: String,
    provider_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Option<CachedAlternativeParse>, String> {
    let source_text = source_text.trim();
    let primary_hash = primary_hash.trim();
    if source_text.is_empty() || primary_hash.is_empty() {
        return Ok(None);
    }
    let Ok(provider) = resolve_alt_provider(&state.storage, provider_id.as_deref()) else {
        return Ok(None);
    };
    let (pid, _, model) = provider_identity(&provider);
    state
        .storage
        .get_analysis_alternative(source_text, primary_hash, &pid, &model)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_alt_request_id_enforces_prefix() {
        assert_eq!(normalize_alt_request_id("42"), "alt-parse-42");
        assert_eq!(normalize_alt_request_id("alt-parse-42"), "alt-parse-42");
    }

    #[test]
    fn validates_alternative_parse_json_before_caching() {
        assert!(is_valid_alternative_parse_json(
            r#"{"hasAlternative":false,"explanation":"No second parse.","alternative":null}"#
        ));
        assert!(is_valid_alternative_parse_json(
            r#"{"hasAlternative":true,"explanation":"PP attachment","alternative":{"label":"作定语","meaning":"我看见拿着望远镜的人。","parts":[{"kind":"token","id":"t1","text":"I","role":"subj","note":"主语"}],"recombination":"主谓宾"}}"#
        ));
        assert!(!is_valid_alternative_parse_json(
            r#"{"hasAlternative":true,"explanation":"Missing alt","alternative":null}"#
        ));
        assert!(!is_valid_alternative_parse_json("{broken"));
    }

    #[test]
    fn resolve_alt_provider_uses_explicit_then_selected_then_first() {
        let storage = Storage::open_in_memory().expect("open storage");
        let providers = storage.list_providers().expect("list providers");
        assert!(providers.len() >= 2);
        let (first_id, _, _) = provider_identity(&providers[0]);
        let (second_id, _, _) = provider_identity(&providers[1]);

        let p_default = resolve_alt_provider(&storage, None).expect("default");
        assert_eq!(provider_identity(&p_default).0, first_id);

        storage
            .set_selected_provider_id(Some(&second_id))
            .expect("select second");
        let p_selected = resolve_alt_provider(&storage, None).expect("selected");
        assert_eq!(provider_identity(&p_selected).0, second_id);

        let p_explicit = resolve_alt_provider(&storage, Some(&first_id)).expect("explicit");
        assert_eq!(provider_identity(&p_explicit).0, first_id);
    }
}
