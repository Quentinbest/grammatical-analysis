use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::commands::AppState;
use crate::logging::{active_log_dir, redact_sensitive_text};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsExportRequest {
    #[serde(default)]
    pub include_last_failing_sentence: bool,
    pub last_failing_sentence: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsExportResult {
    pub zip_path: String,
    pub included_log_files: usize,
    pub included_failing_sentence: bool,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DiagnosticsProviderSummary {
    id: String,
    kind: String,
    model: String,
    has_api_key_ref: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DiagnosticsSummary {
    app_version: String,
    os: String,
    arch: String,
    exported_at_unix_secs: u64,
    sqlite_quick_check: String,
    recovery_notice: Option<String>,
    provider_count: usize,
    providers: Vec<DiagnosticsProviderSummary>,
    imported_dictionary_count: usize,
}

pub fn default_diagnostics_output_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        let downloads = PathBuf::from(home).join("Downloads");
        if downloads.is_dir() {
            return downloads;
        }
    }
    std::env::temp_dir().join("grammatical-analysis")
}

pub fn export_diagnostics_to_path(
    state: &AppState,
    log_dir: &Path,
    dest_zip: &Path,
    req: &DiagnosticsExportRequest,
) -> Result<DiagnosticsExportResult, String> {
    if let Some(parent) = dest_zip.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("create output dir failed: {e}"))?;
        }
    }

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let sqlite_quick_check = match state.storage.quick_check() {
        Ok(()) => "ok".to_string(),
        Err(err) => redact_sensitive_text(&err.to_string()),
    };
    let providers: Vec<DiagnosticsProviderSummary> = state
        .storage
        .list_providers()
        .unwrap_or_default()
        .into_iter()
        .map(|p| match p {
            crate::domain::types::ProviderConfig::Ollama { id, model, .. } => {
                DiagnosticsProviderSummary {
                    id,
                    kind: "ollama".into(),
                    model,
                    has_api_key_ref: false,
                }
            }
            crate::domain::types::ProviderConfig::OpenaiCompatible {
                id,
                model,
                api_key_ref,
                ..
            } => DiagnosticsProviderSummary {
                id,
                kind: "openai-compatible".into(),
                model,
                has_api_key_ref: !api_key_ref.trim().is_empty(),
            },
            crate::domain::types::ProviderConfig::Anthropic {
                id,
                model,
                api_key_ref,
                ..
            } => DiagnosticsProviderSummary {
                id,
                kind: "anthropic".into(),
                model,
                has_api_key_ref: !api_key_ref.trim().is_empty(),
            },
        })
        .collect();
    let imported_dictionary_count = state
        .storage
        .list_imported_dictionaries()
        .map(|v| v.len())
        .unwrap_or(0);

    let summary = DiagnosticsSummary {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        exported_at_unix_secs: now_secs,
        sqlite_quick_check,
        recovery_notice: state.storage.recovery_notice(),
        provider_count: providers.len(),
        providers,
        imported_dictionary_count,
    };
    let summary_json = serde_json::to_string_pretty(&summary)
        .map_err(|e| format!("serialize diagnostics summary failed: {e}"))?;

    let file = File::create(dest_zip).map_err(|e| format!("create diagnostics zip failed: {e}"))?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

    zip.start_file("summary.json", options)
        .map_err(|e| format!("write summary.json header failed: {e}"))?;
    zip.write_all(redact_sensitive_text(&summary_json).as_bytes())
        .map_err(|e| format!("write summary.json failed: {e}"))?;

    let mut included_log_files = 0usize;
    if let Ok(entries) = fs::read_dir(log_dir) {
        let mut log_paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.contains(".log"))
            })
            .collect();
        log_paths.sort();
        for path in log_paths {
            if let Ok(raw) = fs::read_to_string(&path) {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("app.log");
                let scrubbed = redact_sensitive_text(&raw);
                zip.start_file(format!("logs/{name}"), options)
                    .map_err(|e| format!("write log header failed: {e}"))?;
                zip.write_all(scrubbed.as_bytes())
                    .map_err(|e| format!("write log body failed: {e}"))?;
                included_log_files += 1;
            }
        }
    }

    let mut included_failing_sentence = false;
    if req.include_last_failing_sentence {
        if let Some(sentence) = req
            .last_failing_sentence
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            zip.start_file("last-failing-sentence.txt", options)
                .map_err(|e| format!("write failing sentence header failed: {e}"))?;
            zip.write_all(redact_sensitive_text(sentence).as_bytes())
                .map_err(|e| format!("write failing sentence body failed: {e}"))?;
            included_failing_sentence = true;
        }
    }

    zip.finish()
        .map_err(|e| format!("finalize diagnostics zip failed: {e}"))?;
    let size_bytes = fs::metadata(dest_zip).map(|m| m.len()).unwrap_or(0);

    Ok(DiagnosticsExportResult {
        zip_path: dest_zip.to_string_lossy().into_owned(),
        included_log_files,
        included_failing_sentence,
        size_bytes,
    })
}

