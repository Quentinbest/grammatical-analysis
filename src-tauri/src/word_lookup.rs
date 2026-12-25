use serde::{Deserialize, Serialize};

use crate::dict::{DictStatus, OfflineLookupOutcome};
use crate::llm::{prompt_guard as pg, AnalysisPromptRequest, CancellationToken};
use crate::storage::{
    PreviousWordLookup, ESCALATION_DISABLED_SENTINEL, OFFLINE_ONLY_PROVIDER_SENTINEL,
};

pub const DICT_DOWNLOAD_PROGRESS_EVENT: &str = "dict://download-progress";
pub const MAX_DICTIONARY_ANCHOR_CHARS: usize = 600;
pub const MAX_ESCALATION_DRAFT_CHARS: usize = 600;
pub const WORD_FOLLOWUP_REQUEST_PREFIX: &str = "word-fu-";
pub const WORD_FOLLOWUP_MAIN_REQUEST_PREFIX: &str = "word-fu-main-";
pub const WORD_FOLLOWUP_POPOVER_REQUEST_PREFIX: &str = "word-fu-wp-";
pub const WORD_ESCALATION_REQUEST_PREFIX: &str = "word-esc-";
pub const WORD_ESCALATION_POPOVER_REQUEST_PREFIX: &str = "word-esc-wp-";

pub const WORD_FOLLOWUP_SYSTEM_PROMPT: &str = r#"You are a concise, authoritative English language tutor answering a learner's follow-up question about an English word or phrase in context.
Respond directly in concise Simplified Chinese (with English examples or collocations where helpful).
Keep the answer focused, scannable, and under 220 Chinese characters unless the question asks for multiple examples.
Do not wrap the response in JSON or code fences."#;

pub const WORD_LOOKUP_SYSTEM_PROMPT: &str = r#"You are a concise English-to-Chinese contextual dictionary assistant.
Ground your definition in the provided dictionary anchors when available, and match the exact usage of the <<marked>> word in the context sentence.
Return ONLY a single valid JSON object (no markdown fences, no extra prose) with these keys:
{
  "word": "<input word or phrase>",
  "lemma": "<base dictionary form>",
  "pos": "<part of speech in this context, e.g. n., v., adj., phr.>",
  "context_meaning": "<precise Chinese meaning for this context, <= 20 Chinese chars>",
  "note": "<one concise Chinese sentence explaining usage/nuance, <= 45 Chinese chars>",
  "sense_index": "<optional 1-based integer matching the numbered dictionary anchor sense, or null>",
  "english_hint": "<optional concise English paraphrase in this context, <= 14 words, or null>",
  "escalate": "<NONE | MISSING_SENSE | IDIOM_METAPHOR | COMPLEX_SYNTAX; use NONE for normal literal meanings>"
}"#;

pub const WORD_ESCALATION_SYSTEM_PROMPT: &str = r#"You are an expert English-to-Chinese lexicographer performing a deep Layer-3 contextual disambiguation for a difficult word, idiom, metaphor, or complex syntactic usage.
Ground your analysis in the provided dictionary anchors, the <<marked>> target in the context sentence, the fast-model draft, and the escalation reason.
Return ONLY a single valid JSON object (no markdown fences, no extra prose) with these keys:
{
  "word": "<input word or phrase>",
  "lemma": "<base dictionary form>",
  "pos": "<part of speech in this context, e.g. n., v., adj., phr.>",
  "context_meaning": "<precise Chinese meaning for this context, <= 24 Chinese chars>",
  "note": "<clear Chinese explanation of the idiom, metaphor, nuance, or syntactic role, <= 90 Chinese chars>",
  "sense_index": "<optional 1-based integer matching the numbered dictionary anchor sense, or null>",
  "english_hint": "<optional concise English paraphrase in this context, <= 16 words, or null>",
  "escalate": "NONE"
}"#;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EscalateReason {
    #[default]
    None,
    MissingSense,
    IdiomMetaphor,
    ComplexSyntax,
}

