use std::collections::HashMap;
use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, State};

use crate::domain::types::{CustomAction, ProviderConfig};
use crate::os::floating_window::{apply_main_window_default_size, MainWindowSizePreset};
use crate::os::selection_monitor::SelectionAssistantState;
use crate::storage::{
    HistoryEntry, HistoryEntryInput, PREF_MAIN_WINDOW_SIZE_PRESET, PREF_PRIVACY_BLACKLIST_APPS,
    PREF_SELECTED_PROVIDER_ID,
};

use super::state::AppState;

#[tauri::command]
pub fn get_app_preferences(
    state: State<'_, AppState>,
) -> Result<HashMap<String, String>, String> {
    state.storage.list_preferences().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_app_preference(
    key: String,
    value: String,
    app: AppHandle,
    state: State<'_, AppState>,
    assistant: State<'_, Arc<SelectionAssistantState>>,
) -> Result<(), String> {
    state
        .storage
        .set_preference(&key, &value)
        .map_err(|e| e.to_string())?;
    if key.trim() == PREF_PRIVACY_BLACKLIST_APPS {
        if let Ok(apps) = serde_json::from_str::<Vec<String>>(&value) {
            assistant.set_privacy_blacklist(&apps);
        }
    }
    let _ = app.emit(
        "preferences://updated",
        serde_json::json!({ "key": key, "value": value }),
    );
    Ok(())
}

#[tauri::command]
pub fn get_selected_provider_id(state: State<'_, AppState>) -> Result<Option<String>, String> {
    state
        .storage
        .get_selected_provider_id()
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_selected_provider_id(
    provider_id: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<String>, String> {
    let saved = state
        .storage
        .set_selected_provider_id(provider_id.as_deref())
        .map_err(|e| e.to_string())?;
    let _ = app.emit(
        "preferences://updated",
        serde_json::json!({
            "key": PREF_SELECTED_PROVIDER_ID,
            "value": saved.as_deref().unwrap_or(""),
        }),
    );
    Ok(saved)
}

#[tauri::command]
pub fn get_main_window_size_preset(state: State<'_, AppState>) -> Result<String, String> {
    state
        .storage
        .get_main_window_size_preset()
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_main_window_size_preset(
    preset: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let normalized = MainWindowSizePreset::parse(&preset).as_str().to_string();
    state
        .storage
        .set_main_window_size_preset(&normalized)
        .map_err(|e| e.to_string())?;
    if let Some(main_win) = app.get_webview_window("main") {
        apply_main_window_default_size(&app, &main_win);
    }
    let _ = app.emit(
        "preferences://updated",
        serde_json::json!({
            "key": PREF_MAIN_WINDOW_SIZE_PRESET,
            "value": normalized,
        }),
    );
    Ok(normalized)
}

#[tauri::command]
pub fn get_privacy_blacklist(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    state
        .storage
        .get_privacy_blacklist()
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_privacy_blacklist(
    apps: Vec<String>,
    state: State<'_, AppState>,
    assistant: State<'_, Arc<SelectionAssistantState>>,
) -> Result<Vec<String>, String> {
    let saved = state
        .storage
        .set_privacy_blacklist(&apps)
        .map_err(|e| e.to_string())?;
    assistant.set_privacy_blacklist(&saved);
    Ok(saved)
}

#[tauri::command]
pub fn list_providers(state: State<'_, AppState>) -> Result<Vec<ProviderConfig>, String> {
    state.storage.list_providers().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn upsert_provider(config: ProviderConfig, state: State<'_, AppState>) -> Result<(), String> {
    state
        .storage
        .upsert_provider(&config)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_api_key(
    key_ref: String,
    secret_value: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let trimmed_ref = key_ref.trim();
    if trimmed_ref.is_empty() {
        return Err("api key ref cannot be empty".to_string());
    }
    let trimmed_val = secret_value.trim();
    if trimmed_val.is_empty() {
        state
            .secrets
            .delete(trimmed_ref)
            .map_err(|e| e.to_string())?;
        state
            .storage
            .delete_api_key_ref(trimmed_ref)
            .map_err(|e| e.to_string())?;
    } else {
        state
            .secrets
            .set(trimmed_ref, trimmed_val)
            .map_err(|e| e.to_string())?;
        state
            .storage
            .upsert_api_key_ref(trimmed_ref)
            .map_err(|e| e.to_string())?;
    }
    state
        .storage
        .delete_legacy_api_key_if_present(trimmed_ref)
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn list_api_key_refs(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    state.storage.list_api_key_refs().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_actions(state: State<'_, AppState>) -> Result<Vec<CustomAction>, String> {
    state.storage.list_actions().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn upsert_action(action: CustomAction, state: State<'_, AppState>) -> Result<(), String> {
    state
        .storage
        .upsert_action(&action)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_history(
    entry: HistoryEntryInput,
    state: State<'_, AppState>,
) -> Result<String, String> {
    state
        .storage
        .save_history(&entry)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_history(
    limit: u32,
    offset: u32,
    state: State<'_, AppState>,
) -> Result<Vec<HistoryEntry>, String> {
    state
        .storage
        .list_history(limit, offset)
        .map_err(|e| e.to_string())
}
