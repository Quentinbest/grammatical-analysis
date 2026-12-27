use std::sync::Arc;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager, State};

use crate::os::clipboard::{
    capture_selected_text, ClipboardPort, SystemClipboard, DEFAULT_POLL_TIMEOUT_MS,
};
use crate::os::floating_window::{
    show_floating_window_near_cursor, Point, DEFAULT_WINDOW_MARGIN, SELECTION_PILL_WINDOW_LABEL,
};
use crate::os::hotkey::{
    build_selection_error_payload, emit_selection_captured, emit_selection_error, HotkeyError,
    SelectionCapturedPayload,
};
use crate::os::lookup_popover::{
    focus_word_popover_window, hide_word_popover, resize_word_popover_height,
    show_word_popover_near_cursor, WORD_POPOVER_WINDOW_LABEL,
};
use crate::os::selection_monitor::{
    apply_popup_enabled, extract_context_sentence, hide_pill_window, PendingSelection,
    SelectionAssistantState, SelectionAssistantStatus, SelectionMode, WordLookupTriggerPayload,
    WORD_LOOKUP_TRIGGER_EVENT,
};
use crate::os::tray::show_and_focus_main;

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
pub fn open_macos_privacy_settings() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let _ = crate::os::selection_monitor::request_accessibility_permission_prompt();
        std::process::Command::new("open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
            .spawn()
            .map_err(|err| format!("failed to open macOS Accessibility settings: {err}"))?;
    }
    Ok(())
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
pub fn set_word_popover_pinned(
    pinned: bool,
    assistant: State<'_, Arc<SelectionAssistantState>>,
) -> Result<(), String> {
    assistant.set_word_popover_pinned(pinned);
    Ok(())
}

#[tauri::command]
pub fn set_word_popover_input_active(
    active: bool,
    assistant: State<'_, Arc<SelectionAssistantState>>,
) -> Result<(), String> {
    assistant.set_word_popover_input_active(active);
    Ok(())
}

#[tauri::command]
pub fn resize_word_popover(height: f64, app: AppHandle) -> Result<(), String> {
    resize_word_popover_height(&app, height)
}

pub(crate) fn should_dismiss_popover_on_handoff(dismiss_popover: Option<bool>) -> bool {
    dismiss_popover.unwrap_or(true)
}

#[tauri::command]
pub fn handoff_sentence_to_main(
    sentence: String,
    dismiss_popover: Option<bool>,
    app: AppHandle,
) -> Result<(), String> {
    if should_dismiss_popover_on_handoff(dismiss_popover) {
        hide_word_popover(&app);
    }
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
    let assistant_for_thread = Arc::clone(&assistant);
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
                match capture_selected_text(&SystemClipboard, source_pid, DEFAULT_POLL_TIMEOUT_MS) {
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
                            tracing::warn!(error = %emit_err, "failed to emit selection://error");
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
                        tracing::warn!(error = %err, "failed to emit selection://captured");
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
                        tracing::warn!(error = %err, "failed to emit selection://word-lookup");
                    }
                }
            }
        }

        let main_app = app_handle.clone();
        let main_assistant = Arc::clone(&assistant_for_thread);
        if let Err(err) = app_handle.run_on_main_thread(move || match selected_mode {
            SelectionMode::Word => {
                if let Some(popover) = main_app.get_webview_window(WORD_POPOVER_WINDOW_LABEL) {
                    let keep_pinned_position = popover.is_visible().unwrap_or(false)
                        && main_assistant.is_word_popover_pinned();
                    if !keep_pinned_position {
                        if let Err(place_err) =
                            show_word_popover_near_cursor(&popover, cursor, DEFAULT_WINDOW_MARGIN)
                        {
                            tracing::warn!(error = %place_err, "word popover placement failed");
                        }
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
                        tracing::warn!(error = %place_err, "main window placement after pill confirm failed");
                    }
                }
            }
        }) {
            tracing::warn!(error = %err, "failed to dispatch window show to main thread");
        }
    });

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::should_dismiss_popover_on_handoff;

    #[test]
    fn handoff_dismiss_popover_defaults_true_and_respects_false() {
        assert!(should_dismiss_popover_on_handoff(None));
        assert!(should_dismiss_popover_on_handoff(Some(true)));
        assert!(!should_dismiss_popover_on_handoff(Some(false)));
    }
}
