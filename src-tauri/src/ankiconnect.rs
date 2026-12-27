use std::collections::HashMap;
use std::time::Duration;

use reqwest::Url;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::llm::provider::is_loopback_host;
use crate::storage::{WordLookupContextEntry, WordLookupEntry};

pub const DEFAULT_ANKICONNECT_URL: &str = "http://127.0.0.1:8765";
pub const DEFAULT_ANKICONNECT_DECK: &str = "Default";
pub const DEFAULT_ANKICONNECT_MODEL: &str = "Basic";
pub const ANKI_BLINDSPOT_MIN_COUNT: u64 = 3;
pub const MAX_ANKI_BACK_CONTEXTS: usize = 5;

const ANKICONNECT_VERSION: u32 = 6;
const ANKICONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const ANKI_NOTES_INFO_CHUNK_SIZE: usize = 250;

fn default_blindspot_min_count() -> u32 {
    ANKI_BLINDSPOT_MIN_COUNT as u32
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum AnkiSyncScope {
    All,
    Blindspot {
        #[serde(default = "default_blindspot_min_count", rename = "minCount")]
        min_count: u32,
    },
    Due,
    Words {
        words: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnkiWordSyncItem {
    pub entry: WordLookupEntry,
    pub contexts: Vec<WordLookupContextEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnkiConnectConfig {
    pub url: String,
    pub deck: String,
    pub model: String,
}

impl Default for AnkiConnectConfig {
    fn default() -> Self {
        Self {
            url: DEFAULT_ANKICONNECT_URL.to_string(),
            deck: DEFAULT_ANKICONNECT_DECK.to_string(),
            model: DEFAULT_ANKICONNECT_MODEL.to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnkiConnectStatus {
    pub connected: bool,
    pub version: Option<u32>,
    pub decks: Vec<String>,
    pub models: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnkiSyncSummary {
    pub added: usize,
    pub updated: usize,
    pub skipped: usize,
    #[serde(default)]
    pub failed: usize,
    #[serde(default)]
    pub errors: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct AnkiRpcResponse<T> {
    result: Option<T>,
    error: Option<String>,
}

pub fn validate_ankiconnect_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("AnkiConnect URL cannot be empty".into());
    }
    let parsed = Url::parse(trimmed).map_err(|e| format!("invalid AnkiConnect URL: {e}"))?;
    if parsed.scheme() != "http" {
        return Err("AnkiConnect URL must use http:// on loopback".into());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("AnkiConnect URL must not contain credentials".into());
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "AnkiConnect URL must include a host".to_string())?;
    if !is_loopback_host(host) {
        return Err(format!(
            "AnkiConnect URL must target a loopback host (localhost, 127.0.0.0/8, ::1), got: {host}"
        ));
    }
    Ok(trimmed.to_string())
}

fn build_no_redirect_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(ANKICONNECT_TIMEOUT)
        .build()
        .map_err(|e| format!("failed to build AnkiConnect HTTP client: {e}"))
}

async fn invoke_anki_opt<T: DeserializeOwned>(
    client: &reqwest::Client,
    url: &str,
    action: &str,
    params: serde_json::Value,
) -> Result<Option<T>, String> {
    let payload = json!({
        "action": action,
        "version": ANKICONNECT_VERSION,
        "params": params,
    });
    let resp = client
        .post(url)
        .timeout(ANKICONNECT_TIMEOUT)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("AnkiConnect request failed ({action}): {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "AnkiConnect HTTP {} for action {action}",
            resp.status()
        ));
    }
    let body: AnkiRpcResponse<T> = resp
        .json()
        .await
        .map_err(|e| format!("invalid AnkiConnect JSON ({action}): {e}"))?;
    if let Some(err) = body.error {
        return Err(format!("AnkiConnect error ({action}): {err}"));
    }
    Ok(body.result)
}

async fn invoke_anki<T: DeserializeOwned>(
    client: &reqwest::Client,
    url: &str,
    action: &str,
    params: serde_json::Value,
) -> Result<T, String> {
    invoke_anki_opt(client, url, action, params)
        .await?
        .ok_or_else(|| format!("AnkiConnect returned null result for {action}"))
}

async fn invoke_anki_unit(
    client: &reqwest::Client,
    url: &str,
    action: &str,
    params: serde_json::Value,
) -> Result<(), String> {
    let _ = invoke_anki_opt::<serde_json::Value>(client, url, action, params).await?;
    Ok(())
}

async fn add_tags_if_supported(
    client: &reqwest::Client,
    url: &str,
    note_ids: &[i64],
    tags: &str,
) -> Result<(), String> {
    if note_ids.is_empty() {
        return Ok(());
    }
    match invoke_anki_unit(
        client,
        url,
        "addTags",
        json!({ "notes": note_ids, "tags": tags }),
    )
    .await
    {
        Ok(()) => Ok(()),
        Err(err) if err.contains("unsupported action") => Ok(()),
        Err(err) => Err(err),
    }
}

fn escape_anki_query(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('*', "\\*")
        .replace('_', "\\_")
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn format_back_field_with_contexts(
    entry: &WordLookupEntry,
    contexts: &[WordLookupContextEntry],
) -> String {
    let mut parts = Vec::new();
    let note = entry.context_note.trim();
    if !note.is_empty() {
        parts.push(escape_html(note));
    }
    let lemma = entry.lemma.trim();
    if !lemma.is_empty() && !lemma.eq_ignore_ascii_case(entry.word.trim()) {
        parts.push(format!("Lemma: {}", escape_html(lemma)));
    }

    let valid_contexts: Vec<&WordLookupContextEntry> = contexts
        .iter()
        .filter(|ctx| !ctx.source_sentence.trim().is_empty())
        .take(MAX_ANKI_BACK_CONTEXTS)
        .collect();

    if !valid_contexts.is_empty() {
        for ctx in valid_contexts {
            let sent = escape_html(ctx.source_sentence.trim());
            let mut meta = Vec::new();
            let ctx_note = ctx.context_note.trim();
            if !ctx_note.is_empty() && ctx_note != note {
                meta.push(escape_html(ctx_note));
            }
            let app = ctx.source_app.trim();
            if !app.is_empty() {
                meta.push(escape_html(app));
            }
            if meta.is_empty() {
                parts.push(format!("• <em>{sent}</em>"));
            } else {
                parts.push(format!("• <em>{sent}</em> <small>({})</small>", meta.join(" · ")));
            }
        }
    } else if let Some(sentence) = entry
        .source_sentence
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        parts.push(format!("<em>{}</em>", escape_html(sentence)));
    }

    if parts.is_empty() {
        escape_html(entry.word.trim())
    } else {
        parts.join("<br>")
    }
}

pub async fn check_ankiconnect_status(
    _client: &reqwest::Client,
    config: &AnkiConnectConfig,
) -> AnkiConnectStatus {
    let url = match validate_ankiconnect_url(&config.url) {
        Ok(u) => u,
        Err(err) => {
            return AnkiConnectStatus {
                connected: false,
                version: None,
                decks: Vec::new(),
                models: Vec::new(),
                error: Some(err),
            };
        }
    };
    let client = match build_no_redirect_client() {
        Ok(c) => c,
        Err(err) => {
            return AnkiConnectStatus {
                connected: false,
                version: None,
                decks: Vec::new(),
                models: Vec::new(),
                error: Some(err),
            };
        }
    };

    let version: u32 = match invoke_anki(&client, &url, "version", json!({})).await {
        Ok(v) => v,
        Err(err) => {
            return AnkiConnectStatus {
                connected: false,
                version: None,
                decks: Vec::new(),
                models: Vec::new(),
                error: Some(err),
            };
        }
    };

    let decks = invoke_anki::<Vec<String>>(&client, &url, "deckNames", json!({}))
        .await
        .unwrap_or_default();
    let models = invoke_anki::<Vec<String>>(&client, &url, "modelNames", json!({}))
        .await
        .unwrap_or_default();

    AnkiConnectStatus {
        connected: true,
        version: Some(version),
        decks,
        models,
        error: None,
    }
}

#[derive(Debug, Deserialize)]
struct AnkiNoteField {
    value: String,
}

#[derive(Debug, Deserialize)]
struct AnkiNoteInfo {
    #[serde(rename = "noteId")]
    note_id: i64,
    fields: HashMap<String, AnkiNoteField>,
}

async fn resolve_model_front_back_fields(
    client: &reqwest::Client,
    url: &str,
    model: &str,
) -> Result<(String, String), String> {
    let fields: Vec<String> = match invoke_anki_opt::<Vec<String>>(
        client,
        url,
        "modelFieldNames",
        json!({ "modelName": model }),
    )
    .await
    {
        Ok(Some(list)) if !list.is_empty() => list,
        Ok(_) => {
            return Err(format!(
                "AnkiConnect model '{model}' has no fields or does not exist"
            ));
        }
        Err(err) if err.contains("unsupported action") => {
            return Ok(("Front".to_string(), "Back".to_string()));
        }
        Err(err) => return Err(err),
    };
    if fields.len() < 2 {
        return Err(format!(
            "AnkiConnect model '{model}' requires at least 2 fields (Front/Back), found {}",
            fields.len()
        ));
    }
    Ok((fields[0].clone(), fields[1].clone()))
}

async fn discover_existing_notes(
    client: &reqwest::Client,
    url: &str,
    deck: &str,
    front_field: &str,
    valid_items: &[&AnkiWordSyncItem],
) -> Result<HashMap<String, i64>, String> {
    let query = if valid_items.len() == 1 {
        let front_raw = valid_items[0].entry.word.trim();
        format!(
            "deck:\"{}\" \"{}:{}\"",
            escape_anki_query(deck),
            escape_anki_query(front_field),
            escape_anki_query(front_raw)
        )
    } else {
        format!("deck:\"{}\"", escape_anki_query(deck))
    };

    let candidate_ids: Vec<i64> =
        invoke_anki(client, url, "findNotes", json!({ "query": query })).await?;
    let mut by_front = HashMap::new();
    if candidate_ids.is_empty() {
        return Ok(by_front);
    }

    for id_chunk in candidate_ids.chunks(ANKI_NOTES_INFO_CHUNK_SIZE) {
        let infos: Vec<AnkiNoteInfo> =
            invoke_anki(client, url, "notesInfo", json!({ "notes": id_chunk })).await?;
        for info in infos {
            if let Some(field) = info.fields.get(front_field) {
                let key = field.value.trim().to_string();
                if !key.is_empty() {
                    by_front.entry(key).or_insert(info.note_id);
                }
            }
        }
    }

    Ok(by_front)
}

pub async fn sync_word_items_to_ankiconnect(
    _client: &reqwest::Client,
    config: &AnkiConnectConfig,
    items: &[AnkiWordSyncItem],
) -> Result<AnkiSyncSummary, String> {
    let url = validate_ankiconnect_url(&config.url)?;
    let client = build_no_redirect_client()?;
    let deck = config.deck.trim();
    let model = config.model.trim();
    if deck.is_empty() {
        return Err("AnkiConnect deck name cannot be empty".into());
    }
    if model.is_empty() {
        return Err("AnkiConnect model name cannot be empty".into());
    }
    let (front_field, back_field) = resolve_model_front_back_fields(&client, &url, model).await?;

    let mut summary = AnkiSyncSummary {
        added: 0,
        updated: 0,
        skipped: 0,
        failed: 0,
        errors: Vec::new(),
    };
    let mut valid_items = Vec::with_capacity(items.len());
    for item in items {
        if item.entry.word.trim().is_empty() {
            summary.skipped += 1;
        } else {
            valid_items.push(item);
        }
    }
    if valid_items.is_empty() {
        return Ok(summary);
    }

    let existing_by_front =
        discover_existing_notes(&client, &url, deck, &front_field, &valid_items).await?;

    let mut notes_to_add = Vec::new();
    let mut added_word_labels = Vec::new();
    let mut updated_ids = Vec::new();
    let mut blindspot_update_ids = Vec::new();

    for item in valid_items {
        let front_raw = item.entry.word.trim();
        let front_html = escape_html(front_raw);
        let back_html = format_back_field_with_contexts(&item.entry, &item.contexts);
        let is_blindspot = item.entry.lookup_count >= ANKI_BLINDSPOT_MIN_COUNT;

        let exact_match_id = existing_by_front
            .get(&front_html)
            .or_else(|| existing_by_front.get(front_raw))
            .copied();

        let mut fields_map = serde_json::Map::new();
        fields_map.insert(front_field.clone(), json!(front_html));
        fields_map.insert(back_field.clone(), json!(back_html));

        if let Some(note_id) = exact_match_id {
            invoke_anki_unit(
                &client,
                &url,
                "updateNoteFields",
                json!({ "note": { "id": note_id, "fields": fields_map } }),
            )
            .await?;
            summary.updated += 1;
            updated_ids.push(note_id);
            if is_blindspot {
                blindspot_update_ids.push(note_id);
            }
        } else {
            let tags: Vec<&str> = if is_blindspot {
                vec!["grammatical-analysis", "blindspot"]
            } else {
                vec!["grammatical-analysis"]
            };
            notes_to_add.push(json!({
                "deckName": deck,
                "modelName": model,
                "fields": fields_map,
                "options": { "allowDuplicate": false },
                "tags": tags
            }));
            added_word_labels.push(front_raw.to_string());
        }
    }

    add_tags_if_supported(&client, &url, &updated_ids, "grammatical-analysis").await?;
    add_tags_if_supported(&client, &url, &blindspot_update_ids, "blindspot").await?;

    if !notes_to_add.is_empty() {
        let added_ids: Vec<Option<i64>> =
            invoke_anki(&client, &url, "addNotes", json!({ "notes": notes_to_add })).await?;
        for (idx, word_label) in added_word_labels.iter().enumerate() {
            match added_ids.get(idx).copied().flatten() {
                Some(_) => summary.added += 1,
                None => {
                    summary.failed += 1;
                    summary.errors.push(format!(
                        "AnkiConnect rejected note '{word_label}' in deck '{deck}'"
                    ));
                }
            }
        }
    }

    Ok(summary)
}

pub async fn sync_words_to_ankiconnect(
    client: &reqwest::Client,
    config: &AnkiConnectConfig,
    entries: &[WordLookupEntry],
) -> Result<AnkiSyncSummary, String> {
    let items: Vec<AnkiWordSyncItem> = entries
        .iter()
        .cloned()
        .map(|entry| AnkiWordSyncItem {
            entry,
            contexts: Vec::new(),
        })
        .collect();
    sync_word_items_to_ankiconnect(client, config, &items).await
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn sample_entry(word: &str, count: u64) -> WordLookupEntry {
        WordLookupEntry {
            id: format!("wl-{word}"),
            word: word.into(),
            word_lower: word.to_ascii_lowercase(),
            lemma: word.to_ascii_lowercase(),
            context_note: "批准".into(),
            source_sentence: Some(format!("Fallback sentence for {word}.")),
            source_app: "Safari".into(),
            lookup_count: count,
            first_looked_up_at: 1000,
            last_looked_up_at: 2000,
        }
    }

    async fn spawn_mock_anki_server(
        handler: impl Fn(serde_json::Value) -> serde_json::Value + Send + Sync + 'static,
    ) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        let handler = Arc::new(handler);

        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let handler = Arc::clone(&handler);
                tokio::spawn(async move {
                    let mut raw = Vec::new();
                    let mut chunk = [0u8; 4096];
                    let header_end = loop {
                        let n = socket.read(&mut chunk).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        raw.extend_from_slice(&chunk[..n]);
                        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                            break pos + 4;
                        }
                    };
                    let headers = String::from_utf8_lossy(&raw[..header_end]);
                    let content_length: usize = headers
                        .lines()
                        .find_map(|line| {
                            let (k, v) = line.split_once(':')?;
                            if k.trim().eq_ignore_ascii_case("content-length") {
                                v.trim().parse().ok()
                            } else {
                                None
                            }
                        })
                        .unwrap_or(0);
                    while raw.len() < header_end + content_length {
                        let n = socket.read(&mut chunk).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        raw.extend_from_slice(&chunk[..n]);
                    }
                    let body = &raw[header_end..raw.len().min(header_end + content_length)];
                    let parsed: serde_json::Value =
                        serde_json::from_slice(body).unwrap_or_else(|_| json!({}));
                    let resp_json = handler(parsed).to_string();
                    let http = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        resp_json.len(),
                        resp_json
                    );
                    let _ = socket.write_all(http.as_bytes()).await;
                });
            }
        });

        format!("http://{addr}")
    }

    #[test]
    fn validate_ankiconnect_url_enforces_http_loopback_only() {
        assert!(validate_ankiconnect_url("http://127.0.0.1:8765").is_ok());
        assert!(validate_ankiconnect_url("http://localhost:8765").is_ok());
        assert!(validate_ankiconnect_url("http://[::1]:8765").is_ok());
        assert!(validate_ankiconnect_url("").is_err());
        assert!(validate_ankiconnect_url("https://127.0.0.1:8765").is_err());
        assert!(validate_ankiconnect_url("http://example.com:8765").is_err());
    }

    #[test]
    fn format_back_field_with_contexts_escapes_html_and_caps_at_five() {
        let mut entry = sample_entry("sanction", 4);
        entry.context_note = "批准 & <认可>".into();
        let contexts: Vec<WordLookupContextEntry> = (0..7)
            .map(|i| WordLookupContextEntry {
                id: format!("c-{i}"),
                word_lower: "sanction".into(),
                context_hash: format!("h-{i}"),
                source_sentence: format!("R&D <hit> sentence #{i}."),
                context_note: if i == 0 { "制裁".into() } else { "批准 & <认可>".into() },
                source_app: "Safari".into(),
                seen_count: 1,
                first_seen_at: 1000,
                last_seen_at: 2000 - i as i64,
            })
            .collect();

        let html = format_back_field_with_contexts(&entry, &contexts);
        assert!(html.contains("批准 &amp; &lt;认可&gt;"));
        assert!(html.contains("R&amp;D &lt;hit&gt; sentence #0."));
        assert!(html.contains("R&amp;D &lt;hit&gt; sentence #4."));
        assert!(!html.contains("sentence #5"));
        assert!(!html.contains("<hit>"));

        let fallback = format_back_field_with_contexts(&entry, &[]);
        assert!(fallback.contains("<em>Fallback sentence for sanction.</em>"));
    }

    #[tokio::test]
    async fn batched_sync_updates_tags_reports_partial_failures_and_limits_rpcs() {
        let rpc_count = Arc::new(AtomicUsize::new(0));
        let tag_calls = Arc::new(Mutex::new(Vec::<(Vec<i64>, String)>::new()));
        let rpc_ref = Arc::clone(&rpc_count);
        let tags_ref = Arc::clone(&tag_calls);

        let url = spawn_mock_anki_server(move |req| {
            rpc_ref.fetch_add(1, Ordering::SeqCst);
            let action = req.get("action").and_then(|v| v.as_str()).unwrap_or("");
            match action {
                "modelFieldNames" => json!({ "result": ["Front", "Back"], "error": null }),
                "findNotes" => json!({ "result": [1001], "error": null }),
                "notesInfo" => json!({
                    "result": [{ "noteId": 1001, "fields": { "Front": { "value": "sanction" } } }],
                    "error": null
                }),
                "updateNoteFields" => json!({ "result": null, "error": null }),
                "addTags" => {
                    let ids = req.pointer("/params/notes").and_then(|v| v.as_array())
                        .map(|a| a.iter().filter_map(|x| x.as_i64()).collect()).unwrap_or_default();
                    let tags = req.pointer("/params/tags").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    tags_ref.lock().unwrap().push((ids, tags));
                    json!({ "result": null, "error": null })
                }
                "addNotes" => {
                    let notes = req.pointer("/params/notes").and_then(|v| v.as_array()).unwrap();
                    let ids: Vec<Option<i64>> = notes.iter().enumerate()
                        .map(|(i, _)| if i == 0 { None } else { Some(2000 + i as i64) })
                        .collect();
                    json!({ "result": ids, "error": null })
                }
                _ => json!({ "result": null, "error": "unsupported action" }),
            }
        })
        .await;

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let cfg = AnkiConnectConfig { url, deck: "English".into(), model: "Basic".into() };
        let items: Vec<AnkiWordSyncItem> = (0..50)
            .map(|i| {
                let label = if i == 0 { "sanction".to_string() } else { format!("w{i}") };
                AnkiWordSyncItem {
                    entry: sample_entry(&label, if i == 0 { 4 } else { 1 }),
                    contexts: Vec::new(),
                }
            })
            .collect();

        let summary = sync_word_items_to_ankiconnect(&client, &cfg, &items).await.expect("sync ok");
        assert_eq!(summary.updated, 1);
        assert_eq!(summary.added, 48);
        assert_eq!(summary.failed, 1);
        assert_eq!(summary.errors.len(), 1);
        assert_eq!(
            *tag_calls.lock().unwrap(),
            vec![
                (vec![1001], "grammatical-analysis".to_string()),
                (vec![1001], "blindspot".to_string()),
            ]
        );
        // 1 modelFieldNames + 1 findNotes + 1 notesInfo + 1 updateNoteFields + 2 addTags + 1 addNotes = 7
        assert!(rpc_count.load(Ordering::SeqCst) <= 7);
    }

    #[tokio::test]
    async fn sync_ignores_unsupported_action_on_add_tags_and_batches_50_new_words_under_5_rpcs() {
        let rpc_count = Arc::new(AtomicUsize::new(0));
        let rpc_ref = Arc::clone(&rpc_count);
        let url = spawn_mock_anki_server(move |req| {
            rpc_ref.fetch_add(1, Ordering::SeqCst);
            let action = req.get("action").and_then(|v| v.as_str()).unwrap_or("");
            match action {
                "modelFieldNames" => json!({ "result": ["Front", "Back"], "error": null }),
                "findNotes" => json!({ "result": [], "error": null }),
                "addNotes" => {
                    let len = req.pointer("/params/notes").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
                    let ids: Vec<i64> = (0..len).map(|i| 3000 + i as i64).collect();
                    json!({ "result": ids, "error": null })
                }
                _ => json!({ "result": null, "error": "unsupported action" }),
            }
        })
        .await;

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let cfg = AnkiConnectConfig { url, deck: "English".into(), model: "Basic".into() };
        let entries: Vec<WordLookupEntry> = (0..50).map(|i| sample_entry(&format!("new{i}"), 1)).collect();
        let summary = sync_words_to_ankiconnect(&client, &cfg, &entries).await.expect("sync ok");
        assert_eq!(summary.added, 50);
        assert_eq!(summary.failed, 0);
        assert!(rpc_count.load(Ordering::SeqCst) <= 5, "50-word new sync must use <= 5 RPCs");
    }

    #[tokio::test]
    async fn ankiconnect_client_never_follows_http_redirects() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                let mut buf = [0u8; 1024];
                let _ = socket.read(&mut buf).await;
                let resp = "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://example.com/steal\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        });
        let client = reqwest::Client::new();
        let cfg = AnkiConnectConfig {
            url: format!("http://{addr}"),
            deck: "English".into(),
            model: "Basic".into(),
        };
        let status = check_ankiconnect_status(&client, &cfg).await;
        assert!(!status.connected);
        assert!(status.error.as_deref().unwrap_or("").contains("307"));
    }
}
