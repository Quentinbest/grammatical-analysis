mod assets;
mod index;
mod lzo;
mod parser;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::DictError;
use crate::storage::{ImportedDictRecord, Storage};

pub use assets::{
    group_dropped_mdx_files, guess_mime_type, normalize_mdd_key, pair_dropped_mdx_files,
    strip_mdict_html_to_plain_text, GroupedMdictPaths,
};
use assets::read_sibling_mdx_asset;
use index::{build_sqlite_index_with_progress, mdd_index_path, SqliteMdictReader};
use parser::{parse_mdict_bytes, parse_mdict_file};

pub fn fuzz_parse_mdict_bytes(data: &[u8]) -> Result<usize, DictError> {
    parse_mdict_bytes(data).map(|parsed| parsed.entries.len())
}

static IMPORT_SEQ: AtomicU64 = AtomicU64::new(1);

pub const MDX_IMPORT_PROGRESS_EVENT: &str = "dict://mdx-import-progress";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MdxImportProgress {
    pub stage: String,
    pub message: String,
    pub percent: u8,
    pub current: u64,
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MdictEntryPayload {
    pub dict_id: String,
    pub headword: String,
    pub html: String,
}

struct LoadedMdict {
    record: ImportedDictRecord,
    mdx: Mutex<SqliteMdictReader>,
    mdd: Option<Mutex<SqliteMdictReader>>,
}

pub struct MdictRegistry {
    index_dir: PathBuf,
    loaded: RwLock<HashMap<String, LoadedMdict>>,
    load_errors: RwLock<HashMap<String, String>>,
}

impl MdictRegistry {
    pub fn new(index_dir: PathBuf) -> Self {
        Self {
            index_dir,
            loaded: RwLock::new(HashMap::new()),
            load_errors: RwLock::new(HashMap::new()),
        }
    }

    pub fn load_from_storage(&self, storage: &Storage) -> Result<(), DictError> {
        let records = storage
            .list_imported_dictionaries()
            .map_err(|e| DictError::InvalidDatabase(e.to_string()))?;
        let mut map = HashMap::new();
        let mut errors = HashMap::new();
        for rec in records {
            if rec.kind != "mdict" || !rec.enabled {
                continue;
            }
            let rec_id = rec.id.clone();
            let rec_path = rec.mdx_path.clone();
            match open_loaded_mdict(rec) {
                Ok(loaded) => {
                    map.insert(loaded.record.id.clone(), loaded);
                }
                Err(err) => {
                    errors.insert(rec_id, format!("无法读取词典文件 {rec_path}（{err}）"));
                }
            }
        }
        let mut guard = self.loaded.write().map_err(|_| DictError::LockPoisoned)?;
        *guard = map;
        let mut err_guard = self
            .load_errors
            .write()
            .map_err(|_| DictError::LockPoisoned)?;
        *err_guard = errors;
        Ok(())
    }

    pub fn import_mdx(
        &self,
        storage: &Storage,
        mdx_path: &Path,
        explicit_mdd_path: Option<&Path>,
    ) -> Result<ImportedDictRecord, DictError> {
        self.import_mdx_with_progress(storage, mdx_path, explicit_mdd_path, |_| {})
    }

    pub fn import_mdx_with_progress<F>(
        &self,
        storage: &Storage,
        mdx_path: &Path,
        explicit_mdd_path: Option<&Path>,
        mut on_progress: F,
    ) -> Result<ImportedDictRecord, DictError>
    where
        F: FnMut(MdxImportProgress),
    {
        if !mdx_path.is_file() {
            return Err(DictError::InvalidDatabase(format!(
                "MDX file not found: {}",
                mdx_path.display()
            )));
        }
        std::fs::create_dir_all(&self.index_dir)?;

        let file_label = mdx_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("dictionary.mdx")
            .to_string();

        on_progress(MdxImportProgress {
            stage: "parsing-mdx".into(),
            message: format!("正在解析 {file_label} 词头结构…"),
            percent: 5,
            current: 0,
            total: 0,
        });

        let parsed_mdx = parse_mdict_file(mdx_path)?;
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let now = (now_ms / 1000) as i64;
        let seq = IMPORT_SEQ.fetch_add(1, Ordering::Relaxed);
        let stem = mdx_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("dict");
        let slug_raw: String = stem
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect();
        let slug = slug_raw.trim_matches('-');
        let safe_slug = if slug.is_empty() { "dict" } else { slug };
        let dict_id = format!("mdx-{safe_slug}-{now_ms}-{seq}");

        let sibling_mdd = mdx_path.with_extension("mdd");
        let resolved_mdd = explicit_mdd_path
            .filter(|p| p.is_file())
            .map(Path::to_path_buf)
            .or_else(|| sibling_mdd.is_file().then_some(sibling_mdd));
        let has_mdd = resolved_mdd.is_some();

        let idx_path = self.index_dir.join(format!("{dict_id}.mdx.idx.sqlite"));
        let mdx_end_pct = if has_mdd { 65 } else { 95 };
        build_sqlite_index_with_progress(
            &parsed_mdx,
            &idx_path,
            "indexing-mdx",
            &format!("正在构建 {file_label} 词头索引…"),
            15,
            mdx_end_pct,
            &mut on_progress,
        )?;

        if let Some(ref mdd_file) = resolved_mdd {
            let mdd_label = mdd_file
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("resources.mdd")
                .to_string();
            on_progress(MdxImportProgress {
                stage: "parsing-mdd".into(),
                message: format!("正在解析伴随资源 {mdd_label}…"),
                percent: 70,
                current: 0,
                total: 0,
            });
            let parsed_mdd = parse_mdict_file(mdd_file)?;
            let mdd_idx = mdd_index_path(&idx_path);
            build_sqlite_index_with_progress(
                &parsed_mdd,
                &mdd_idx,
                "indexing-mdd",
                &format!("正在构建 {mdd_label} 资源索引…"),
                75,
                95,
                &mut on_progress,
            )?;
        }

        let raw_title = parsed_mdx.title.trim();
        let title = if raw_title.is_empty()
            || raw_title.eq_ignore_ascii_case("title (no html code allowed)")
        {
            stem.to_string()
        } else {
            raw_title.to_string()
        };

        let record = ImportedDictRecord {
            id: dict_id.clone(),
            kind: "mdict".into(),
            title: title.clone(),
            mdx_path: mdx_path.to_string_lossy().into_owned(),
            mdd_path: resolved_mdd.map(|p| p.to_string_lossy().into_owned()),
            idx_path: idx_path.to_string_lossy().into_owned(),
            entry_count: parsed_mdx.entries.len() as u64,
            enabled: true,
            sort_order: 0,
            created_at: now,
        };

        storage
            .upsert_imported_dictionary(&record)
            .map_err(|e| DictError::InvalidDatabase(e.to_string()))?;

        let loaded = open_loaded_mdict(record.clone())?;
        let mut guard = self.loaded.write().map_err(|_| DictError::LockPoisoned)?;
        guard.insert(dict_id.clone(), loaded);
        if let Ok(mut err_guard) = self.load_errors.write() {
            err_guard.remove(&dict_id);
        }

        on_progress(MdxImportProgress {
            stage: "done".into(),
            message: format!("已安装 {title}（{} 词条）", record.entry_count),
            percent: 100,
            current: record.entry_count,
            total: record.entry_count,
        });
        Ok(record)
    }

    pub fn attach_mdd_with_progress<F>(
        &self,
        storage: &Storage,
        mdd_path: &Path,
        mut on_progress: F,
    ) -> Result<ImportedDictRecord, DictError>
    where
        F: FnMut(MdxImportProgress),
    {
        if !mdd_path.is_file() {
            return Err(DictError::InvalidDatabase(format!(
                "MDD file not found: {}",
                mdd_path.display()
            )));
        }
        let mdd_stem = mdd_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let mdd_base_stem = mdd_stem
            .rsplit_once('.')
            .filter(|(_, suffix)| suffix.chars().all(|c| c.is_ascii_digit()))
            .map(|(prefix, _)| prefix.to_string())
            .unwrap_or_else(|| mdd_stem.clone());

        let existing = storage
            .list_imported_dictionaries()
            .map_err(|e| DictError::InvalidDatabase(e.to_string()))?;
        let target = existing
            .into_iter()
            .filter(|r| r.kind == "mdict")
            .find(|r| {
                let mdx_stem = Path::new(&r.mdx_path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                mdx_stem == mdd_stem || mdx_stem == mdd_base_stem
            })
            .ok_or_else(|| {
                DictError::InvalidDatabase(format!(
                    "未找到与 {} 对应的已导入 .mdx 词典，请先导入同名 .mdx 文件",
                    mdd_path.file_name().and_then(|s| s.to_str()).unwrap_or(".mdd")
                ))
            })?;

        let mdd_label = mdd_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("resources.mdd")
            .to_string();
        on_progress(MdxImportProgress {
            stage: "parsing-mdd".into(),
            message: format!("正在解析资源包 {mdd_label}…"),
            percent: 10,
            current: 0,
            total: 0,
        });

        let parsed_mdd = parse_mdict_file(mdd_path)?;
        let mdd_idx = mdd_index_path(Path::new(&target.idx_path));
        build_sqlite_index_with_progress(
            &parsed_mdd,
            &mdd_idx,
            "indexing-mdd",
            &format!("正在构建 {mdd_label} 资源索引…"),
            20,
            95,
            &mut on_progress,
        )?;

        let mut updated = target;
        updated.mdd_path = Some(mdd_path.to_string_lossy().into_owned());
        storage
            .upsert_imported_dictionary(&updated)
            .map_err(|e| DictError::InvalidDatabase(e.to_string()))?;

        let loaded = open_loaded_mdict(updated.clone())?;
        let mut guard = self.loaded.write().map_err(|_| DictError::LockPoisoned)?;
        guard.insert(updated.id.clone(), loaded);
        if let Ok(mut err_guard) = self.load_errors.write() {
            err_guard.remove(&updated.id);
        }

        on_progress(MdxImportProgress {
            stage: "done".into(),
            message: format!(
                "已为 {} 关联资源包 {mdd_label}（{} 项资源）",
                updated.title,
                parsed_mdd.entries.len()
            ),
            percent: 100,
            current: parsed_mdd.entries.len() as u64,
            total: parsed_mdd.entries.len() as u64,
        });
        Ok(updated)
    }

    pub fn remove(&self, storage: &Storage, dict_id: &str) -> Result<bool, DictError> {
        {
            let mut guard = self.loaded.write().map_err(|_| DictError::LockPoisoned)?;
            guard.remove(dict_id);
        }
        if let Ok(mut err_guard) = self.load_errors.write() {
            err_guard.remove(dict_id);
        }
        let removed = storage
            .delete_imported_dictionary(dict_id)
            .map_err(|e| DictError::InvalidDatabase(e.to_string()))?;
        if let Some(rec) = removed {
            let idx = PathBuf::from(&rec.idx_path);
            let _ = std::fs::remove_file(&idx);
            let _ = std::fs::remove_file(mdd_index_path(&idx));
            Ok(true)
        } else {
            Ok(false)
        }
    }

    pub fn lookup_entry(
        &self,
        dict_id: &str,
        word: &str,
    ) -> Result<Option<MdictEntryPayload>, DictError> {
        self.lookup_entry_with_lemmas(dict_id, word, &[])
    }

    pub fn lookup_entry_with_lemmas(
        &self,
        dict_id: &str,
        word: &str,
        extra_lemmas: &[String],
    ) -> Result<Option<MdictEntryPayload>, DictError> {
        let trimmed = word.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let guard = self.loaded.read().map_err(|_| DictError::LockPoisoned)?;
        let Some(entry) = guard.get(dict_id) else {
            if let Ok(err_guard) = self.load_errors.read() {
                if let Some(msg) = err_guard.get(dict_id) {
                    return Err(DictError::InvalidDatabase(msg.clone()));
                }
            }
            return Ok(None);
        };
        let mut reader = entry.mdx.lock().map_err(|_| DictError::LockPoisoned)?;
        if let Some((headword, html)) = reader.lookup_html_with_redirect(trimmed)? {
            return Ok(Some(MdictEntryPayload {
                dict_id: dict_id.to_string(),
                headword,
                html,
            }));
        }
        let mut candidates: Vec<String> = Vec::new();
        for c in extra_lemmas {
            let lower = c.trim().to_ascii_lowercase();
            if !lower.is_empty() && !candidates.contains(&lower) {
                candidates.push(lower);
            }
        }
        for c in super::morphology::generate_lemma_candidates(trimmed) {
            if !candidates.contains(&c) {
                candidates.push(c);
            }
        }
        for candidate in candidates {
            if let Some((headword, html)) = reader.lookup_html_with_redirect(&candidate)? {
                return Ok(Some(MdictEntryPayload {
                    dict_id: dict_id.to_string(),
                    headword,
                    html,
                }));
            }
        }
        Ok(None)
    }

    pub fn lookup_first_enabled_plain_text(
        &self,
        word: &str,
        max_chars: usize,
    ) -> Result<Option<(String, String)>, DictError> {
        let trimmed = word.trim();
        if trimmed.is_empty() || max_chars == 0 {
            return Ok(None);
        }
        let guard = self.loaded.read().map_err(|_| DictError::LockPoisoned)?;
        let mut enabled: Vec<&LoadedMdict> = guard
            .values()
            .filter(|entry| entry.record.enabled)
            .collect();
        enabled.sort_by(|a, b| {
            a.record
                .sort_order
                .cmp(&b.record.sort_order)
                .then_with(|| a.record.created_at.cmp(&b.record.created_at))
                .then_with(|| a.record.id.cmp(&b.record.id))
        });

        let lemma_candidates = super::morphology::generate_lemma_candidates(trimmed);
        for entry in enabled {
            let mut reader = entry.mdx.lock().map_err(|_| DictError::LockPoisoned)?;
            let mut found = reader.lookup_html_with_redirect(trimmed)?;
            if found.is_none() {
                for candidate in &lemma_candidates {
                    if let Some(hit) = reader.lookup_html_with_redirect(candidate)? {
                        found = Some(hit);
                        break;
                    }
                }
            }
            if let Some((headword, html)) = found {
                let plain = strip_mdict_html_to_plain_text(&html, Some(&headword));
                if !plain.is_empty() {
                    let truncated: String = plain.chars().take(max_chars).collect();
                    return Ok(Some((entry.record.title.clone(), truncated)));
                }
            }
        }
        Ok(None)
    }

    pub fn read_mdd_asset(
        &self,
        dict_id: &str,
        asset_path: &str,
    ) -> Result<Option<(Vec<u8>, &'static str)>, DictError> {
        let guard = self.loaded.read().map_err(|_| DictError::LockPoisoned)?;
        let Some(entry) = guard.get(dict_id) else {
            if let Ok(err_guard) = self.load_errors.read() {
                if let Some(msg) = err_guard.get(dict_id) {
                    return Err(DictError::InvalidDatabase(msg.clone()));
                }
            }
            return Ok(None);
        };
        let mime = guess_mime_type(asset_path);
        if let Some(ref mdd_mutex) = entry.mdd {
            let mut reader = mdd_mutex.lock().map_err(|_| DictError::LockPoisoned)?;
            let normalized = normalize_mdd_key(asset_path);
            let bytes = match reader.read_raw(&normalized)? {
                Some(b) => Some(b),
                None => reader.read_raw(normalized.trim_start_matches('\\'))?,
            };
            if let Some(b) = bytes {
                return Ok(Some((b, mime)));
            }
        }
        if let Some(bytes) = read_sibling_mdx_asset(Path::new(&entry.record.mdx_path), asset_path) {
            return Ok(Some((bytes, mime)));
        }
        Ok(None)
    }
}

fn open_loaded_mdict(record: ImportedDictRecord) -> Result<LoadedMdict, DictError> {
    let mdx_reader =
        SqliteMdictReader::open(Path::new(&record.mdx_path), Path::new(&record.idx_path))?;
    let mdd_reader = if let Some(ref mdd_path) = record.mdd_path {
        let mdd_idx = mdd_index_path(Path::new(&record.idx_path));
        if Path::new(mdd_path).is_file() && mdd_idx.is_file() {
            SqliteMdictReader::open(Path::new(mdd_path), &mdd_idx)
                .ok()
                .map(Mutex::new)
        } else {
            None
        }
    } else {
        None
    };
    Ok(LoadedMdict {
        record,
        mdx: Mutex::new(mdx_reader),
        mdd: mdd_reader,
    })
}

#[cfg(test)]
mod tests;
