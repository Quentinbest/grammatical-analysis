use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::GlobalShortcutExt;

use crate::dict::DictStatus;
use crate::domain::types::ProviderConfig;
use crate::os::floating_window::{show_floating_window_near_cursor, Point, DEFAULT_WINDOW_MARGIN};
use crate::os::hotkey::{emit_selection_captured, HotkeySpec, SelectionCapturedPayload};
use crate::os::ocr::{
    capture_interactive_ocr, preflight_screen_recording_permission,
    request_screen_recording_permission, OcrCaptureOutcome, DEFAULT_OCR_HOTKEY, PREF_OCR_HOTKEY,
};
use crate::os::selection_monitor::SelectionAssistantState;
use crate::os::tts::{speak_offline, stop_speaking as native_stop_speaking, TtsAccent};

use crate::storage::SecretStore;

use super::state::{resolve_api_key, AppState};

const LOCAL_SERVICE_PROBE_TIMEOUT: Duration = Duration::from_millis(120);

fn parse_host_port(base_url: &str) -> Option<(String, u16)> {
    let trimmed = base_url.trim();
    let (scheme, rest) = trimmed.split_once("://")?;
    let default_port: u16 = if scheme.eq_ignore_ascii_case("https") {
        443
    } else if scheme.eq_ignore_ascii_case("http") {
        80
    } else {
        return None;
    };
    let authority = rest.split(['/', '?', '#']).next()?.trim();
    let authority = authority.rsplit('@').next()?;
    if authority.starts_with('[') {
        let end = authority.find(']')?;
        let host = &authority[1..end];
        let after = &authority[end + 1..];
        let port = if let Some(p) = after.strip_prefix(':') {
            p.parse::<u16>().ok()?
        } else {
            default_port
        };
        return Some((host.to_string(), port));
    }
    if let Some((host, port_str)) = authority.rsplit_once(':') {
        let port = port_str.parse::<u16>().ok()?;
        Some((host.to_string(), port))
    } else {
        Some((authority.to_string(), default_port))
    }
}

fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1"
}

fn is_local_service_reachable(base_url: &str, timeout: Duration) -> bool {
    let Some((host, port)) = parse_host_port(base_url) else {
        return false;
    };
    if !is_loopback_host(&host) {
        return true;
    }
    let Ok(addrs) = (host.as_str(), port).to_socket_addrs() else {
        return false;
    };
    for addr in addrs {
        if TcpStream::connect_timeout(&addr, timeout).is_ok() {
            return true;
        }
    }
    false
}