impl EscalateReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "NONE",
            Self::MissingSense => "MISSING_SENSE",
            Self::IdiomMetaphor => "IDIOM_METAPHOR",
            Self::ComplexSyntax => "COMPLEX_SYNTAX",
        }
    }

    pub fn is_escalatable(self) -> bool {
        !matches!(self, Self::None)
    }

    pub fn parse_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_uppercase().as_str() {
            "MISSING_SENSE" => Self::MissingSense,
            "IDIOM_METAPHOR" => Self::IdiomMetaphor,
            "COMPLEX_SYNTAX" => Self::ComplexSyntax,
            _ => Self::None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DictionaryAnchors {
    pub kaikki_senses: Vec<String>,
    pub mdict_source: Option<String>,
    pub mdict_text: Option<String>,
    pub ecdict_senses: Option<String>,
}

fn truncate_chars_with_ellipsis(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    if max_chars == 1 {
        return "…".to_string();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

fn push_anchor_segment(out: &mut String, used: &mut usize, max_chars: usize, segment: &str) -> bool {
    let trimmed = segment.trim();
    if trimmed.is_empty() {
        return false;
    }
    let sep_len = usize::from(!out.is_empty());
    if *used + sep_len >= max_chars {
        return false;
    }
    let avail = max_chars - *used - sep_len;
    let fitted = truncate_chars_with_ellipsis(trimmed, avail);
    let fitted_len = fitted.chars().count();
    if fitted_len == 0 {
        return false;
    }
    if sep_len > 0 {
        out.push('\n');
        *used += 1;
    }
    out.push_str(&fitted);
    *used += fitted_len;
    true
}

impl DictionaryAnchors {
    pub fn is_empty(&self) -> bool {
        self.kaikki_senses.iter().all(|s| s.trim().is_empty())
            && self
                .mdict_text
                .as_deref()
                .map(str::trim)
                .map(str::is_empty)
                .unwrap_or(true)
            && self
                .ecdict_senses
                .as_deref()
                .map(str::trim)
                .map(str::is_empty)
                .unwrap_or(true)
    }

    pub fn format_for_prompt(&self, max_chars: usize) -> Option<String> {
        if max_chars == 0 || self.is_empty() {
            return None;
        }
        let mut out = String::new();
        let mut used = 0usize;

        let mut sense_num = 0usize;
        for sense in &self.kaikki_senses {
            let trimmed = sense.trim();
            if trimmed.is_empty() {
                continue;
            }
            sense_num += 1;
            let line = format!("{sense_num}. {trimmed}");
            if used + usize::from(!out.is_empty()) + 12 > max_chars && sense_num > 1 {
                break;
            }
            if !push_anchor_segment(&mut out, &mut used, max_chars, &line) {
                break;
            }
        }

        if let Some(mdict) = self.mdict_text.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let label = self
                .mdict_source
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("MDict");
            let prefix = format!("[{label}] ");
            if used + usize::from(!out.is_empty()) + prefix.chars().count() + 12 <= max_chars {
                let line = format!("{prefix}{mdict}");
                let _ = push_anchor_segment(&mut out, &mut used, max_chars, &line);
            }
        }

        if let Some(ecdict) = self
            .ecdict_senses
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let prefix = "[ECDICT] ";
            if used + usize::from(!out.is_empty()) + prefix.chars().count() + 8 <= max_chars {
                let compact: String = ecdict
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .collect::<Vec<_>>()
                    .join("; ");
                let line = format!("{prefix}{compact}");
                let _ = push_anchor_segment(&mut out, &mut used, max_chars, &line);
            }
        }

        if out.is_empty() {
            None
        } else {
            Some(out)
        }
    }
}

pub fn derive_domain_hint(source_app: Option<&str>) -> Option<String> {
    let app = source_app.map(str::trim).filter(|s| !s.is_empty())?;
    let lower = app.to_ascii_lowercase();
    let domain = if [
        "xcode",
        "code",
        "cursor",
        "zed",
        "terminal",
        "iterm",
        "warp",
        "intellij",
        "pycharm",
        "rustrover",
        "goland",
        "webstorm",
        "alacritty",
        "ghostty",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        "software engineering / technical"
    } else if ["preview", "pdf", "zotero", "kindle", "books", "readwise", "skim", "marginnote"]
        .iter()
        .any(|kw| lower.contains(kw))
    {
        "academic / reading"
    } else if ["safari", "chrome", "arc", "firefox", "edge", "brave"]
        .iter()
        .any(|kw| lower.contains(kw))
    {
        "web article / general"
    } else if ["mail", "slack", "discord", "notion", "obsidian", "notes", "linear", "figma"]
        .iter()
        .any(|kw| lower.contains(kw))
    {
        "workplace / notes"
    } else {
        return Some(format!("general ({app})"));
    };
    Some(format!("{domain} ({app})"))
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'\''
}

fn is_boundary(bytes: &[u8], start: usize, end: usize, allow_hyphen_inside: bool) -> bool {
    let left_ok = start == 0
        || (!is_word_byte(bytes[start - 1])
            && (allow_hyphen_inside || bytes[start - 1] != b'-'));
    let right_ok = end >= bytes.len()
        || (!is_word_byte(bytes[end]) && (allow_hyphen_inside || bytes[end] != b'-'));
    left_ok && right_ok
}

fn find_exact_phrase_span(sentence: &str, needle: &str, allow_hyphen_inside: bool) -> Option<(usize, usize)> {
    let needle_trimmed = needle.trim();
    if needle_trimmed.is_empty() {
        return None;
    }
    let s_lower = sentence.to_ascii_lowercase();
    let n_lower = needle_trimmed.to_ascii_lowercase();
    let s_bytes = s_lower.as_bytes();
    let n_bytes = n_lower.as_bytes();

    if n_bytes.len() > s_bytes.len() {
        return None;
    }

    let mut search_from = 0;
    while search_from + n_bytes.len() <= s_bytes.len() {
        if let Some(rel) = s_lower[search_from..].find(&n_lower) {
            let start = search_from + rel;
            let end = start + n_bytes.len();
            if sentence.is_char_boundary(start)
                && sentence.is_char_boundary(end)
                && is_boundary(s_bytes, start, end, allow_hyphen_inside)
            {
                return Some((start, end));
            }
            search_from = start + s_lower[start..].chars().next().map_or(1, char::len_utf8);
        } else {
            break;
        }
    }
    None
}

fn inflection_stems(term: &str) -> Vec<String> {
    let lower = term.trim().to_ascii_lowercase();
    let mut stems = Vec::new();
    if lower.len() < 3 {
        return stems;
    }
    stems.push(lower.clone());
    if let Some(base) = lower.strip_suffix("ied").filter(|s| s.len() >= 2) {
        stems.push(format!("{base}y"));
        stems.push(base.to_string());
    }
    if let Some(base) = lower.strip_suffix("ies").filter(|s| s.len() >= 2) {
        stems.push(format!("{base}y"));
        stems.push(base.to_string());
    }
    for suffix in ["ing", "ed", "es", "er", "est", "ly", "s"] {
        if let Some(base) = lower.strip_suffix(suffix).filter(|s| s.len() >= 3) {
            stems.push(base.to_string());
            if base.len() >= 3
                && base.as_bytes()[base.len() - 1].is_ascii_alphabetic()
                && base.as_bytes()[base.len() - 1] == base.as_bytes()[base.len() - 2]
            {
                stems.push(base[..base.len() - 1].to_string());
            }
        }
    }
    if let Some(base) = lower.strip_suffix('e').filter(|s| s.len() >= 3) {
        stems.push(base.to_string());
    }
    stems.sort_by(|a, b| b.len().cmp(&a.len()));
    stems.dedup();
    stems
}

fn find_inflection_span(sentence: &str, candidates: &[&str]) -> Option<(usize, usize)> {
    let mut stems = Vec::new();
    for cand in candidates {
        if cand.contains(char::is_whitespace) {
            continue;
        }
        stems.extend(inflection_stems(cand));
    }
    if stems.is_empty() {
        return None;
    }

    let bytes = sentence.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if !bytes[i].is_ascii_alphabetic() {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'\'') {
            i += 1;
        }
        let end = i;
        let token_lower = sentence[start..end].to_ascii_lowercase();
        for stem in &stems {
            if token_lower == *stem {
                return Some((start, end));
            }
            if let Some(rest) = token_lower.strip_prefix(stem.as_str()) {
                if matches!(
                    rest,
                    "s" | "es" | "ed" | "d" | "ing" | "er" | "est" | "ly" | "ies" | "ied" | "ying"
                ) {
                    return Some((start, end));
                }
                if rest.len() >= 3
                    && stem.as_bytes().last() == rest.as_bytes().first()
                    && matches!(&rest[1..], "ed" | "ing" | "er" | "est")
                {
                    return Some((start, end));
                }
            }
        }
    }
    None
}

