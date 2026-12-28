use std::collections::HashMap;
use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, State};

use crate::domain::types::{CustomAction, ProviderConfig};
use crate::os::floating_window::{apply_main_window_default_size, MainWindowSizePreset};
use crate::os::selection_monitor::SelectionAssistantState;
use crate::storage::{
    resolve_export_dir, resolve_icloud_snapshots_dir, HistoryEntry, HistoryEntryInput,
    SnapshotExportResult, SnapshotImportMode, SnapshotImportResult, SnapshotTargetInfo,
    PREF_MAIN_WINDOW_SIZE_PRESET, PREF_PRIVACY_BLACKLIST_APPS, PREF_SELECTED_PROVIDER_ID,
    PREF_SNAPSHOT_DIR,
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

fn validate_provider_config_url(config: &ProviderConfig) -> Result<(), String> {
    let base_url = match config {
        ProviderConfig::Ollama { base_url, .. }
        | ProviderConfig::OpenaiCompatible { base_url, .. }
        | ProviderConfig::Anthropic { base_url, .. } => base_url,
    };
    crate::llm::validate_provider_base_url(base_url)?;
    Ok(())
}

#[tauri::command]
pub fn upsert_provider(config: ProviderConfig, state: State<'_, AppState>) -> Result<(), String> {
    validate_provider_config_url(&config)?;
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

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageHealthStatus {
    pub integrity_ok: bool,
    pub recovery_notice: Option<String>,
    pub log_dir: String,
}

#[tauri::command]
pub fn get_storage_health(state: State<'_, AppState>) -> StorageHealthStatus {
    StorageHealthStatus {
        integrity_ok: state.storage.quick_check().is_ok(),
        recovery_notice: state.storage.recovery_notice(),
        log_dir: crate::logging::active_log_dir()
            .to_string_lossy()
            .into_owned(),
    }
}

#[tauri::command]
pub fn backup_database(
    dest_path: Option<String>,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let target = match dest_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(path) => std::path::PathBuf::from(path),
        None => {
            let ts = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            crate::diagnostics::default_diagnostics_output_dir()
                .join(format!("grammatical-analysis-backup-{ts}.db"))
        }
    };
    state
        .storage
        .backup_to(&target)
        .map_err(|e| e.to_string())?;
    tracing::info!(dest = %target.display(), "database backup completed");
    Ok(target.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn restore_database(
    source_path: String,
    app: AppHandle,
    state: State<'_, AppState>,
    assistant: State<'_, Arc<SelectionAssistantState>>,
) -> Result<(), String> {
    let trimmed = source_path.trim();
    if trimmed.is_empty() {
        return Err("backup path cannot be empty".into());
    }
    let path = std::path::PathBuf::from(trimmed);
    state
        .storage
        .restore_from(&path)
        .map_err(|e| e.to_string())?;
    if let Err(err) = state.mdict.load_from_storage(&state.storage) {
        tracing::warn!(error = %err, "failed to reload mdict registry after database restore");
    }
    let blacklist = state
        .storage
        .get_preference(PREF_PRIVACY_BLACKLIST_APPS)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .unwrap_or_default();
    assistant.set_privacy_blacklist(&blacklist);
    let _ = app.emit("settings://data-updated", serde_json::json!({ "source": "restore" }));
    let _ = app.emit("preferences://updated", serde_json::json!({ "source": "restore" }));
    tracing::info!(source = %path.display(), "database restore completed");
    Ok(())
}

#[tauri::command]
pub fn export_diagnostics_bundle(
    request: crate::diagnostics::DiagnosticsExportRequest,
    state: State<'_, AppState>,
) -> Result<crate::diagnostics::DiagnosticsExportResult, String> {
    crate::diagnostics::export_diagnostics_bundle(&state, &request)
}

#[tauri::command]
pub fn get_snapshot_target_info(state: State<'_, AppState>) -> Result<SnapshotTargetInfo, String> {
    let icloud_dir = resolve_icloud_snapshots_dir();
    let configured_dir = state
        .storage
        .get_preference(PREF_SNAPSHOT_DIR)
        .map_err(|e| e.to_string())?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    Ok(SnapshotTargetInfo {
        icloud_available: icloud_dir.is_some(),
        icloud_snapshots_dir: icloud_dir.map(|p| p.to_string_lossy().into_owned()),
        default_local_dir: crate::diagnostics::default_diagnostics_output_dir()
            .to_string_lossy()
            .into_owned(),
        configured_dir,
    })
}

#[tauri::command]
pub fn export_json_snapshot(
    dest_dir: Option<String>,
    use_icloud: bool,
    state: State<'_, AppState>,
) -> Result<SnapshotExportResult, String> {
    let explicit = dest_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from);
    let configured = state
        .storage
        .get_preference(PREF_SNAPSHOT_DIR)
        .map_err(|e| e.to_string())?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from);
    let default_local = crate::diagnostics::default_diagnostics_output_dir();
    let (target_dir, used_icloud) = resolve_export_dir(
        explicit.as_deref(),
        use_icloud,
        configured.as_deref(),
        &default_local,
    )
    .map_err(|e| e.to_string())?;
    let (saved_path, counts) = state
        .storage
        .export_json_snapshot_to_dir(&target_dir, env!("CARGO_PKG_VERSION"))
        .map_err(|e| e.to_string())?;
    tracing::info!(dest = %saved_path.display(), used_icloud, "portable JSON snapshot exported");
    Ok(SnapshotExportResult {
        path: saved_path.to_string_lossy().into_owned(),
        used_icloud,
        counts,
    })
}

#[tauri::command]
pub fn import_json_snapshot(
    source_path: String,
    mode: SnapshotImportMode,
    app: AppHandle,
    state: State<'_, AppState>,
    assistant: State<'_, Arc<SelectionAssistantState>>,
) -> Result<SnapshotImportResult, String> {
    let trimmed = source_path.trim();
    if trimmed.is_empty() {
        return Err("snapshot path cannot be empty".into());
    }
    let rollback_dir = app.path().app_data_dir().ok();
    let result = state
        .storage
        .import_json_snapshot_from_path(
            std::path::Path::new(trimmed),
            mode,
            rollback_dir.as_deref(),
        )
        .map_err(|e| e.to_string())?;
    let blacklist = state
        .storage
        .get_preference(PREF_PRIVACY_BLACKLIST_APPS)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .unwrap_or_default();
    assistant.set_privacy_blacklist(&blacklist);
    let _ = app.emit(
        "settings://data-updated",
        serde_json::json!({ "source": "json-snapshot-import" }),
    );
    let _ = app.emit(
        "preferences://updated",
        serde_json::json!({ "source": "json-snapshot-import" }),
    );
    tracing::info!(source = %trimmed, ?mode, "portable JSON snapshot imported");
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_provider_config_url_rejects_disallowed_schemes_and_accepts_http_https() {
        let valid_local = ProviderConfig::Ollama {
            id: "o".into(),
            name: "Ollama".into(),
            base_url: "http://localhost:11434".into(),
            model: "qwen".into(),
        };
        assert!(validate_provider_config_url(&valid_local).is_ok());

        let valid_remote = ProviderConfig::OpenaiCompatible {
            id: "oa".into(),
            name: "OpenAI".into(),
            base_url: "https://api.openai.com/v1".into(),
            api_key_ref: "key:openai".into(),
            model: "gpt-4.1-mini".into(),
        };
        assert!(validate_provider_config_url(&valid_remote).is_ok());

        for bad_url in ["file:///etc/passwd", "javascript:alert(1)", "not-a-url"] {
            let bad = ProviderConfig::OpenaiCompatible {
                id: "bad".into(),
                name: "Bad".into(),
                base_url: bad_url.into(),
                api_key_ref: String::new(),
                model: "m".into(),
            };
            assert!(
                validate_provider_config_url(&bad).is_err(),
                "expected rejection for {bad_url}"
            );
        }
    }
}
