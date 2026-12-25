use std::time::Duration;

use reqwest::Url;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::llm::provider::is_loopback_host;
use crate::storage::WordLookupEntry;

pub const DEFAULT_ANKICONNECT_URL: &str = "http://127.0.0.1:8765";
pub const DEFAULT_ANKICONNECT_DECK: &str = "Default";
pub const DEFAULT_ANKICONNECT_MODEL: &str = "Basic";

const ANKICONNECT_VERSION: u32 = 6;
const ANKICONNECT_TIMEOUT: Duration = Duration::from_secs(5);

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

fn format_back_field(entry: &WordLookupEntry) -> String {
    let mut parts = Vec::new();
    let note = entry.context_note.trim();
    if !note.is_empty() {
        parts.push(escape_html(note));
    }
    let lemma = entry.lemma.trim();
    if !lemma.is_empty() && !lemma.eq_ignore_ascii_case(entry.word.trim()) {
        parts.push(format!("Lemma: {}", escape_html(lemma)));
    }
    if let Some(sentence) = entry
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
    fields: std::collections::HashMap<String, AnkiNoteField>,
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

pub async fn sync_words_to_ankiconnect(
    _client: &reqwest::Client,
    config: &AnkiConnectConfig,
    entries: &[WordLookupEntry],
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
    };
    let mut notes_to_add = Vec::new();

    for entry in entries {
        let front_raw = entry.word.trim();
        if front_raw.is_empty() {
            summary.skipped += 1;
            continue;
        }
        let front_html = escape_html(front_raw);
        let back_html = format_back_field(entry);
        let query = format!(
            "deck:\"{}\" \"{}:{}\"",
            escape_anki_query(deck),
            escape_anki_query(&front_field),
            escape_anki_query(front_raw)
        );
        let candidate_ids: Vec<i64> =
            invoke_anki(&client, &url, "findNotes", json!({ "query": query })).await?;
        let exact_match_id = if candidate_ids.is_empty() {
            None
        } else {
            let infos: Vec<AnkiNoteInfo> = invoke_anki(
                &client,
                &url,
                "notesInfo",
                json!({ "notes": candidate_ids }),
            )
            .await?;
            infos.into_iter().find_map(|info| {
                let val = info.fields.get(&front_field)?.value.trim();
                (val == front_html || val == front_raw).then_some(info.note_id)
            })
        };

        if let Some(note_id) = exact_match_id {
            let mut fields_map = serde_json::Map::new();
            fields_map.insert(front_field.clone(), json!(front_html));
            fields_map.insert(back_field.clone(), json!(back_html));
            invoke_anki_unit(
                &client,
                &url,
                "updateNoteFields",
                json!({
                    "note": {
                        "id": note_id,
                        "fields": fields_map
                    }
                }),
            )
            .await?;
            summary.updated += 1;
        } else {
            let mut fields_map = serde_json::Map::new();
            fields_map.insert(front_field.clone(), json!(front_html));
            fields_map.insert(back_field.clone(), json!(back_html));
            notes_to_add.push(json!({
                "deckName": deck,
                "modelName": model,
                "fields": fields_map,
                "options": {
                    "allowDuplicate": false
                },
                "tags": ["grammatical-analysis"]
            }));
        }
    }

    if !notes_to_add.is_empty() {
        let added_ids: Vec<Option<i64>> =
            invoke_anki(&client, &url, "addNotes", json!({ "notes": notes_to_add })).await?;
        let mut rejected = 0usize;
        for id in added_ids {
            if id.is_some() {
                summary.added += 1;
            } else {
                rejected += 1;
            }
        }
        if rejected > 0 {
            return Err(format!(
                "AnkiConnect rejected {rejected} note(s) while adding to deck '{deck}' with model '{model}'"
            ));
        }
    }

    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_anki_server(
        handler: impl Fn(serde_json::Value) -> serde_json::Value + Send + Sync + 'static,
    ) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        let handler = std::sync::Arc::new(handler);

        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let handler = std::sync::Arc::clone(&handler);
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
        assert!(validate_ankiconnect_url("http://127.0.0.2:8765").is_ok());
        assert!(validate_ankiconnect_url("http://localhost:8765").is_ok());
        assert!(validate_ankiconnect_url("http://localhost.:8765").is_ok());
        assert!(validate_ankiconnect_url("http://[::1]:8765").is_ok());
        assert!(validate_ankiconnect_url("http://[::ffff:127.0.0.1]:8765").is_ok());
        assert!(validate_ankiconnect_url("http://anki.localhost:8765").is_ok());

        assert!(validate_ankiconnect_url("").is_err());
        assert!(validate_ankiconnect_url("http://.localhost:8765").is_err());
        assert!(validate_ankiconnect_url("http://localhost..:8765").is_err());
        assert!(validate_ankiconnect_url("https://127.0.0.1:8765").is_err());
        assert!(validate_ankiconnect_url("http://example.com:8765").is_err());
        assert!(validate_ankiconnect_url("http://192.168.1.10:8765").is_err());
        assert!(validate_ankiconnect_url("file:///etc/passwd").is_err());
    }

    #[tokio::test]
    async fn check_status_and_sync_words_against_mock_ankiconnect() {
        let url = spawn_mock_anki_server(|req| {
            let action = req.get("action").and_then(|v| v.as_str()).unwrap_or("");
            match action {
                "version" => json!({ "result": 6, "error": null }),
                "deckNames" => json!({ "result": ["Default", "English"], "error": null }),
                "modelNames" => json!({ "result": ["Basic", "Cloze"], "error": null }),
                "modelFieldNames" => {
                    let m = req.pointer("/params/modelName").and_then(|v| v.as_str()).unwrap_or("");
                    if m == "Basic" {
                        json!({ "result": ["Front", "Back"], "error": null })
                    } else {
                        json!({ "result": ["Text"], "error": null })
                    }
                }
                "findNotes" => {
                    let q = req
                        .pointer("/params/query")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    if q.contains("sanction") {
                        json!({ "result": [1001, 1002], "error": null })
                    } else {
                        json!({ "result": [], "error": null })
                    }
                }
                "notesInfo" => json!({
                    "result": [
                        { "noteId": 1002, "fields": { "Front": { "value": "sanctioned" } } },
                        { "noteId": 1001, "fields": { "Front": { "value": "sanction" } } }
                    ],
                    "error": null
                }),
                "updateNoteFields" => json!({ "result": null, "error": null }),
                "addNotes" => {
                    let notes = req.pointer("/params/notes").and_then(|v| v.as_array());
                    if let Some(arr) = notes {
                        for n in arr {
                            let front = n.pointer("/fields/Front").and_then(|v| v.as_str()).unwrap_or("");
                            assert!(!front.contains('<'), "Front field must be HTML-escaped, got: {front}");
                        }
                        let ids: Vec<i64> = (0..arr.len()).map(|i| 2000 + i as i64).collect();
                        json!({ "result": ids, "error": null })
                    } else {
                        json!({ "result": [], "error": null })
                    }
                }
                _ => json!({ "result": null, "error": format!("unknown action {action}") }),
            }
        })
        .await;

        let client = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("http client");
        let cfg = AnkiConnectConfig {
            url,
            deck: "English".into(),
            model: "Basic".into(),
        };

        let status = check_ankiconnect_status(&client, &cfg).await;
        assert!(status.connected, "status error: {:?}", status.error);
        assert_eq!(status.version, Some(6));
        assert_eq!(status.decks, vec!["Default", "English"]);
        assert_eq!(status.models, vec!["Basic", "Cloze"]);
        assert!(status.error.is_none());

        let entries = vec![
            WordLookupEntry {
                id: "wl-1".into(),
                word: "sanction".into(),
                word_lower: "sanction".into(),
                lemma: "sanction".into(),
                context_note: "批准".into(),
                source_sentence: Some("The board refused to sanction it.".into()),
                source_app: "Safari".into(),
                lookup_count: 3,
                first_looked_up_at: 1000,
                last_looked_up_at: 2000,
            },
            WordLookupEntry {
                id: "wl-2".into(),
                word: "<ephemeral>".into(),
                word_lower: "<ephemeral>".into(),
                lemma: "ephemeral".into(),
                context_note: "短暂的".into(),
                source_sentence: Some("Fame is ephemeral.".into()),
                source_app: "Chrome".into(),
                lookup_count: 2,
                first_looked_up_at: 1000,
                last_looked_up_at: 2000,
            },
        ];

        let summary = sync_words_to_ankiconnect(&client, &cfg, &entries)
            .await
            .expect("sync succeeds");
        assert_eq!(
            summary,
            AnkiSyncSummary {
                added: 1,
                updated: 1,
                skipped: 0,
            }
        );

        let cloze_cfg = AnkiConnectConfig {
            url: cfg.url.clone(),
            deck: "English".into(),
            model: "Cloze".into(),
        };
        let err = sync_words_to_ankiconnect(&client, &cloze_cfg, &entries)
            .await
            .expect_err("single-field model must return explicit error");
        assert!(err.contains("at least 2 fields"));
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