pub fn mark_target_word_in_sentence(sentence: &str, word: &str, lemma: Option<&str>) -> String {
    let target = word.trim();
    if sentence.is_empty() || target.is_empty() {
        return sentence.to_string();
    }

    let has_hyphen = target.contains('-');
    let lemma_trimmed = lemma.map(str::trim).filter(|s| !s.is_empty());

    let span = find_exact_phrase_span(sentence, target, false)
        .or_else(|| lemma_trimmed.and_then(|l| find_exact_phrase_span(sentence, l, false)))
        .or_else(|| {
            if has_hyphen {
                find_exact_phrase_span(sentence, target, true)
            } else {
                None
            }
        })
        .or_else(|| {
            let mut cands = vec![target];
            if let Some(l) = lemma_trimmed {
                cands.push(l);
            }
            find_inflection_span(sentence, &cands)
        })
        .or_else(|| find_exact_phrase_span(sentence, target, true));

    let Some((start, end)) = span else {
        return sentence.to_string();
    };

    let mut out = String::with_capacity(sentence.len() + 4);
    out.push_str(&sentence[..start]);
    out.push_str("<<");
    out.push_str(&sentence[start..end]);
    out.push_str(">>");
    out.push_str(&sentence[end..]);
    out
}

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
        #[serde(default)]
        escalation_available: bool,
        #[serde(default)]
        l2_provider_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Failed { code: String, message: String },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunWordFollowupInput {
    pub request_id: String,
    pub word: String,
    pub context_sentence: Option<String>,
    pub lemma: Option<String>,
    pub current_meaning: Option<String>,
    pub question: String,
    pub provider_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum WordFollowupStreamEvent {
    #[serde(rename_all = "camelCase")]
    TokenDelta { chunk: String },
    #[serde(rename_all = "camelCase")]
    Completed {
        answer: String,
        latency_ms: u64,
        #[serde(default)]
        model_label: String,
    },
    #[serde(rename_all = "camelCase")]
    Failed { code: String, message: String },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunWordEscalationInput {
    pub request_id: String,
    pub word: String,
    pub context_sentence: Option<String>,
    pub source_app: Option<String>,
    pub lemma: Option<String>,
    pub l2_raw_json: Option<String>,
    pub l2_provider_id: Option<String>,
    pub l2_model_label: Option<String>,
    pub main_provider_id: Option<String>,
    pub escalate_reason: Option<EscalateReason>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum WordEscalationStreamEvent {
    #[serde(rename_all = "camelCase")]
    TokenDelta { chunk: String },
    #[serde(rename_all = "camelCase")]
    Completed {
        raw_json: String,
        latency_ms: u64,
        #[serde(default)]
        model_label: String,
    },
    #[serde(rename_all = "camelCase")]
    Failed { code: String, message: String },
}

pub fn resolve_word_escalation_provider_id(
    escalation_pref: Option<&str>,
    main_strong_provider: Option<&str>,
    l2_provider_id: Option<&str>,
) -> Option<String> {
    let candidate = if let Some(pref) = escalation_pref.map(str::trim).filter(|s| !s.is_empty()) {
        if pref == ESCALATION_DISABLED_SENTINEL || pref == OFFLINE_ONLY_PROVIDER_SENTINEL {
            return None;
        }
        Some(pref.to_string())
    } else {
        main_strong_provider
            .map(str::trim)
            .filter(|s| {
                !s.is_empty()
                    && *s != ESCALATION_DISABLED_SENTINEL
                    && *s != OFFLINE_ONLY_PROVIDER_SENTINEL
            })
            .map(str::to_string)
    }?;

    if l2_provider_id.map(str::trim).filter(|s| !s.is_empty()) == Some(candidate.as_str()) {
        return None;
    }

    Some(candidate)
}

pub fn format_escalated_model_label(l2_model: Option<&str>, l3_model: &str) -> String {
    let l3 = l3_model.trim();
    match l2_model.map(str::trim).filter(|s| !s.is_empty()) {
        Some(l2) => {
            let base_l2 = l2.split(" -> ").next().unwrap_or(l2).trim();
            if base_l2.is_empty() {
                l3.to_string()
            } else {
                format!("{base_l2} -> {l3}")
            }
        }
        None => l3.to_string(),
    }
}

fn wrap_word_prompt(system_prompt: &str, user_body: String, cancel: CancellationToken) -> AnalysisPromptRequest {
    let wrapped = format!("<{0}>\n{user_body}\n</{0}>", pg::UNTRUSTED_INPUT_TAG);
    let mut req = AnalysisPromptRequest::new(pg::append_anti_injection_directive(system_prompt), wrapped);
    req.cancel = cancel;
    req
}

fn sanitize_and_mark_context(context_sentence: Option<&str>, clean_word: &str, lemma: Option<&str>) -> Option<String> {
    let clean_lemma = lemma.map(str::trim).filter(|s| !s.is_empty()).map(pg::sanitize_untrusted_text);
    context_sentence
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| mark_target_word_in_sentence(&pg::sanitize_untrusted_text(s), clean_word, clean_lemma.as_deref()))
}

pub fn build_word_escalation_prompt(
    word: &str,
    context_sentence: Option<&str>,
    lemma: Option<&str>,
    source_app: Option<&str>,
    anchors: &DictionaryAnchors,
    l2_draft_json: Option<&str>,
    escalate_reason: EscalateReason,
    cancel: CancellationToken,
) -> AnalysisPromptRequest {
    let trimmed_word = pg::sanitize_untrusted_text(word.trim());
    let marked_ctx = sanitize_and_mark_context(context_sentence, &trimmed_word, lemma);
    let ctx_display = marked_ctx.as_deref().unwrap_or("(none)");
    let mut user_prompt = String::new();
    if let Some(domain) = derive_domain_hint(source_app) {
        user_prompt.push_str(&format!("DOMAIN: {}\n", pg::sanitize_untrusted_text(&domain)));
    }
    user_prompt.push_str(&format!(
        "Word/Phrase: {trimmed_word}\nContext sentence: {ctx_display}\nEscalation reason: {}",
        escalate_reason.as_str()
    ));
    if let Some(anchor_block) = anchors.format_for_prompt(MAX_DICTIONARY_ANCHOR_CHARS) {
        user_prompt.push_str(&format!("\nDictionary anchors:\n{}", pg::sanitize_untrusted_text(&anchor_block)));
    }
    if let Some(draft) = l2_draft_json.map(str::trim).filter(|s| !s.is_empty()) {
        let bounded = truncate_chars_with_ellipsis(&pg::sanitize_untrusted_text(draft), MAX_ESCALATION_DRAFT_CHARS);
        user_prompt.push_str(&format!("\nFast-model draft:\n{bounded}"));
    }
    wrap_word_prompt(WORD_ESCALATION_SYSTEM_PROMPT, user_prompt, cancel)
}

pub fn resolve_word_followup_provider_id(
    requested_provider: Option<&str>,
    default_provider: Option<&str>,
) -> Option<String> {
    if let Some(requested) = requested_provider.map(str::trim).filter(|s| !s.is_empty()) {
        if requested != OFFLINE_ONLY_PROVIDER_SENTINEL {
            return Some(requested.to_string());
        }
    }
    if let Some(default_id) = default_provider.map(str::trim).filter(|s| !s.is_empty()) {
        if default_id != OFFLINE_ONLY_PROVIDER_SENTINEL {
            return Some(default_id.to_string());
        }
    }
    None
}

pub fn build_word_followup_prompt(
    word: &str,
    context_sentence: Option<&str>,
    lemma: Option<&str>,
    current_meaning: Option<&str>,
    question: &str,
    cancel: CancellationToken,
) -> AnalysisPromptRequest {
    let trimmed_word = pg::sanitize_untrusted_text(word.trim());
    let trimmed_question = pg::sanitize_untrusted_text(question.trim());
    let mut untrusted_body = format!("Word/Phrase: {trimmed_word}");
    if let Some(ctx) = sanitize_and_mark_context(context_sentence, &trimmed_word, lemma) {
        untrusted_body.push_str(&format!("\nContext sentence: {ctx}"));
    }
    if let Some(meaning) = current_meaning.map(str::trim).filter(|s| !s.is_empty()) {
        untrusted_body.push_str(&format!("\nCurrent context meaning: {}", pg::sanitize_untrusted_text(meaning)));
    }
    let mut req = wrap_word_prompt(WORD_FOLLOWUP_SYSTEM_PROMPT, untrusted_body, cancel);
    req.user_prompt
        .push_str(&format!("\n\nFollow-up question: {trimmed_question}"));
    req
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
    lemma: Option<&str>,
    source_app: Option<&str>,
    anchors: &DictionaryAnchors,
    cancel: CancellationToken,
) -> AnalysisPromptRequest {
    let trimmed_word = pg::sanitize_untrusted_text(word.trim());
    let marked_ctx = sanitize_and_mark_context(context_sentence, &trimmed_word, lemma);
    let ctx_display = marked_ctx.as_deref().unwrap_or("(none)");
    let mut user_prompt = String::new();
    if let Some(domain) = derive_domain_hint(source_app) {
        user_prompt.push_str(&format!("DOMAIN: {}\n", pg::sanitize_untrusted_text(&domain)));
    }
    user_prompt.push_str(&format!("Word/Phrase: {trimmed_word}\nContext sentence: {ctx_display}"));
    if let Some(anchor_block) = anchors.format_for_prompt(MAX_DICTIONARY_ANCHOR_CHARS) {
        user_prompt.push_str(&format!("\nDictionary anchors:\n{}", pg::sanitize_untrusted_text(&anchor_block)));
    }
    wrap_word_prompt(WORD_LOOKUP_SYSTEM_PROMPT, user_prompt, cancel)
}

fn strip_json_fence(raw_json: &str) -> &str {
    let trimmed = raw_json.trim();
    if let Some(after_open) = trimmed.strip_prefix("```") {
        let body = after_open
            .strip_prefix("json")
            .or_else(|| after_open.strip_prefix("JSON"))
            .unwrap_or(after_open)
            .trim_start();
        body.strip_suffix("```").unwrap_or(body).trim()
    } else {
        trimmed
    }
}

pub fn extract_escalate_reason(raw_json: &str) -> EscalateReason {
    let cleaned = strip_json_fence(raw_json);
    let Ok(val) = serde_json::from_str::<serde_json::Value>(cleaned) else {
        return EscalateReason::None;
    };
    let Some(raw) = val
        .as_object()
        .and_then(|obj| obj.get("escalate"))
        .and_then(|v| v.as_str())
    else {
        return EscalateReason::None;
    };
    EscalateReason::parse_lossy(raw)
}

pub fn extract_note_and_lemma_from_json(raw_json: &str) -> Option<(String, String)> {
    let cleaned = strip_json_fence(raw_json);

    let val: serde_json::Value = serde_json::from_str(cleaned).ok()?;
    let obj = val.as_object()?;
    if let Some(v) = obj.get("sense_index").or_else(|| obj.get("senseIndex")) {
        if !v.is_null() && !v.as_u64().is_some_and(|n| n >= 1) {
            return None;
        }
    }
    if let Some(v) = obj.get("english_hint").or_else(|| obj.get("englishHint")) {
        if !v.is_null() && !v.is_string() {
            return None;
        }
    }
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
    use std::time::Instant;

    use super::*;
    use crate::dict::mdict::strip_mdict_html_to_plain_text;

    #[test]
    fn builds_compact_prompt_with_anchors_domain_and_inline_marker() {
        let anchors = DictionaryAnchors {
            kaikki_senses: vec![
                "(v.) To give official approval or permission for.".into(),
                "(v.) To impose a penalty on.".into(),
            ],
            mdict_source: Some("OALD 10".into()),
            mdict_text: Some("formal to give official permission".into()),
            ecdict_senses: Some("v. 批准；制裁".into()),
        };
        let req = build_word_lookup_prompt(
            "sanction",
            Some("The board refused to sanction the overrun."),
            Some("sanction"),
            Some("Preview"),
            &anchors,
            CancellationToken::new(),
        );
        assert!(req.user_prompt.contains("DOMAIN: academic / reading (Preview)"));
        assert!(req.user_prompt.contains("Word/Phrase: sanction"));
        assert!(req
            .user_prompt
            .contains("Context sentence: The board refused to <<sanction>> the overrun."));
        assert!(req.user_prompt.contains("1. (v.) To give official approval"));
        assert!(req.user_prompt.contains("[OALD 10]"));
        assert!(req.user_prompt.contains("[ECDICT] v. 批准；制裁"));
        assert!(req.system_prompt.contains("sense_index"));
        assert!(req.system_prompt.contains("english_hint"));
        assert!(req.system_prompt.contains(pg::ANTI_INJECTION_DIRECTIVE) && req.user_prompt.starts_with("<untrusted_input>\n") && req.user_prompt.ends_with("\n</untrusted_input>"));

        let parsed = extract_note_and_lemma_from_json(
            r#"```json
            {"word":"sanction","lemma":"sanction","pos":"v.","context_meaning":"批准；认可","note":"表示正式许可。","sense_index":1,"english_hint":"officially approve"}
            ```"#,
        )
        .expect("extract note");
        assert_eq!(parsed.0, "sanction");
        assert_eq!(parsed.1, "批准；认可 — 表示正式许可。");
    }

    #[test]
    fn marks_target_word_for_exact_inflection_phrase_compound_and_absent_lemma() {
        assert_eq!(
            mark_target_word_in_sentence(
                "The board refused to sanction the overrun.",
                "sanction",
                Some("sanction")
            ),
            "The board refused to <<sanction>> the overrun."
        );

        assert_eq!(
            mark_target_word_in_sentence(
                "Regulators sanctioned the bank immediately.",
                "sanction",
                Some("sanction")
            ),
            "Regulators <<sanctioned>> the bank immediately."
        );

        assert_eq!(
            mark_target_word_in_sentence(
                "We should not try to boil the ocean in v1.",
                "boil the ocean",
                None
            ),
            "We should not try to <<boil the ocean>> in v1."
        );

        assert_eq!(
            mark_target_word_in_sentence(
                "She built a state-of-the-art parser.",
                "state-of-the-art",
                None
            ),
            "She built a <<state-of-the-art>> parser."
        );

        let unchanged = "The sky turned amber before dusk.";
        assert_eq!(
            mark_target_word_in_sentence(unchanged, "ephemeral", None),
            unchanged
        );
    }

    #[test]
    fn enforces_strict_600_char_priority_budget_for_dictionary_anchors() {
        let anchors = DictionaryAnchors {
            kaikki_senses: (1..=10)
                .map(|i| format!("(n.) Sense {i}: {}", "authoritative gloss ".repeat(5)))
                .collect(),
            mdict_source: Some("OALD 10".into()),
            mdict_text: Some("MDict detailed definition ".repeat(30)),
            ecdict_senses: Some("n. 释义 ".repeat(40)),
        };

        let formatted = anchors
            .format_for_prompt(MAX_DICTIONARY_ANCHOR_CHARS)
            .expect("formatted anchors");
        assert!(
            formatted.chars().count() <= MAX_DICTIONARY_ANCHOR_CHARS,
            "anchors exceeded 600-char budget: {}",
            formatted.chars().count()
        );
        assert!(formatted.starts_with("1. (n.) Sense 1:"));
        assert!(!formatted.contains("[ECDICT]"));

        let mdict_over_ecdict = DictionaryAnchors {
            kaikki_senses: Vec::new(),
            mdict_source: Some("LDOCE".into()),
            mdict_text: Some("Longman entry ".repeat(50)),
            ecdict_senses: Some("n. 简明释义".into()),
        };
        let formatted_mdict = mdict_over_ecdict
            .format_for_prompt(MAX_DICTIONARY_ANCHOR_CHARS)
            .expect("mdict anchors");
        assert!(formatted_mdict.chars().count() <= MAX_DICTIONARY_ANCHOR_CHARS);
        assert!(formatted_mdict.starts_with("[LDOCE] "));
    }

    #[test]
    fn anchor_extraction_and_html_strip_stay_well_under_5ms() {
        let html = format!(
            "<style>.hw {{ color: red; }}</style><script>alert(1)</script>\
             <div class=\"entry\"><b>sanction</b> /ˈsæŋkʃn/ \
             <a href=\"sound://sanction.mp3\">Play</a>\
             <p>1. official permission or approval for an action &amp; policy.</p>\
             <p>2. a threatened penalty for disobeying a law.</p>{}</div>",
            "<span class=\"ex\">Example sentence for stress testing.</span>".repeat(20)
        );
        let start = Instant::now();
        let mut last_len = 0usize;
        for _ in 0..100 {
            let plain = strip_mdict_html_to_plain_text(&html, Some("sanction"));
            let anchors = DictionaryAnchors {
                kaikki_senses: vec!["(v.) official approval".into()],
                mdict_source: Some("OALD".into()),
                mdict_text: Some(plain),
                ecdict_senses: Some("v. 批准；制裁".into()),
            };
            let formatted = anchors.format_for_prompt(MAX_DICTIONARY_ANCHOR_CHARS).unwrap();
            last_len = formatted.chars().count();
        }
        let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
        let per_call_ms = elapsed_ms / 100.0;
        assert!(last_len > 0 && last_len <= MAX_DICTIONARY_ANCHOR_CHARS);
        assert!(
            per_call_ms < 5.0,
            "anchor extraction + HTML strip too slow: {per_call_ms:.3} ms/call"
        );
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

    #[test]
    fn mark_target_word_does_not_panic_on_multibyte_utf8() {
        assert_eq!(mark_target_word_in_sentence("aéé", "é", None), "aé<<é>>");
        assert_eq!(mark_target_word_in_sentence("hello", "丸s", None), "hello");
    }

    #[test]
    fn extract_note_and_lemma_rejects_invalid_optional_field_types() {
        for raw in [
            r#"{"lemma":"sanction","context_meaning":"批准","sense_index":"2"}"#,
            r#"{"lemma":"sanction","context_meaning":"批准","sense_index":0}"#,
            r#"{"lemma":"sanction","context_meaning":"批准","sense_index":-1}"#,
            r#"{"lemma":"sanction","context_meaning":"批准","sense_index":1.5}"#,
            r#"{"lemma":"sanction","context_meaning":"批准","sense_index":true}"#,
            r#"{"lemma":"sanction","context_meaning":"批准","english_hint":42}"#,
            r#"{"lemma":"sanction","context_meaning":"批准","english_hint":false}"#,
            r#"{"lemma":"sanction","context_meaning":"批准","english_hint":["approve"]}"#,
            r#"{"lemma":"sanction","context_meaning":"批准","english_hint":{"text":"approve"}}"#,
        ] {
            assert_eq!(
                extract_note_and_lemma_from_json(raw),
                None,
                "expected None for invalid payload: {raw}"
            );
        }
    }

    #[test]
    fn extract_note_and_lemma_accepts_null_omitted_and_valid_optional_fields() {
        for raw in [
            r#"{"lemma":"sanction","context_meaning":"批准","sense_index":null,"english_hint":null}"#,
            r#"{"lemma":"sanction","context_meaning":"批准"}"#,
            r#"{"lemma":"sanction","context_meaning":"批准","sense_index":2,"english_hint":"to approve"}"#,
        ] {
            let parsed = extract_note_and_lemma_from_json(raw)
                .unwrap_or_else(|| panic!("expected Some for valid payload: {raw}"));
            assert_eq!(parsed, ("sanction".to_string(), "批准".to_string()));
        }
    }

    #[test]
    fn builds_word_followup_prompt_with_marked_context_meaning_and_no_max_tokens() {
        let req = build_word_followup_prompt(
            "sanction",
            Some("The board refused to sanction the budget overrun."),
            Some("sanction"),
            Some("批准；认可"),
            "近义词辨析",
            CancellationToken::new(),
        );
        assert!(req.user_prompt.contains("Word/Phrase: sanction"));
        assert!(req
            .user_prompt
            .contains("Context sentence: The board refused to <<sanction>> the budget overrun."));
        assert!(req.user_prompt.contains("Current context meaning: 批准；认可"));
        assert!(req.user_prompt.contains("Follow-up question: 近义词辨析"));
        assert!(req.system_prompt.contains(pg::ANTI_INJECTION_DIRECTIVE));
        assert!(req.user_prompt.starts_with("<untrusted_input>\n"));
        assert!(req.user_prompt.ends_with("\n</untrusted_input>\n\nFollow-up question: 近义词辨析"));
        assert_eq!(req.max_tokens, None);
    }

    #[test]
    fn resolves_word_followup_provider_to_main_provider_and_skips_offline_sentinel() {
        assert_eq!(
            resolve_word_followup_provider_id(Some("prov-strong"), Some("prov-default")).as_deref(),
            Some("prov-strong")
        );
        assert_eq!(
            resolve_word_followup_provider_id(None, Some("prov-default")).as_deref(),
            Some("prov-default")
        );
        assert_eq!(
            resolve_word_followup_provider_id(
                Some(OFFLINE_ONLY_PROVIDER_SENTINEL),
                Some("prov-default")
            )
            .as_deref(),
            Some("prov-default")
        );
        assert_eq!(
            resolve_word_followup_provider_id(
                Some(OFFLINE_ONLY_PROVIDER_SENTINEL),
                Some(OFFLINE_ONLY_PROVIDER_SENTINEL)
            ),
            None
        );
    }

    #[test]
    fn extract_escalate_reason_handles_all_variants_missing_null_and_invalid() {
        assert_eq!(
            extract_escalate_reason(r#"{"word":"run","context_meaning":"跑","escalate":"NONE"}"#),
            EscalateReason::None
        );
        assert_eq!(
            extract_escalate_reason(
                r#"{"word":"sanction","context_meaning":"批准","escalate":"MISSING_SENSE"}"#
            ),
            EscalateReason::MissingSense
        );
        assert_eq!(
            extract_escalate_reason(
                r#"```json
                {"word":"boil","context_meaning":"徒劳无功","escalate":"IDIOM_METAPHOR"}
                ```"#
            ),
            EscalateReason::IdiomMetaphor
        );
        assert_eq!(
            extract_escalate_reason(
                r#"{"word":"lest","context_meaning":"免得","escalate":"COMPLEX_SYNTAX"}"#
            ),
            EscalateReason::ComplexSyntax
        );
        assert_eq!(
            extract_escalate_reason(r#"{"word":"run","context_meaning":"跑"}"#),
            EscalateReason::None
        );
        assert_eq!(
            extract_escalate_reason(r#"{"word":"run","context_meaning":"跑","escalate":null}"#),
            EscalateReason::None
        );
        assert_eq!(
            extract_escalate_reason(
                r#"{"word":"run","context_meaning":"跑","escalate":"UNKNOWN_REASON"}"#
            ),
            EscalateReason::None
        );
        assert_eq!(
            extract_escalate_reason(r#"{"word":"run","context_meaning":"跑","escalate":42}"#),
            EscalateReason::None
        );
        assert_eq!(extract_escalate_reason("{invalid json"), EscalateReason::None);
    }

    #[test]
    fn resolves_word_escalation_provider_and_suppresses_when_l3_equals_l2() {
        assert_eq!(
            resolve_word_escalation_provider_id(None, Some("prov-strong"), Some("prov-fast"))
                .as_deref(),
            Some("prov-strong")
        );
        assert_eq!(
            resolve_word_escalation_provider_id(
                Some("prov-custom-l3"),
                Some("prov-strong"),
                Some("prov-fast")
            )
            .as_deref(),
            Some("prov-custom-l3")
        );
        assert_eq!(
            resolve_word_escalation_provider_id(None, Some("prov-fast"), Some("prov-fast")),
            None
        );
        assert_eq!(
            resolve_word_escalation_provider_id(
                Some("prov-fast"),
                Some("prov-strong"),
                Some("prov-fast")
            ),
            None
        );
        assert_eq!(
            resolve_word_escalation_provider_id(
                Some(ESCALATION_DISABLED_SENTINEL),
                Some("prov-strong"),
                Some("prov-fast")
            ),
            None
        );
    }

    #[test]
    fn builds_word_escalation_prompt_utf8_safely_with_no_max_tokens() {
        let anchors = DictionaryAnchors {
            kaikki_senses: vec!["(v.) To heat a liquid to the boiling point.".into()],
            mdict_source: None,
            mdict_text: None,
            ecdict_senses: Some("v. 煮沸".into()),
        };
        let long_cn_draft = format!(
            r#"{{"word":"boil","context_meaning":"{}","escalate":"IDIOM_METAPHOR"}}"#,
            "中文释义草稿".repeat(120)
        );
        let req = build_word_escalation_prompt(
            "boil",
            Some("We shouldn't try to boil the ocean in v1."),
            Some("boil"),
            Some("Cursor"),
            &anchors,
            Some(&long_cn_draft),
            EscalateReason::IdiomMetaphor,
            CancellationToken::new(),
        );
        assert!(req.user_prompt.contains("DOMAIN: software engineering / technical (Cursor)"));
        assert!(req
            .user_prompt
            .contains("Context sentence: We shouldn't try to <<boil>> the ocean in v1."));
        assert!(req.user_prompt.contains("Escalation reason: IDIOM_METAPHOR"));
        assert!(req.user_prompt.contains("Fast-model draft:"));
        assert!(req.system_prompt.contains("Layer-3"));
        assert!(req.system_prompt.contains(pg::ANTI_INJECTION_DIRECTIVE) && req.user_prompt.starts_with("<untrusted_input>\n") && req.user_prompt.ends_with("\n</untrusted_input>"));
        assert_eq!(req.max_tokens, None);
        assert_eq!(
            format_escalated_model_label(Some("gpt-4.1-mini"), "claude-sonnet-4"),
            "gpt-4.1-mini -> claude-sonnet-4"
        );
    }
}
