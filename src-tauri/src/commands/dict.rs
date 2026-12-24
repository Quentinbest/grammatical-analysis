use std::path::PathBuf;
use std::sync::Arc;

use tauri::{AppHandle, Emitter, State};

use crate::dict::kaikki::{KaikkiDictEntry, KAIKKI_DOWNLOAD_PROGRESS_EVENT};
use crate::dict::mdict::{
    group_dropped_mdx_files, MdictEntryPayload, MdxImportProgress, MDX_IMPORT_PROGRESS_EVENT,
};
use crate::dict::{DictStatus, OfflineLookupOutcome};
use crate::storage::ImportedDictRecord;
use crate::word_lookup::DICT_DOWNLOAD_PROGRESS_EVENT;

use super::state::AppState;

#[tauri::command]
pub fn get_dictionary_status(state: State<'_, AppState>) -> Result<DictStatus, String> {
    Ok(state.dict.status())
}

#[tauri::command]
pub fn lookup_offline_word(
    word: String,
    state: State<'_, AppState>,
) -> Result<OfflineLookupOutcome, String> {
    state.dict.lookup(&word).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn download_dictionary(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<DictStatus, String> {
    let http_client = state.http_client().map_err(|e| e.to_string())?;
    let app_handle = app.clone();
    state
        .dict
        .ensure_downloaded(&http_client, move |status| {
            let _ = app_handle.emit(DICT_DOWNLOAD_PROGRESS_EVENT, &status);
        })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_imported_dictionaries(
    state: State<'_, AppState>,
) -> Result<Vec<ImportedDictRecord>, String> {
    state
        .storage
        .list_imported_dictionaries()
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn pick_mdx_files() -> Result<Vec<String>, String> {
    #[cfg(target_os = "macos")]
    {
        tokio::task::spawn_blocking(|| {
            let script = r#"
                set chosen to choose file of type {"mdx", "mdd"} with prompt "选择 MDict 词典文件 (.mdx / .mdd)" with multiple selections allowed
                set outLines to ""
                repeat with f in chosen
                    set outLines to outLines & (POSIX path of f) & linefeed
                end repeat
                return outLines
            "#;
            let output = std::process::Command::new("osascript")
                .args(["-e", script])
                .output()
                .map_err(|e| format!("failed to open Finder: {e}"))?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                if stderr.contains("-128") || stderr.to_ascii_lowercase().contains("cancel") {
                    return Ok(Vec::new());
                }
                return Err(stderr.trim().to_string());
            }
            let stdout = String::from_utf8_lossy(&output.stdout);
            Ok(stdout
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect())
        })
        .await
        .map_err(|e| e.to_string())?
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("native Finder file picker is only supported on macOS".into())
    }
}

#[tauri::command]
pub async fn import_mdx_paths(
    paths: Vec<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<ImportedDictRecord>, String> {
    let grouped = group_dropped_mdx_files(&paths);
    if grouped.mdx_pairs.is_empty() && grouped.standalone_mdds.is_empty() {
        let msg = "未检测到 .mdx 或 .mdd 词典文件".to_string();
        let _ = app.emit(
            MDX_IMPORT_PROGRESS_EVENT,
            &MdxImportProgress {
                stage: "error".into(),
                message: msg.clone(),
                percent: 0,
                current: 0,
                total: 0,
            },
        );
        return Err(msg);
    }
    let mdict = Arc::clone(&state.mdict);
    let storage = Arc::clone(&state.storage);
    let app_for_task = app.clone();
    let results = tokio::task::spawn_blocking(move || -> Result<Vec<ImportedDictRecord>, String> {
        let mut imported =
            Vec::with_capacity(grouped.mdx_pairs.len() + grouped.standalone_mdds.len());
        for (mdx, mdd) in grouped.mdx_pairs {
            let app_emit = app_for_task.clone();
            match mdict.import_mdx_with_progress(&storage, &mdx, mdd.as_deref(), move |progress| {
                let _ = app_emit.emit(MDX_IMPORT_PROGRESS_EVENT, &progress);
            }) {
                Ok(rec) => imported.push(rec),
                Err(err) => {
                    let _ = app_for_task.emit(
                        MDX_IMPORT_PROGRESS_EVENT,
                        &MdxImportProgress {
                            stage: "error".into(),
                            message: err.to_string(),
                            percent: 0,
                            current: 0,
                            total: 0,
                        },
                    );
                    return Err(err.to_string());
                }
            }
        }
        for mdd in grouped.standalone_mdds {
            let app_emit = app_for_task.clone();
            match mdict.attach_mdd_with_progress(&storage, &mdd, move |progress| {
                let _ = app_emit.emit(MDX_IMPORT_PROGRESS_EVENT, &progress);
            }) {
                Ok(rec) => imported.push(rec),
                Err(err) => {
                    let _ = app_for_task.emit(
                        MDX_IMPORT_PROGRESS_EVENT,
                        &MdxImportProgress {
                            stage: "error".into(),
                            message: err.to_string(),
                            percent: 0,
                            current: 0,
                            total: 0,
                        },
                    );
                    return Err(err.to_string());
                }
            }
        }
        Ok(imported)
    })
    .await
    .map_err(|e| e.to_string())??;
    let _ = app.emit("dict://catalog-updated", ());
    Ok(results)
}

#[tauri::command]
pub async fn import_mdx_dictionary(
    mdx_path: String,
    mdd_path: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ImportedDictRecord, String> {
    let mdx = PathBuf::from(mdx_path.trim());
    let mdd = mdd_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let mdict = Arc::clone(&state.mdict);
    let storage = Arc::clone(&state.storage);
    let app_for_task = app.clone();
    let imported = tokio::task::spawn_blocking(move || {
        let app_emit = app_for_task.clone();
        mdict.import_mdx_with_progress(&storage, &mdx, mdd.as_deref(), move |progress| {
            let _ = app_emit.emit(MDX_IMPORT_PROGRESS_EVENT, &progress);
        })
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    let _ = app.emit("dict://catalog-updated", ());
    Ok(imported)
}

#[tauri::command]
pub fn remove_imported_dictionary(
    dict_id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let removed = state
        .mdict
        .remove(&state.storage, &dict_id)
        .map_err(|e| e.to_string())?;
    if removed {
        let _ = app.emit("dict://catalog-updated", ());
    }
    Ok(removed)
}

#[tauri::command]
pub fn set_imported_dictionary_enabled(
    dict_id: String,
    enabled: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let updated = state
        .storage
        .set_imported_dictionary_enabled(&dict_id, enabled)
        .map_err(|e| e.to_string())?;
    let _ = state.mdict.load_from_storage(&state.storage);
    if updated {
        let _ = app.emit("dict://catalog-updated", ());
    }
    Ok(updated)
}

#[tauri::command]
pub fn lookup_mdx_entry(
    dict_id: String,
    word: String,
    state: State<'_, AppState>,
) -> Result<Option<MdictEntryPayload>, String> {
    let lemmas = state.dict.resolve_lemma_candidates(&word);
    state
        .mdict
        .lookup_entry_with_lemmas(&dict_id, &word, &lemmas)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_kaikki_status(state: State<'_, AppState>) -> Result<DictStatus, String> {
    Ok(state.kaikki.status())
}

#[tauri::command]
pub fn lookup_kaikki_word(
    word: String,
    state: State<'_, AppState>,
) -> Result<Option<KaikkiDictEntry>, String> {
    state.kaikki.lookup(&word).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn download_kaikki_dictionary(
    url: String,
    expected_sha256: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<DictStatus, String> {
    let http_client = state.http_client().map_err(|e| e.to_string())?;
    let app_handle = app.clone();
    state
        .kaikki
        .download_from_url(&http_client, &url, &expected_sha256, move |status| {
            let _ = app_handle.emit(KAIKKI_DOWNLOAD_PROGRESS_EVENT, &status);
        })
        .await
        .map_err(|e| e.to_string())
}
