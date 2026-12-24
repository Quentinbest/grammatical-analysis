use std::sync::Arc;
use std::time::Instant;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::GlobalShortcutExt;

use crate::dict::DictStatus;
use crate::domain::types::ProviderConfig;
use crate::os::floating_window::{show_floating_window_near_cursor, Point, DEFAULT_WINDOW_MARGIN};
use crate::os::hotkey::{emit_selection_captured, SelectionCapturedPayload};
use crate::os::ocr::{
    capture_interactive_ocr, preflight_screen_recording_permission,
    request_screen_recording_permission, OcrCaptureOutcome, DEFAULT_OCR_HOTKEY, PREF_OCR_HOTKEY,
};
use crate::os::selection_monitor::SelectionAssistantState;
use crate::os::tts::{speak_offline, stop_speaking as native_stop_speaking, TtsAccent};

use super::state::{resolve_api_key, AppState};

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
    let has_ready_provider = providers.iter().any(|p| match p {
        ProviderConfig::Ollama { .. } => true,
        ProviderConfig::OpenaiCompatible { api_key_ref, .. } => {
            api_key_ref.trim().eq_ignore_ascii_case("none")
                || api_key_ref.trim().is_empty()
                || resolve_api_key(state.secrets.as_ref(), p)
                    .ok()
                    .flatten()
                    .is_some()
        }
        ProviderConfig::Anthropic { .. } => resolve_api_key(state.secrets.as_ref(), p)
            .ok()
            .flatten()
            .is_some(),
    });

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