fn is_provider_ready(provider: &ProviderConfig, secrets: &dyn SecretStore) -> bool {
    match provider {
        ProviderConfig::Ollama { base_url, .. } => {
            is_local_service_reachable(base_url, LOCAL_SERVICE_PROBE_TIMEOUT)
        }
        ProviderConfig::OpenaiCompatible {
            base_url,
            api_key_ref,
            ..
        } => {
            if api_key_ref.trim().eq_ignore_ascii_case("none") || api_key_ref.trim().is_empty() {
                is_local_service_reachable(base_url, LOCAL_SERVICE_PROBE_TIMEOUT)
            } else {
                resolve_api_key(secrets, provider).ok().flatten().is_some()
            }
        }
        ProviderConfig::Anthropic { .. } => {
            resolve_api_key(secrets, provider).ok().flatten().is_some()
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingReadinessStatus {
    pub accessibility_trusted: bool,
    pub screen_recording_granted: bool,
    pub has_ready_provider: bool,
    pub dictionary_ready: bool,
    pub ocr_hotkey: String,
    pub recovery_notice: Option<String>,
}

#[tauri::command]
pub fn get_onboarding_readiness(
    state: State<'_, AppState>,
    assistant: State<'_, Arc<SelectionAssistantState>>,
) -> OnboardingReadinessStatus {
    let status = assistant.status();
    let providers = state.storage.list_providers().unwrap_or_default();
    let has_ready_provider = providers
        .iter()
        .any(|p| is_provider_ready(p, state.secrets.as_ref()));

    let ecdict_ready = matches!(state.dict.status(), DictStatus::Ready { .. });
    let kaikki_ready = matches!(state.kaikki.status(), DictStatus::Ready { .. });
    let mdict_ready = state
        .storage
        .list_imported_dictionaries()
        .map(|v| v.iter().any(|d| d.enabled))
        .unwrap_or(false);

    let ocr_hotkey = state
        .storage
        .get_preference(PREF_OCR_HOTKEY)
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_OCR_HOTKEY.to_string());

    OnboardingReadinessStatus {
        accessibility_trusted: status.accessibility_trusted,
        screen_recording_granted: preflight_screen_recording_permission(),
        has_ready_provider,
        dictionary_ready: ecdict_ready || kaikki_ready || mdict_ready,
        ocr_hotkey,
        recovery_notice: state.storage.recovery_notice(),
    }
}

#[tauri::command]
pub fn get_screen_recording_permission() -> bool {
    preflight_screen_recording_permission()
}

#[tauri::command]
pub fn request_screen_recording_permission_cmd() -> bool {
    request_screen_recording_permission()
}

#[tauri::command]
pub fn set_ocr_hotkey(
    shortcut: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let trimmed = shortcut.trim();
    if trimmed.is_empty() {
        return Err("OCR shortcut cannot be empty".into());
    }
    HotkeySpec::parse(trimmed).map_err(|err| format!("unsupported OCR shortcut {trimmed}: {err}"))?;
    let previous = state
        .storage
        .get_preference(PREF_OCR_HOTKEY)
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_OCR_HOTKEY.to_string());

    if previous != trimmed {
        let _ = app.global_shortcut().unregister(previous.as_str());
        if let Err(err) = app.global_shortcut().register(trimmed) {
            let _ = app.global_shortcut().register(previous.as_str());
            return Err(format!("shortcut {trimmed} conflict or registration failed: {err}"));
        }
    }
    state
        .storage
        .set_preference(PREF_OCR_HOTKEY, trimmed)
        .map_err(|e| e.to_string())?;
    let _ = app.emit(
        "preferences://updated",
        serde_json::json!({ "key": PREF_OCR_HOTKEY, "value": trimmed }),
    );
    Ok(trimmed.to_string())
}

#[tauri::command]
pub async fn trigger_ocr_capture(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<OcrCaptureOutcome, String> {
    let configured_hotkey = state
        .storage
        .get_preference(PREF_OCR_HOTKEY)
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_OCR_HOTKEY.to_string());
    let outcome = tokio::task::spawn_blocking(capture_interactive_ocr)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;

    if let OcrCaptureOutcome::Recognized {
        ref text,
        latency_ms,
    } = outcome
    {
        let cursor = app
            .get_webview_window("main")
            .and_then(|w| w.cursor_position().ok())
            .map(|pos| Point {
                x: pos.x.round() as i32,
                y: pos.y.round() as i32,
            })
            .unwrap_or(Point { x: 240, y: 180 });
        let payload = SelectionCapturedPayload {
            text: text.clone(),
            cursor,
            hotkey: configured_hotkey,
            latency_ms,
        };
        if let Err(err) = emit_selection_captured(&app, &payload) {
            tracing::warn!(error = %err, "failed to emit selection://captured after OCR");
        }
        let main_app = app.clone();
        let started = Instant::now();
        let _ = app.run_on_main_thread(move || {
            if let Some(win) = main_app.get_webview_window("main") {
                let _ = show_floating_window_near_cursor(
                    &win,
                    cursor,
                    DEFAULT_WINDOW_MARGIN,
                    started,
                );
            }
        });
    }

    Ok(outcome)
}

#[tauri::command]
pub fn speak_text(
    text: String,
    accent: Option<String>,
    rate: Option<f32>,
) -> Result<(), String> {
    let parsed_accent = TtsAccent::parse(accent.as_deref());
    speak_offline(&text, parsed_accent, rate)
}

#[tauri::command]
pub fn stop_speaking() -> Result<(), String> {
    native_stop_speaking()
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;
    use crate::storage::InMemorySecretStore;

    #[test]
    fn provider_readiness_requires_reachable_local_service_for_seeded_presets() {
        let secrets = InMemorySecretStore::new();

        // Bind then drop an ephemeral port to obtain an unused localhost port.
        let closed_port = {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
            listener.local_addr().unwrap().port()
        };

        let offline_ollama = ProviderConfig::Ollama {
            id: "ollama".into(),
            name: "Ollama".into(),
            base_url: format!("http://127.0.0.1:{closed_port}"),
            model: "qwen2.5:14b".into(),
        };
        let offline_lmstudio = ProviderConfig::OpenaiCompatible {
            id: "lmstudio".into(),
            name: "LM Studio".into(),
            base_url: format!("http://127.0.0.1:{closed_port}/v1"),
            api_key_ref: "none".into(),
            model: "local-model".into(),
        };
        assert!(
            !is_provider_ready(&offline_ollama, &secrets),
            "offline seeded Ollama must not report ready"
        );
        assert!(
            !is_provider_ready(&offline_lmstudio, &secrets),
            "offline seeded keyless LM Studio must not report ready"
        );

        let live_listener = TcpListener::bind("127.0.0.1:0").expect("bind live listener");
        let live_port = live_listener.local_addr().unwrap().port();
        let live_ollama = ProviderConfig::Ollama {
            id: "ollama".into(),
            name: "Ollama".into(),
            base_url: format!("http://127.0.0.1:{live_port}"),
            model: "qwen2.5:14b".into(),
        };
        assert!(
            is_provider_ready(&live_ollama, &secrets),
            "reachable local Ollama must report ready"
        );

        let cloud_provider = ProviderConfig::OpenaiCompatible {
            id: "custom-cloud".into(),
            name: "Custom Cloud".into(),
            base_url: "https://api.example.com/v1".into(),
            api_key_ref: "custom-cloud-provider".into(),
            model: "gpt-4o".into(),
        };
        assert!(!is_provider_ready(&cloud_provider, &secrets));
        secrets.set("custom-cloud-provider", "sk-test-valid-key").unwrap();
        assert!(is_provider_ready(&cloud_provider, &secrets));
        drop(live_listener);
    }

    #[test]
    fn ocr_hotkey_validation_rejects_unmatched_punctuation_shortcuts() {
        assert!(HotkeySpec::parse("Alt+S").is_ok());
        assert!(HotkeySpec::parse("CommandOrControl+Shift+S").is_ok());
        assert!(HotkeySpec::parse("Alt+;").is_err());
    }
}
