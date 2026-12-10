use serde::{Deserialize, Serialize};

use crate::dict::{DictStatus, OfflineLookupOutcome};
use crate::llm::{AnalysisPromptRequest, CancellationToken};
use crate::storage::{PreviousWordLookup, OFFLINE_ONLY_PROVIDER_SENTINEL};

pub const DICT_DOWNLOAD_PROGRESS_EVENT: &str = "dict://download-progress";

pub const WORD_LOOKUP_SYSTEM_PROMPT: &str = r#"You are a concise English-to-Chinese contextual dictionary assistant.
Return ONLY a single valid JSON object (no markdown fences, no extra prose) with these exact keys:
{
  "word": "<input word or phrase>",
  "lemma": "<base dictionary form>",
  "pos": "<part of speech in this context, e.g. n., v., adj., phr.>",
  "context_meaning": "<precise Chinese meaning for this context, <= 20 Chinese chars>",
  "note": "<one concise Chinese sentence explaining usage/nuance, <= 45 Chinese chars>"
}"#;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunWordLookupInput {
    pub request_id: String,
    pub word: String,
    pub context_sentence: Option<String>,
    pub source_app: Option<String>,
    pub provider_id: Option<String>,
    #[serde(default)]
    pub force_refresh: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum WordLookupStreamEvent {
    #[serde(rename_all = "camelCase")]
    OfflineReady {
        outcome: OfflineLookupOutcome,
        dict_status: DictStatus,
        lookup_count: Option<u64>,
        #[serde(default)]
        previous_lookup: Option<PreviousWordLookup>,
        #[serde(default)]
        llm_skipped: bool,
    },
    #[serde(rename_all = "camelCase")]
    TokenDelta { chunk: String },
    #[serde(rename_all = "camelCase")]
    Completed {
        raw_json: String,
        latency_ms: u64,
        #[serde(default)]
        cached: bool,
        #[serde(default)]
        model_label: String,
    },
    #[serde(rename_all = "camelCase")]
    Failed { code: String, message: String },
}

pub fn resolve_word_lookup_provider_id(
    dedicated_word_provider: Option<&str>,
    fallback_request_provider: Option<&str>,
) -> Option<String> {
    if let Some(dedicated) = dedicated_word_provider.map(str::trim).filter(|s| !s.is_empty()) {
        if dedicated == OFFLINE_ONLY_PROVIDER_SENTINEL {
            return None;
        }
        return Some(dedicated.to_string());
    }
    if let Some(fallback) = fallback_request_provider.map(str::trim).filter(|s| !s.is_empty()) {
        if fallback == OFFLINE_ONLY_PROVIDER_SENTINEL {
            return None;
        }
        return Some(fallback.to_string());
    }
    None
}

pub fn build_word_lookup_prompt(
    word: &str,
    context_sentence: Option<&str>,
    offline_translation: Option<&str>,
    cancel: CancellationToken,
) -> AnalysisPromptRequest {
    let ctx = context_sentence
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("(none)");
    let mut user_prompt = format!("Word/Phrase: {}\nContext sentence: {ctx}", word.trim());
    if let Some(hint) = offline_translation.map(str::trim).filter(|s| !s.is_empty()) {
        let compact_hint: String = hint.chars().take(180).collect();
        user_prompt.push_str(&format!("\nDictionary senses hint: {compact_hint}"));
    }
    let mut req = AnalysisPromptRequest::new(WORD_LOOKUP_SYSTEM_PROMPT.to_string(), user_prompt);
    req.cancel = cancel;
    req
}

pub fn extract_note_and_lemma_from_json(raw_json: &str) -> Option<(String, String)> {
    let trimmed = raw_json.trim();
    let cleaned = if let Some(after_open) = trimmed.strip_prefix("```") {
        let body = after_open
            .strip_prefix("json")
            .or_else(|| after_open.strip_prefix("JSON"))
            .unwrap_or(after_open)
            .trim_start();
        body.strip_suffix("```").unwrap_or(body).trim()
    } else {
        trimmed
    };

    let val: serde_json::Value = serde_json::from_str(cleaned).ok()?;
    let obj = val.as_object()?;
    let meaning = obj
        .get("context_meaning")
        .or_else(|| obj.get("contextMeaning"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let lemma = obj
        .get("lemma")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let note = obj
        .get("note")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let combined = match note {
        Some(n) => format!("{meaning} — {n}"),
        None => meaning.to_string(),
    };
    Some((lemma, combined))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_compact_prompt_without_bm25_and_extracts_note_and_lemma() {
        let req = build_word_lookup_prompt(
            "sanction",
            Some("The board refused to sanction the overrun."),
            Some("v. 批准；制裁"),
            CancellationToken::new(),
        );
        assert!(req.user_prompt.contains("Word/Phrase: sanction"));
        assert!(req
            .user_prompt
            .contains("Context sentence: The board refused to sanction the overrun."));
        assert!(req.user_prompt.contains("Dictionary senses hint: v. 批准；制裁"));

        let parsed = extract_note_and_lemma_from_json(
            r#"```json
            {"word":"sanction","lemma":"sanction","pos":"v.","context_meaning":"批准；认可","note":"表示正式许可。"}
            ```"#,
        )
        .expect("extract note");
        assert_eq!(parsed.0, "sanction");
        assert_eq!(parsed.1, "批准；认可 — 表示正式许可。");
    }

    #[test]
    fn resolves_word_lookup_provider_precedence_and_offline_sentinel() {
        assert_eq!(
            resolve_word_lookup_provider_id(Some("prov-fast"), Some("prov-grammar")).as_deref(),
            Some("prov-fast")
        );
        assert_eq!(
            resolve_word_lookup_provider_id(None, Some("prov-grammar")).as_deref(),
            Some("prov-grammar")
        );
        assert_eq!(
            resolve_word_lookup_provider_id(Some(OFFLINE_ONLY_PROVIDER_SENTINEL), Some("prov-grammar")),
            None
        );
        assert_eq!(
            resolve_word_lookup_provider_id(None, Some(OFFLINE_ONLY_PROVIDER_SENTINEL)),
            None
        );
    }
}
