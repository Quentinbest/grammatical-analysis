pub mod ankiconnect;
pub mod commands;
pub mod diagnostics;
pub mod dict;
pub mod domain;
pub mod llm;
pub mod logging;
pub mod os;
pub mod retrieval;
pub mod storage;
pub mod update_check;
pub mod word_lookup;

use std::sync::Arc;
use std::time::{Duration, Instant};

use tauri::{Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::commands::AppState;
use crate::dict::DEFAULT_DICT_FILENAME;
use crate::os::clipboard::{SystemClipboard, DEFAULT_POLL_TIMEOUT_MS};
use crate::os::floating_window::{
    apply_main_window_default_size, show_floating_window_near_cursor, Point,
    DEFAULT_WINDOW_MARGIN, SELECTION_PILL_WINDOW_LABEL,
};
use crate::os::hotkey::{
    build_selection_error_payload, dispatch_captured_text, emit_selection_error,
    trigger_hotkey_capture, HotkeySpec, DEFAULT_HOTKEY, SECONDARY_HOTKEY,
};
use crate::os::ocr::{capture_interactive_ocr, OcrCaptureOutcome, DEFAULT_OCR_HOTKEY, PREF_OCR_HOTKEY};
use crate::os::lookup_popover::{hide_word_popover, WORD_POPOVER_WINDOW_LABEL};
use crate::os::macos_window;
use crate::os::selection_monitor::{
    frontmost_app_identity, hide_pill_window, start_selection_monitor, SelectionAssistantState,
};
use crate::os::tray::{setup_tray, show_and_focus_main};
use crate::storage::{migrate_sqlite_api_keys_once, KeychainSecretStore, SecretStore, Storage};

const MODIFIER_SETTLE_DELAY: Duration = Duration::from_millis(120);

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn neutralize_dark_media_query(css: &str) -> String {
    let lower = css.to_ascii_lowercase();
    let needle = "prefers-color-scheme";
    if !lower.contains(needle) {
        return css.to_string();
    }
    let bytes = css.as_bytes();
    let lower_bytes = lower.as_bytes();
    let mut out = String::with_capacity(css.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'(' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if lower_bytes[j..].starts_with(needle.as_bytes()) {
                j += needle.len();
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b':' {
                    j += 1;
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if lower_bytes[j..].starts_with(b"dark") {
                        j += 4;
                        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                            j += 1;
                        }
                        if j < bytes.len() && bytes[j] == b')' {
                            out.push_str("(max-width: 0px)");
                            i = j + 1;
                            continue;
                        }
                    }
                }
            }
        }
        let ch = css[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _log_dir = logging::init_logging(None);
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting grammatical-analysis");
    let assistant = Arc::new(SelectionAssistantState::new());
    let assistant_for_hotkey = Arc::clone(&assistant);
    let assistant_for_window = Arc::clone(&assistant);
    let assistant_for_setup = Arc::clone(&assistant);
    let assistant_for_run = Arc::clone(&assistant);

    tauri::Builder::default()
        .register_uri_scheme_protocol("mdict", |ctx, request| {
            let uri_path = request.uri().path().trim_start_matches('/');
            let mut parts = uri_path.splitn(2, '/');
            let dict_id = percent_decode(parts.next().unwrap_or(""));
            let asset_path = percent_decode(parts.next().unwrap_or(""));
            let response = tauri::http::Response::builder();
            if dict_id.is_empty() || asset_path.is_empty() {
                return response
                    .status(400)
                    .body(b"invalid mdict asset path".to_vec())
                    .unwrap();
            }
            let state = ctx.app_handle().state::<AppState>();
            match state.mdict.read_mdd_asset(&dict_id, &asset_path) {
                Ok(Some((bytes, mime))) => {
                    let body = if mime.starts_with("text/css") {
                        match std::str::from_utf8(&bytes) {
                            Ok(css) => neutralize_dark_media_query(css).into_bytes(),
                            Err(_) => bytes,
                        }
                    } else {
                        bytes
                    };
                    response
                        .status(200)
                        .header("Content-Type", mime)
                        .header("Cache-Control", "public, max-age=3600")
                        .body(body)
                        .unwrap()
                }
                _ => response.status(404).body(b"not found".to_vec()).unwrap(),
            }
        })
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, shortcut, event| {
                    if event.state() != ShortcutState::Released {
                        return;
                    }
                    let (front_name, front_bundle) = frontmost_app_identity();
                    if assistant_for_hotkey
                        .is_app_blacklisted(front_name.as_deref(), front_bundle.as_deref())
                    {
                        return;
                    }
                    if assistant_for_hotkey.clear_pending() {
                        hide_pill_window(app);
                    }
                    let app_handle = app.clone();
                    let shortcut_label = shortcut.to_string();
                    let configured_ocr = app_handle
                        .try_state::<AppState>()
                        .and_then(|st| st.storage.get_preference(PREF_OCR_HOTKEY).ok().flatten())
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| DEFAULT_OCR_HOTKEY.to_string());
                    let is_ocr_shortcut = match (
                        HotkeySpec::parse(&shortcut_label),
                        HotkeySpec::parse(&configured_ocr),
                    ) {
                        (Ok(fired), Ok(expected)) => fired == expected,
                        _ => shortcut_label.eq_ignore_ascii_case(&configured_ocr),
                    };
                    let initial_cursor = app_handle
                        .get_webview_window("main")
                        .and_then(|w| w.cursor_position().ok())
                        .map(|pos| Point {
                            x: pos.x.round() as i32,
                            y: pos.y.round() as i32,
                        })
                        .unwrap_or(Point { x: 240, y: 180 });

                    let keep_pinned_popover = assistant_for_hotkey.is_word_popover_pinned();

                    if is_ocr_shortcut {
                        std::thread::spawn(move || {
                            let trigger_started = Instant::now();
                            match capture_interactive_ocr() {
                                Ok(OcrCaptureOutcome::Recognized { text, latency_ms }) => {
                                    if let Err(err) = dispatch_captured_text(
                                        &app_handle,
                                        text,
                                        initial_cursor,
                                        shortcut_label,
                                        latency_ms,
                                        trigger_started,
                                        front_name,
                                        keep_pinned_popover,
                                    ) {
                                        tracing::warn!(error = %err, "failed to dispatch OCR captured text");
                                    }
                                }
                                Ok(OcrCaptureOutcome::PermissionRequired { message }) => {
                                    let _ = app_handle.emit(
                                        "ocr://permission-required",
                                        serde_json::json!({
                                            "message": message,
                                            "hotkey": shortcut_label,
                                        }),
                                    );
                                    let main_app = app_handle.clone();
                                    let _ = app_handle.run_on_main_thread(move || {
                                        if let Some(win) = main_app.get_webview_window("main") {
                                            let _ = show_floating_window_near_cursor(
                                                &win,
                                                initial_cursor,
                                                DEFAULT_WINDOW_MARGIN,
                                                trigger_started,
                                            );
                                        }
                                    });
                                }
                                Ok(OcrCaptureOutcome::Cancelled) => {}
                                Err(err) => {
                                    tracing::warn!(error = %err, "interactive OCR capture failed");
                                }
                            }
                        });
                        return;
                    }

                    std::thread::spawn(move || {
                        let trigger_started = Instant::now();
                        std::thread::sleep(MODIFIER_SETTLE_DELAY);

                        let spec = HotkeySpec::parse(&shortcut_label).unwrap_or_default();
                        if let Err(err) = trigger_hotkey_capture(
                            &app_handle,
                            &SystemClipboard,
                            &spec,
                            initial_cursor,
                            DEFAULT_POLL_TIMEOUT_MS,
                            trigger_started,
                            front_name,
                            keep_pinned_popover,
                        ) {
                            tracing::warn!(shortcut = %shortcut_label, error = %err, "hotkey capture failed");
                            let payload = build_selection_error_payload(&err, &spec.to_string());
                            if let Err(emit_err) = emit_selection_error(&app_handle, &payload) {
                                tracing::warn!(error = %emit_err, "failed to emit selection://error");
                            }
                            let main_app = app_handle.clone();
                            if let Err(err) = app_handle.run_on_main_thread(move || {
                                if let Some(win) = main_app.get_webview_window("main") {
                                    let cursor = win
                                        .cursor_position()
                                        .ok()
                                        .map(|pos| Point {
                                            x: pos.x.round() as i32,
                                            y: pos.y.round() as i32,
                                        })
                                        .unwrap_or(initial_cursor);
                                    if let Err(err) = show_floating_window_near_cursor(
                                        &win,
                                        cursor,
                                        DEFAULT_WINDOW_MARGIN,
                                        trigger_started,
                                    ) {
                                        tracing::warn!(error = %err, "floating window placement failed");
                                    }
                                }
                            }) {
                                tracing::warn!(error = %err, "failed to dispatch window show to main thread");
                            }
                        }
                    });
                })
                .build(),
        )
        .on_window_event(move |window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                let label = window.label();
                if label == WORD_POPOVER_WINDOW_LABEL && !assistant_for_window.is_exiting() {
                    api.prevent_close();
                    hide_word_popover(window.app_handle());
                } else if (label == "main"
                    || label == SELECTION_PILL_WINDOW_LABEL
                    || label == "settings"
                    || label == commands::FLASHCARD_REVIEW_WINDOW_LABEL)
                    && !assistant_for_window.is_exiting()
                {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
            tauri::WindowEvent::Resized(_) => {
                if window.label() == WORD_POPOVER_WINDOW_LABEL {
                    if let Some(popover) = window
                        .app_handle()
                        .get_webview_window(WORD_POPOVER_WINDOW_LABEL)
                    {
                        macos_window::invalidate_shadow(&popover);
                    }
                }
            }
            _ => {}
        })
        .setup(move |app| {
            let has_updater_pubkey = app
                .config()
                .plugins
                .0
                .get("updater")
                .and_then(|cfg| cfg.get("pubkey"))
                .and_then(|val| val.as_str())
                .is_some_and(|key| !key.trim().is_empty());
            if has_updater_pubkey {
                app.handle()
                    .plugin(tauri_plugin_updater::Builder::new().build())?;
            }

            let app_data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("grammatical-analysis"));
            let db_path = app_data_dir.join("grammatical_analysis.db");
            let dict_path = app_data_dir.join("dict").join(DEFAULT_DICT_FILENAME);
            let storage = Arc::new(
                Storage::open(&db_path)
                    .map_err(|err| Box::new(err) as Box<dyn std::error::Error>)?,
            );
            if let Ok(blacklist) = storage.get_privacy_blacklist() {
                assistant_for_setup.set_privacy_blacklist(&blacklist);
            }
            let secrets: Arc<dyn SecretStore> = Arc::new(KeychainSecretStore::default());
            if let Err(err) = migrate_sqlite_api_keys_once(&storage, secrets.as_ref()) {
                tracing::warn!(error = %err, "api key migration to keychain failed");
            }
            let resource_dir = app.path().resource_dir().ok();
            app.manage(AppState::with_paths_and_secrets(
                Arc::clone(&storage),
                resource_dir,
                dict_path,
                secrets,
            ));
            app.manage(Arc::clone(&assistant_for_setup));

            if let Some(main_win) = app.get_webview_window("main") {
                apply_main_window_default_size(app.handle(), &main_win);
            }
            if let Some(pill_win) = app.get_webview_window(SELECTION_PILL_WINDOW_LABEL) {
                macos_window::configure_floating_window(
                    &pill_win,
                    macos_window::NS_STATUS_WINDOW_LEVEL,
                );
            }
            if let Some(popover_win) = app.get_webview_window(WORD_POPOVER_WINDOW_LABEL) {
                macos_window::configure_floating_window(
                    &popover_win,
                    macos_window::NS_STATUS_WINDOW_LEVEL,
                );
            }

            if let Err(err) = setup_tray(app.handle(), Arc::clone(&assistant_for_setup)) {
                tracing::warn!(error = %err, "tray icon setup failed");
            }
            start_selection_monitor(app.handle().clone(), Arc::clone(&assistant_for_setup));
            crate::os::ocr::spawn_vision_warmup();

            #[cfg(target_os = "macos")]
            {
                let prompted_version = storage
                    .get_preference(os::selection_monitor::ACCESSIBILITY_PROMPTED_VERSION_PREF)
                    .ok()
                    .flatten();
                let current_version = env!("CARGO_PKG_VERSION");
                if os::selection_monitor::should_prompt_accessibility_on_launch(
                    os::selection_monitor::is_accessibility_trusted(),
                    prompted_version.as_deref(),
                    current_version,
                ) {
                    let _ = storage.set_preference(
                        os::selection_monitor::ACCESSIBILITY_PROMPTED_VERSION_PREF,
                        current_version,
                    );
                    let _ = os::selection_monitor::request_accessibility_permission_prompt();
                }
            }

            let ocr_hotkey = app
                .state::<AppState>()
                .storage
                .get_preference(PREF_OCR_HOTKEY)
                .ok()
                .flatten()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| DEFAULT_OCR_HOTKEY.to_string());
            for shortcut in [DEFAULT_HOTKEY, SECONDARY_HOTKEY, ocr_hotkey.as_str()] {
                if let Err(err) = app.global_shortcut().register(shortcut) {
                    tracing::warn!(shortcut = %shortcut, error = %err, "global shortcut registration failed");
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::run_analysis,
            commands::cancel_analysis,
            commands::run_alternative_parse,
            commands::cancel_alternative_parse,
            commands::get_cached_alternative_parse,
            commands::list_providers,
            commands::upsert_provider,
            commands::set_api_key,
            commands::list_api_key_refs,
            commands::list_actions,
            commands::upsert_action,
            commands::save_history,
            commands::list_history,
            commands::read_clipboard_text,
            commands::get_selection_assistant_status,
            commands::open_macos_privacy_settings,
            commands::set_selection_popup_enabled,
            commands::dismiss_selection_pill,
            commands::confirm_selection_pill,
            commands::get_dictionary_status,
            commands::lookup_offline_word,
            commands::download_dictionary,
            commands::run_word_lookup,
            commands::cancel_word_lookup,
            commands::run_word_followup,
            commands::cancel_word_followup,
            commands::run_word_escalation,
            commands::cancel_word_escalation,
            commands::list_word_lookups,
            commands::delete_word_lookup,
            commands::list_word_lookup_contexts,
            commands::list_blindspot_word_lookups,
            commands::list_recent_word_lookups_with_contexts,
            commands::list_due_review_words,
            commands::submit_word_review_rating,
            commands::get_fsrs_desired_retention,
            commands::set_fsrs_desired_retention,
            commands::get_ankiconnect_config,
            commands::set_ankiconnect_config,
            commands::check_ankiconnect_status,
            commands::sync_words_to_ankiconnect,
            commands::run_vocab_story_review,
            commands::cancel_vocab_story_review,
            commands::get_app_preferences,
            commands::set_app_preference,
            commands::get_selected_provider_id,
            commands::set_selected_provider_id,
            commands::get_main_window_size_preset,
            commands::set_main_window_size_preset,
            commands::get_privacy_blacklist,
            commands::set_privacy_blacklist,
            commands::list_imported_dictionaries,
            commands::pick_mdx_files,
            commands::import_mdx_paths,
            commands::import_mdx_dictionary,
            commands::remove_imported_dictionary,
            commands::set_imported_dictionary_enabled,
            commands::lookup_mdx_entry,
            commands::get_kaikki_status,
            commands::lookup_kaikki_word,
            commands::download_kaikki_dictionary,
            commands::dismiss_word_popover,
            commands::focus_word_popover,
            commands::set_word_popover_pinned,
            commands::set_word_popover_input_active,
            commands::resize_word_popover,
            commands::handoff_sentence_to_main,
            commands::open_settings_window,
            commands::close_settings_window,
            commands::focus_main_window,
            commands::create_flashcard,
            commands::quick_create_flashcard,
            commands::bulk_create_flashcards,
            commands::update_flashcard_content,
            commands::set_flashcard_status,
            commands::delete_flashcard,
            commands::list_flashcards_for_word,
            commands::list_all_flashcards,
            commands::get_flashcard_queue_summary,
            commands::list_due_flashcard_queue,
            commands::submit_flashcard_review,
            commands::undo_flashcard_review,
            commands::get_flashcard_settings,
            commands::set_flashcard_settings,
            commands::open_flashcard_review_window,
            commands::close_flashcard_review_window,
            commands::export_diagnostics_bundle,
            commands::backup_database,
            commands::restore_database,
            commands::get_snapshot_target_info,
            commands::export_json_snapshot,
            commands::import_json_snapshot,
            commands::get_storage_health,
            commands::get_screen_recording_permission,
            commands::request_screen_recording_permission_cmd,
            commands::set_ocr_hotkey,
            commands::trigger_ocr_capture,
            commands::get_onboarding_readiness,
            commands::speak_text,
            commands::stop_speaking,
            commands::supports_native_glass,
            commands::check_latest_release,
            commands::claim_pending_deep_links,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(move |app_handle, event| match event {
            tauri::RunEvent::ExitRequested { api, code, .. } => {
                if code.is_none() && !assistant_for_run.is_exiting() {
                    api.prevent_exit();
                }
            }
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen { .. } => {
                show_and_focus_main(app_handle);
            }
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            tauri::RunEvent::Opened { urls } => {
                crate::os::deep_link::handle_deep_link_urls(app_handle, &urls);
            }
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    use super::neutralize_dark_media_query;

    #[test]
    fn neutralizes_prefers_color_scheme_dark_in_mdd_css_while_keeping_light_rules() {
        let css = "@media screen and (prefers-color-scheme: dark) { .entry { color: #f0f0f0; } } @media (prefers-color-scheme: light) { .entry { color: #111; } }";
        let out = neutralize_dark_media_query(css);
        assert!(!out.contains("prefers-color-scheme: dark"));
        assert!(out.contains("@media screen and (max-width: 0px)"));
        assert!(out.contains("@media (prefers-color-scheme: light)"));
    }
}