pub fn export_diagnostics_bundle(
    state: &AppState,
    req: &DiagnosticsExportRequest,
) -> Result<DiagnosticsExportResult, String> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let dest = default_diagnostics_output_dir()
        .join(format!("grammatical-analysis-diagnostics-{ts}.zip"));
    export_diagnostics_to_path(state, &active_log_dir(), &dest, req)
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::sync::Arc;

    use zip::ZipArchive;

    use super::*;
    use crate::storage::{HistoryEntryInput, Storage};

    #[test]
    fn exported_diagnostics_zip_contains_zero_api_keys_or_user_prose_by_default() {
        let dir = std::env::temp_dir().join(format!(
            "ga-diag-export-test-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let log_dir = dir.join("logs");
        fs::create_dir_all(&log_dir).unwrap();
        fs::write(
            log_dir.join("grammatical-analysis.log"),
            "warn provider=openai Bearer sk-proj-SECRETTOKEN999999999\n",
        )
        .unwrap();

        let storage = Arc::new(Storage::open_in_memory().unwrap());
        storage
            .save_history(&HistoryEntryInput {
                source_text: "Confidential user sentence about quarterly earnings.".into(),
                provider_id: "openai".into(),
                action_id: "analyze".into(),
                raw_json: "{}".into(),
                latency_ms: 12,
            })
            .unwrap();
        let state = AppState::new(storage);
        let zip_path = dir.join("diag.zip");

        let res = export_diagnostics_to_path(
            &state,
            &log_dir,
            &zip_path,
            &DiagnosticsExportRequest {
                include_last_failing_sentence: false,
                last_failing_sentence: Some("Should not be exported unless opted in.".into()),
            },
        )
        .unwrap();
        assert_eq!(res.included_log_files, 1);
        assert!(!res.included_failing_sentence);

        let mut archive = ZipArchive::new(File::open(&zip_path).unwrap()).unwrap();
        let mut combined = String::new();
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).unwrap();
            assert_ne!(entry.name().unwrap().as_ref(), "last-failing-sentence.txt");
            let mut buf = String::new();
            entry.read_to_string(&mut buf).unwrap();
            combined.push_str(&buf);
        }
        assert!(!combined.contains("sk-proj-SECRETTOKEN"));
        assert!(!combined.contains("Confidential user sentence"));
        assert!(!combined.contains("Should not be exported"));
        assert!(combined.contains("[REDACTED]"));

        // Opt-in case includes last-failing-sentence.txt.
        let zip_opt_in = dir.join("diag-opt-in.zip");
        let res2 = export_diagnostics_to_path(
            &state,
            &log_dir,
            &zip_opt_in,
            &DiagnosticsExportRequest {
                include_last_failing_sentence: true,
                last_failing_sentence: Some("Opt-in failing sentence.".into()),
            },
        )
        .unwrap();
        assert!(res2.included_failing_sentence);
        let mut archive2 = ZipArchive::new(File::open(&zip_opt_in).unwrap()).unwrap();
        let mut entry = archive2.by_name("last-failing-sentence.txt").unwrap();
        let mut text = String::new();
        entry.read_to_string(&mut text).unwrap();
        assert_eq!(text, "Opt-in failing sentence.");

        let _ = fs::remove_dir_all(&dir);
    }
}
