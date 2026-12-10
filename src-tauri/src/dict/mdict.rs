use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use flate2::read::ZlibDecoder;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::DictError;
use crate::storage::{ImportedDictRecord, Storage};

const RECORD_LRU_CAPACITY: usize = 8;
const MAX_REDIRECT_DEPTH: usize = 4;
const PROGRESS_BATCH_STEP: usize = 4_096;
const MAX_MDICT_SECTION_BYTES: u64 = 512 * 1024 * 1024;
const MAX_PREALLOC_ITEMS: usize = 65_536;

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

pub struct GroupedMdictPaths {
    pub mdx_pairs: Vec<(PathBuf, Option<PathBuf>)>,
    pub standalone_mdds: Vec<PathBuf>,
}

pub fn group_dropped_mdx_files(paths: &[String]) -> GroupedMdictPaths {
    let mut mdx_files: Vec<PathBuf> = Vec::new();
    let mut mdd_files: Vec<PathBuf> = Vec::new();

    for raw in paths {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let path = PathBuf::from(trimmed);
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext == "mdx" {
            mdx_files.push(path);
        } else if ext == "mdd" {
            mdd_files.push(path);
        }
    }

    let mut used_mdds: HashMap<String, PathBuf> = HashMap::new();
    for mdd in &mdd_files {
        if let Some(stem) = mdd.file_stem().and_then(|s| s.to_str()) {
            used_mdds.insert(stem.to_ascii_lowercase(), mdd.clone());
        }
    }

    let mut matched_stems = std::collections::HashSet::new();
    let mdx_pairs: Vec<(PathBuf, Option<PathBuf>)> = mdx_files
        .into_iter()
        .map(|mdx| {
            let stem_key = mdx
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            let paired_mdd = used_mdds.get(&stem_key).cloned();
            if paired_mdd.is_some() {
                matched_stems.insert(stem_key);
            }
            (mdx, paired_mdd)
        })
        .collect();

    let standalone_mdds = mdd_files
        .into_iter()
        .filter(|mdd| {
            let stem = mdd
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            !matched_stems.contains(&stem)
        })
        .collect();

    GroupedMdictPaths {
        mdx_pairs,
        standalone_mdds,
    }
}

pub fn pair_dropped_mdx_files(paths: &[String]) -> Vec<(PathBuf, Option<PathBuf>)> {
    group_dropped_mdx_files(paths).mdx_pairs
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MdictEntryPayload {
    pub dict_id: String,
    pub headword: String,
    pub html: String,
}

#[derive(Clone, Debug)]
struct RecordBlockMeta {
    comp_offset: u64,
    comp_size: u64,
    decomp_offset: u64,
    decomp_size: u64,
}

struct ParsedMdict {
    title: String,
    is_utf16: bool,
    entries: Vec<(String, u64, u64)>,
    record_blocks: Vec<RecordBlockMeta>,
}

struct SqliteMdictReader {
    file: File,
    conn: Connection,
    is_utf16: bool,
    record_blocks: Vec<RecordBlockMeta>,
    lru_order: VecDeque<usize>,
    lru_map: HashMap<usize, Vec<u8>>,
}

struct LoadedMdict {
    record: ImportedDictRecord,
    mdx: Mutex<SqliteMdictReader>,
    mdd: Option<Mutex<SqliteMdictReader>>,
}

pub struct MdictRegistry {
    index_dir: PathBuf,
    loaded: RwLock<HashMap<String, LoadedMdict>>,
}

impl MdictRegistry {
    pub fn new(index_dir: PathBuf) -> Self {
        Self {
            index_dir,
            loaded: RwLock::new(HashMap::new()),
        }
    }

    pub fn load_from_storage(&self, storage: &Storage) -> Result<(), DictError> {
        let records = storage
            .list_imported_dictionaries()
            .map_err(|e| DictError::InvalidDatabase(e.to_string()))?;
        let mut map = HashMap::new();
        for rec in records {
            if rec.kind != "mdict" || !rec.enabled {
                continue;
            }
            if let Ok(loaded) = open_loaded_mdict(rec) {
                map.insert(loaded.record.id.clone(), loaded);
            }
        }
        let mut guard = self.loaded.write().map_err(|_| DictError::LockPoisoned)?;
        *guard = map;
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
            .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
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
        guard.insert(dict_id, loaded);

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
        let trimmed = word.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let guard = self.loaded.read().map_err(|_| DictError::LockPoisoned)?;
        let Some(entry) = guard.get(dict_id) else {
            return Ok(None);
        };
        let mut reader = entry.mdx.lock().map_err(|_| DictError::LockPoisoned)?;
        let Some((headword, html)) = reader.lookup_html_with_redirect(trimmed)? else {
            return Ok(None);
        };
        Ok(Some(MdictEntryPayload {
            dict_id: dict_id.to_string(),
            headword,
            html,
        }))
    }

    pub fn read_mdd_asset(
        &self,
        dict_id: &str,
        asset_path: &str,
    ) -> Result<Option<(Vec<u8>, &'static str)>, DictError> {
        let guard = self.loaded.read().map_err(|_| DictError::LockPoisoned)?;
        let Some(entry) = guard.get(dict_id) else {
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

fn mdd_index_path(mdx_idx_path: &Path) -> PathBuf {
    let mut s = mdx_idx_path.to_string_lossy().into_owned();
    if let Some(prefix) = s.strip_suffix(".mdx.idx.sqlite") {
        s = format!("{prefix}.mdd.idx.sqlite");
    } else {
        s.push_str(".mdd.sqlite");
    }
    PathBuf::from(s)
}

fn open_loaded_mdict(record: ImportedDictRecord) -> Result<LoadedMdict, DictError> {
    let mdx_reader = SqliteMdictReader::open(Path::new(&record.mdx_path), Path::new(&record.idx_path))?;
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

fn is_allowed_sibling_asset_ext(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "css"
            | "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "svg"
            | "webp"
            | "bmp"
            | "ico"
            | "mp3"
            | "wav"
            | "ogg"
            | "spx"
            | "m4a"
            | "woff"
            | "woff2"
            | "ttf"
            | "otf"
            | "eot"
    )
}

fn read_sibling_mdx_asset(mdx_path: &Path, asset_path: &str) -> Option<Vec<u8>> {
    let parent = mdx_path.parent()?;
    let canonical_parent = std::fs::canonicalize(parent).ok()?;
    let clean_rel = asset_path
        .split('?')
        .next()
        .unwrap_or(asset_path)
        .trim()
        .replace('\\', "/");
    let mut trimmed = clean_rel.as_str();
    loop {
        if let Some(rest) = trimmed.strip_prefix('/') {
            trimmed = rest;
        } else if let Some(rest) = trimmed.strip_prefix("./") {
            trimmed = rest;
        } else {
            break;
        }
    }
    if trimmed.is_empty() || trimmed.contains("..") {
        return None;
    }
    let candidate = canonical_parent.join(trimmed);
    let canonical_candidate = std::fs::canonicalize(&candidate).ok()?;
    if !canonical_candidate.starts_with(&canonical_parent)
        || !canonical_candidate.is_file()
        || !is_allowed_sibling_asset_ext(&canonical_candidate)
    {
        return None;
    }
    std::fs::read(&canonical_candidate).ok()
}

pub fn normalize_mdd_key(asset_path: &str) -> String {
    let cleaned = asset_path
        .split('?')
        .next()
        .unwrap_or(asset_path)
        .trim()
        .replace('/', "\\");
    let mut normalized = cleaned.as_str();
    loop {
        if let Some(rest) = normalized.strip_prefix('\\') {
            normalized = rest;
        } else if let Some(rest) = normalized.strip_prefix(".\\") {
            normalized = rest;
        } else {
            break;
        }
    }
    let lower = normalized.to_ascii_lowercase();
    format!("\\{lower}")
}

pub fn guess_mime_type(path: &str) -> &'static str {
    let clean = path.split('?').next().unwrap_or(path);
    let ext = Path::new(clean)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "css" => "text/css; charset=utf-8",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "spx" => "audio/ogg",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        _ => "application/octet-stream",
    }
}

impl SqliteMdictReader {
    fn open(data_path: &Path, idx_path: &Path) -> Result<Self, DictError> {
        let file = File::open(data_path)?;
        let conn = Connection::open_with_flags(
            idx_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.execute_batch("PRAGMA query_only = ON; PRAGMA cache_size = -1000;")?;

        let record_blocks = {
            let mut stmt = conn.prepare(
                "SELECT comp_offset, comp_size, decomp_offset, decomp_size
                 FROM record_blocks ORDER BY block_idx ASC",
            )?;
            let rows = stmt
                .query_map([], |r| {
                    Ok(RecordBlockMeta {
                        comp_offset: r.get::<_, i64>(0)? as u64,
                        comp_size: r.get::<_, i64>(1)? as u64,
                        decomp_offset: r.get::<_, i64>(2)? as u64,
                        decomp_size: r.get::<_, i64>(3)? as u64,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        };

        let is_utf16 = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'is_utf16'",
                [],
                |r| r.get::<_, String>(0),
            )
            .ok()
            .is_some_and(|v| v == "1");

        Ok(Self {
            file,
            conn,
            is_utf16,
            record_blocks,
            lru_order: VecDeque::with_capacity(RECORD_LRU_CAPACITY),
            lru_map: HashMap::with_capacity(RECORD_LRU_CAPACITY),
        })
    }

    fn read_slice_at(&mut self, rec_off: u64, rec_len: u64) -> Result<Vec<u8>, DictError> {
        let mut remaining = rec_len as usize;
        if remaining == 0 {
            return Ok(Vec::new());
        }
        let mut cur_off = rec_off;
        let mut out = Vec::with_capacity(remaining);
        let mut blk_idx = self
            .record_blocks
            .partition_point(|b| b.decomp_offset + b.decomp_size <= cur_off);

        while remaining > 0 && blk_idx < self.record_blocks.len() {
            let blk = self.record_blocks[blk_idx].clone();
            if !self.lru_map.contains_key(&blk_idx) {
                self.file.seek(SeekFrom::Start(blk.comp_offset))?;
                let mut comp_buf = vec![0u8; blk.comp_size as usize];
                self.file.read_exact(&mut comp_buf)?;
                let decomp = decompress_mdict_block(&comp_buf)?;
                if self.lru_order.len() >= RECORD_LRU_CAPACITY {
                    if let Some(evict) = self.lru_order.pop_front() {
                        self.lru_map.remove(&evict);
                    }
                }
                self.lru_order.push_back(blk_idx);
                self.lru_map.insert(blk_idx, decomp);
            }
            let data = &self.lru_map[&blk_idx];
            let local_off = cur_off.saturating_sub(blk.decomp_offset) as usize;
            if local_off >= data.len() {
                break;
            }
            let avail = data.len() - local_off;
            let take = remaining.min(avail);
            out.extend_from_slice(&data[local_off..local_off + take]);
            remaining -= take;
            cur_off += take as u64;
            blk_idx += 1;
        }
        Ok(out)
    }

    fn read_raw(&mut self, key_lower: &str) -> Result<Option<Vec<u8>>, DictError> {
        let row: Option<(u64, u64)> = self
            .conn
            .query_row(
                "SELECT rec_offset, rec_len FROM entries WHERE key_lower = ?1 LIMIT 1",
                params![key_lower],
                |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as u64)),
            )
            .optional()?;
        let Some((rec_off, rec_len)) = row else {
            return Ok(None);
        };
        Ok(Some(self.read_slice_at(rec_off, rec_len)?))
    }

    fn read_all_raw(&mut self, key_lower: &str) -> Result<Vec<Vec<u8>>, DictError> {
        let offsets: Vec<(u64, u64)> = {
            let mut stmt = self
                .conn
                .prepare("SELECT rec_offset, rec_len FROM entries WHERE key_lower = ?1")?;
            let rows = stmt
                .query_map(params![key_lower], |r| {
                    Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as u64))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        };
        let mut out = Vec::with_capacity(offsets.len());
        for (rec_off, rec_len) in offsets {
            out.push(self.read_slice_at(rec_off, rec_len)?);
        }
        Ok(out)
    }

    fn decode_record_text(&self, mut raw: Vec<u8>) -> String {
        if self.is_utf16 {
            while raw.len() >= 2 && raw[raw.len() - 2] == 0 && raw[raw.len() - 1] == 0 {
                raw.truncate(raw.len() - 2);
            }
            let units: Vec<u16> = raw
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&units)
        } else {
            while raw.last() == Some(&0) {
                raw.pop();
            }
            String::from_utf8_lossy(&raw).into_owned()
        }
    }

    fn lookup_html_with_redirect(&mut self, word: &str) -> Result<Option<(String, String)>, DictError> {
        let mut current = word.trim().to_ascii_lowercase();
        for _ in 0..MAX_REDIRECT_DEPTH {
            let records = self.read_all_raw(&current)?;
            if records.is_empty() {
                return Ok(None);
            }
            let mut html_parts = Vec::new();
            let mut redirect_target: Option<String> = None;
            for raw in records {
                let text = self.decode_record_text(raw);
                if let Some(target) = text.trim().strip_prefix("@@@LINK=") {
                    let next = target
                        .split('#')
                        .next()
                        .unwrap_or(target)
                        .trim()
                        .to_ascii_lowercase();
                    if !next.is_empty() && next != current && redirect_target.is_none() {
                        redirect_target = Some(next);
                    }
                } else if !text.trim().is_empty() {
                    html_parts.push(text);
                }
            }
            if !html_parts.is_empty() {
                return Ok(Some((current, html_parts.join("<hr class=\"mdx-entry-sep\"/>"))));
            }
            if let Some(next) = redirect_target {
                current = next;
                continue;
            }
            return Ok(None);
        }
        Ok(None)
    }
}

fn build_sqlite_index_with_progress<F>(
    parsed: &ParsedMdict,
    idx_path: &Path,
    stage: &str,
    message: &str,
    start_pct: u8,
    end_pct: u8,
    on_progress: &mut F,
) -> Result<(), DictError>
where
    F: FnMut(MdxImportProgress),
{
    let _ = std::fs::remove_file(idx_path);
    let mut conn = Connection::open(idx_path)?;
    conn.execute_batch(
        "PRAGMA journal_mode = OFF;
         PRAGMA synchronous = OFF;
         PRAGMA temp_store = MEMORY;
         CREATE TABLE entries (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             key_lower TEXT NOT NULL,
             rec_offset INTEGER NOT NULL,
             rec_len INTEGER NOT NULL
         );
         CREATE INDEX idx_entries_key_lower ON entries (key_lower);
         CREATE TABLE meta (
             key TEXT PRIMARY KEY NOT NULL,
             value TEXT NOT NULL
         ) WITHOUT ROWID;
         CREATE TABLE record_blocks (
             block_idx INTEGER PRIMARY KEY NOT NULL,
             comp_offset INTEGER NOT NULL,
             comp_size INTEGER NOT NULL,
             decomp_offset INTEGER NOT NULL,
             decomp_size INTEGER NOT NULL
         ) WITHOUT ROWID;",
    )?;

    let total = parsed.entries.len() as u64;
    let span = end_pct.saturating_sub(start_pct) as u64;
    on_progress(MdxImportProgress {
        stage: stage.into(),
        message: message.into(),
        percent: start_pct,
        current: 0,
        total,
    });

    let tx = conn.transaction()?;
    tx.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES ('is_utf16', ?1)",
        params![if parsed.is_utf16 { "1" } else { "0" }],
    )?;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO entries (key_lower, rec_offset, rec_len) VALUES (?1, ?2, ?3)",
        )?;
        for (idx, (k, off, len)) in parsed.entries.iter().enumerate() {
            stmt.execute(params![k, *off as i64, *len as i64])?;
            let done = (idx + 1) as u64;
            if done % (PROGRESS_BATCH_STEP as u64) == 0 || done == total {
                let pct = if total > 0 {
                    start_pct.saturating_add(((done * span) / total) as u8)
                } else {
                    end_pct
                };
                on_progress(MdxImportProgress {
                    stage: stage.into(),
                    message: message.into(),
                    percent: pct.min(end_pct),
                    current: done,
                    total,
                });
            }
        }
    }
    {
        let mut stmt = tx.prepare(
            "INSERT INTO record_blocks (block_idx, comp_offset, comp_size, decomp_offset, decomp_size)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for (i, blk) in parsed.record_blocks.iter().enumerate() {
            stmt.execute(params![
                i as i64,
                blk.comp_offset as i64,
                blk.comp_size as i64,
                blk.decomp_offset as i64,
                blk.decomp_size as i64
            ])?;
        }
    }
    tx.commit()?;
    Ok(())
}

fn checked_section_len(len: u64, remaining: u64, label: &str) -> Result<usize, DictError> {
    if len > remaining || len > MAX_MDICT_SECTION_BYTES {
        return Err(DictError::InvalidDatabase(format!(
            "invalid MDict {label} length"
        )));
    }
    usize::try_from(len)
        .map_err(|_| DictError::InvalidDatabase(format!("invalid MDict {label} length")))
}

fn parse_mdict_file(path: &Path) -> Result<ParsedMdict, DictError> {
    let mut f = File::open(path)?;
    let file_len = f.metadata()?.len();
    let header_len_u64 = read_u32_be(&mut f)? as u64;
    if header_len_u64 == 0
        || header_len_u64 > 4 * 1024 * 1024
        || header_len_u64 > file_len.saturating_sub(8)
    {
        return Err(DictError::InvalidDatabase("invalid MDict header length".into()));
    }
    let header_len = header_len_u64 as usize;
    let mut hdr_bytes = vec![0u8; header_len];
    f.read_exact(&mut hdr_bytes)?;
    let _hdr_adler = read_u32_be(&mut f)?;

    let u16s: Vec<u16> = hdr_bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let header_xml = String::from_utf16_lossy(&u16s);
    let version_str = extract_xml_attr(&header_xml, "GeneratedByEngineVersion")
        .or_else(|| extract_xml_attr(&header_xml, "RequiredEngineVersion"))
        .unwrap_or_else(|| "2.0".into());
    let version_num = version_str.trim().parse::<f32>().unwrap_or(2.0);
    let encrypted_raw = extract_xml_attr(&header_xml, "Encrypted").unwrap_or_else(|| "0".into());
    let encrypted_flags: u32 = match encrypted_raw.trim().to_ascii_lowercase().as_str() {
        "yes" | "true" => 1,
        "no" | "false" | "" => 0,
        other => other.parse::<u32>().unwrap_or(0),
    };
    let is_mdd = path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("mdd"))
        || header_xml.contains("<Library_Data");
    let encoding = extract_xml_attr(&header_xml, "Encoding").unwrap_or_default();
    let title = extract_xml_attr(&header_xml, "Title").unwrap_or_default();
    let is_v2 = version_num >= 2.0;
    let is_utf16 = is_mdd || encoding.to_ascii_uppercase().contains("UTF-16");

    let (num_key_blocks_u64, num_entries_u64, key_index_comp_len_u64, key_blocks_len_u64) =
        if is_v2 {
            let nb = read_u64_be(&mut f)?;
            let ne = read_u64_be(&mut f)?;
            let _kid = read_u64_be(&mut f)?;
            let kic = read_u64_be(&mut f)?;
            let kbl = read_u64_be(&mut f)?;
            let _adler = read_u32_be(&mut f)?;
            (nb, ne, kic, kbl)
        } else {
            let nb = read_u32_be(&mut f)? as u64;
            let ne = read_u32_be(&mut f)? as u64;
            let kil = read_u32_be(&mut f)? as u64;
            let kbl = read_u32_be(&mut f)? as u64;
            (nb, ne, kil, kbl)
        };

    let remaining_after_header = file_len.saturating_sub(f.stream_position()?);
    let key_index_comp_len =
        checked_section_len(key_index_comp_len_u64, remaining_after_header, "key index")?;
    let key_blocks_len = checked_section_len(
        key_blocks_len_u64,
        remaining_after_header.saturating_sub(key_index_comp_len_u64),
        "key blocks",
    )?;
    let num_key_blocks = usize::try_from(num_key_blocks_u64)
        .map_err(|_| DictError::InvalidDatabase("invalid MDict key block count".into()))?;
    let num_entries = usize::try_from(num_entries_u64)
        .map_err(|_| DictError::InvalidDatabase("invalid MDict entry count".into()))?;

    let mut kidx_buf = vec![0u8; key_index_comp_len];
    f.read_exact(&mut kidx_buf)?;
    let kidx_raw = if is_v2 {
        if (encrypted_flags & 2) != 0 && kidx_buf.len() >= 8 {
            let mut key_in = [0u8; 8];
            key_in[..4].copy_from_slice(&kidx_buf[4..8]);
            key_in[4..8].copy_from_slice(&[0x95, 0x36, 0x00, 0x00]);
            let key = ripemd128(&key_in);
            fast_decrypt(&mut kidx_buf[8..], &key);
        }
        decompress_mdict_block(&kidx_buf)?
    } else {
        kidx_buf
    };

    let min_kidx_entry_bytes = if is_v2 { 28usize } else { 14usize };
    if num_key_blocks > kidx_raw.len() / min_kidx_entry_bytes + 1 {
        return Err(DictError::InvalidDatabase("truncated key index count".into()));
    }
    let mut key_block_sizes: Vec<(usize, usize)> =
        Vec::with_capacity(num_key_blocks.min(MAX_PREALLOC_ITEMS));
    let mut pos = 0usize;
    let width = if is_utf16 { 2 } else { 1 };
    for _ in 0..num_key_blocks {
        if is_v2 {
            pos = pos.saturating_add(8);
            if pos + 2 > kidx_raw.len() {
                return Err(DictError::InvalidDatabase("truncated v2 key index".into()));
            }
            let fk_len = u16::from_be_bytes([kidx_raw[pos], kidx_raw[pos + 1]]) as usize;
            pos = pos.saturating_add(2 + (fk_len + 1) * width);
            if pos + 2 > kidx_raw.len() {
                return Err(DictError::InvalidDatabase("truncated v2 key index".into()));
            }
            let lk_len = u16::from_be_bytes([kidx_raw[pos], kidx_raw[pos + 1]]) as usize;
            pos = pos.saturating_add(2 + (lk_len + 1) * width);
            if pos + 16 > kidx_raw.len() {
                return Err(DictError::InvalidDatabase("truncated v2 key index sizes".into()));
            }
            let csz = u64::from_be_bytes(kidx_raw[pos..pos + 8].try_into().unwrap()) as usize;
            let dsz = u64::from_be_bytes(kidx_raw[pos + 8..pos + 16].try_into().unwrap()) as usize;
            pos += 16;
            key_block_sizes.push((csz, dsz));
        } else {
            pos = pos.saturating_add(4);
            if pos + 1 > kidx_raw.len() {
                return Err(DictError::InvalidDatabase("truncated v1.2 key index".into()));
            }
            let fk_len = kidx_raw[pos] as usize;
            pos = pos.saturating_add(1 + fk_len * width);
            if pos + 1 > kidx_raw.len() {
                return Err(DictError::InvalidDatabase("truncated v1.2 key index".into()));
            }
            let lk_len = kidx_raw[pos] as usize;
            pos = pos.saturating_add(1 + lk_len * width);
            if pos + 8 > kidx_raw.len() {
                return Err(DictError::InvalidDatabase("truncated v1.2 key index sizes".into()));
            }
            let csz = u32::from_be_bytes(kidx_raw[pos..pos + 4].try_into().unwrap()) as usize;
            let dsz = u32::from_be_bytes(kidx_raw[pos + 4..pos + 8].try_into().unwrap()) as usize;
            pos += 8;
            key_block_sizes.push((csz, dsz));
        }
    }

    let mut all_kb = vec![0u8; key_blocks_len];
    f.read_exact(&mut all_kb)?;
    let mut raw_entries: Vec<(String, u64)> = Vec::with_capacity(num_entries.min(MAX_PREALLOC_ITEMS));
    let mut kb_off = 0usize;
    for (csz, _) in key_block_sizes {
        if kb_off.checked_add(csz).is_none_or(|end| end > all_kb.len()) {
            return Err(DictError::InvalidDatabase("truncated key block".into()));
        }
        let decomp = decompress_mdict_block(&all_kb[kb_off..kb_off + csz])?;
        kb_off += csz;
        let mut p = 0usize;
        while p < decomp.len() {
            let rec_off = if is_v2 {
                if p + 8 > decomp.len() {
                    break;
                }
                let v = u64::from_be_bytes(decomp[p..p + 8].try_into().unwrap());
                p += 8;
                v
            } else {
                if p + 4 > decomp.len() {
                    break;
                }
                let v = u32::from_be_bytes(decomp[p..p + 4].try_into().unwrap()) as u64;
                p += 4;
                v
            };
            let key_str = if is_utf16 {
                let start = p;
                while p + 1 < decomp.len() && !(decomp[p] == 0 && decomp[p + 1] == 0) {
                    p += 2;
                }
                let units: Vec<u16> = decomp[start..p]
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                p = (p + 2).min(decomp.len());
                String::from_utf16_lossy(&units)
            } else {
                let start = p;
                while p < decomp.len() && decomp[p] != 0 {
                    p += 1;
                }
                let s = String::from_utf8_lossy(&decomp[start..p]).into_owned();
                p = (p + 1).min(decomp.len());
                s
            };
            raw_entries.push((key_str.to_ascii_lowercase(), rec_off));
        }
    }

    let num_rec_blocks_u64 = if is_v2 {
        let nb = read_u64_be(&mut f)?;
        let _ne = read_u64_be(&mut f)?;
        let _ril = read_u64_be(&mut f)?;
        let _rdl = read_u64_be(&mut f)?;
        nb
    } else {
        let nb = read_u32_be(&mut f)? as u64;
        let _ne = read_u32_be(&mut f)?;
        let _ril = read_u32_be(&mut f)?;
        let _rdl = read_u32_be(&mut f)?;
        nb
    };
    let remaining_for_rec_meta = file_len.saturating_sub(f.stream_position()?);
    let rec_entry_bytes = if is_v2 { 16u64 } else { 8u64 };
    if num_rec_blocks_u64 > remaining_for_rec_meta / rec_entry_bytes {
        return Err(DictError::InvalidDatabase("invalid MDict record block count".into()));
    }
    let num_rec_blocks = num_rec_blocks_u64 as usize;

    let mut rec_sizes = Vec::with_capacity(num_rec_blocks.min(MAX_PREALLOC_ITEMS));
    for _ in 0..num_rec_blocks {
        if is_v2 {
            rec_sizes.push((read_u64_be(&mut f)?, read_u64_be(&mut f)?));
        } else {
            rec_sizes.push((read_u32_be(&mut f)? as u64, read_u32_be(&mut f)? as u64));
        }
    }

    let mut comp_off = f.stream_position()?;
    let mut decomp_off = 0u64;
    let mut record_blocks = Vec::with_capacity(num_rec_blocks.min(MAX_PREALLOC_ITEMS));
    for (csz, dsz) in rec_sizes {
        record_blocks.push(RecordBlockMeta {
            comp_offset: comp_off,
            comp_size: csz,
            decomp_offset: decomp_off,
            decomp_size: dsz,
        });
        comp_off = comp_off
            .checked_add(csz)
            .ok_or_else(|| DictError::InvalidDatabase("MDict record offset overflow".into()))?;
        decomp_off = decomp_off
            .checked_add(dsz)
            .ok_or_else(|| DictError::InvalidDatabase("MDict decompressed offset overflow".into()))?;
    }

    let mut entries = Vec::with_capacity(raw_entries.len());
    for i in 0..raw_entries.len() {
        let (ref k, off) = raw_entries[i];
        let next_off = if i + 1 < raw_entries.len() {
            raw_entries[i + 1].1
        } else {
            decomp_off
        };
        entries.push((k.clone(), off, next_off.saturating_sub(off)));
    }

    Ok(ParsedMdict {
        title,
        is_utf16,
        entries,
        record_blocks,
    })
}

fn decompress_mdict_block(block: &[u8]) -> Result<Vec<u8>, DictError> {
    if block.len() < 8 {
        return Err(DictError::InvalidDatabase("MDict block too short".into()));
    }
    let comp_type = u32::from_be_bytes([block[0], block[1], block[2], block[3]]);
    let payload = &block[8..];
    match comp_type {
        0x00000000 => Ok(payload.to_vec()),
        0x02000000 => {
            let mut dec = ZlibDecoder::new(payload);
            let mut out = Vec::new();
            dec.read_to_end(&mut out)?;
            Ok(out)
        }
        other => Err(DictError::InvalidDatabase(format!(
            "unsupported MDict compression type 0x{other:08x}"
        ))),
    }
}

fn read_u32_be(f: &mut File) -> Result<u32, DictError> {
    let mut b = [0u8; 4];
    f.read_exact(&mut b)?;
    Ok(u32::from_be_bytes(b))
}

fn read_u64_be(f: &mut File) -> Result<u64, DictError> {
    let mut b = [0u8; 8];
    f.read_exact(&mut b)?;
    Ok(u64::from_be_bytes(b))
}

fn extract_xml_attr(xml: &str, name: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let needle = format!("{name}={quote}");
        if let Some(idx) = xml.find(&needle) {
            let start = idx + needle.len();
            if let Some(end) = xml[start..].find(quote) {
                return Some(xml[start..start + end].to_string());
            }
        }
    }
    None
}

fn fast_decrypt(data: &mut [u8], key: &[u8]) {
    let mut prev: u8 = 0x36;
    for (i, b) in data.iter_mut().enumerate() {
        let orig = *b;
        let t = orig.rotate_right(4);
        *b = t ^ prev ^ (i as u8) ^ key[i % key.len()];
        prev = orig;
    }
}

fn ripemd128(data: &[u8]) -> [u8; 16] {
    const R1: [usize; 64] = [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15,
        7, 4, 13, 1, 10, 6, 15, 3, 12, 0, 9, 5, 2, 14, 11, 8,
        3, 10, 14, 4, 9, 15, 8, 1, 2, 7, 0, 6, 13, 11, 5, 12,
        1, 9, 11, 10, 0, 8, 12, 4, 13, 3, 7, 15, 14, 5, 6, 2,
    ];
    const R2: [usize; 64] = [
        5, 14, 7, 0, 9, 2, 11, 4, 13, 6, 15, 8, 1, 10, 3, 12,
        6, 11, 3, 7, 0, 13, 5, 10, 14, 15, 8, 12, 4, 9, 1, 2,
        15, 5, 1, 3, 7, 14, 6, 9, 11, 8, 12, 2, 10, 0, 4, 13,
        8, 6, 4, 1, 3, 11, 15, 0, 5, 12, 2, 13, 9, 7, 10, 14,
    ];
    const S1: [u32; 64] = [
        11, 14, 15, 12, 5, 8, 7, 9, 11, 13, 14, 15, 6, 7, 9, 8,
        7, 6, 8, 13, 11, 9, 7, 15, 7, 12, 15, 9, 11, 7, 13, 12,
        11, 13, 6, 7, 14, 9, 13, 15, 14, 8, 13, 6, 5, 12, 7, 5,
        11, 12, 14, 15, 14, 15, 9, 8, 9, 14, 5, 6, 8, 6, 5, 12,
    ];
    const S2: [u32; 64] = [
        8, 9, 9, 11, 13, 15, 15, 5, 7, 7, 8, 11, 14, 14, 12, 6,
        9, 13, 15, 7, 12, 8, 9, 11, 7, 7, 12, 7, 6, 15, 13, 11,
        9, 7, 15, 11, 8, 6, 6, 14, 12, 13, 5, 14, 13, 13, 7, 5,
        15, 5, 8, 11, 14, 14, 6, 14, 6, 9, 12, 9, 12, 5, 15, 8,
    ];

    let mut msg = data.to_vec();
    let orig_bits = (msg.len() as u64) * 8;
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&orig_bits.to_le_bytes());

    let mut h = [0x67452301u32, 0xEFCDAB89, 0x98BADCFE, 0x10325476];
    for chunk in msg.chunks_exact(64) {
        let mut x = [0u32; 16];
        for (i, w) in chunk.chunks_exact(4).enumerate() {
            x[i] = u32::from_le_bytes([w[0], w[1], w[2], w[3]]);
        }
        let (mut a1, mut b1, mut c1, mut d1) = (h[0], h[1], h[2], h[3]);
        let (mut a2, mut b2, mut c2, mut d2) = (h[0], h[1], h[2], h[3]);
        for j in 0..64 {
            let (t1, t2) = if j < 16 {
                let f1 = b1 ^ c1 ^ d1;
                let f4 = (b2 & d2) | (c2 & !d2);
                (
                    a1.wrapping_add(f1).wrapping_add(x[R1[j]]),
                    a2.wrapping_add(f4).wrapping_add(x[R2[j]]).wrapping_add(0x50A28BE6),
                )
            } else if j < 32 {
                let f2 = (b1 & c1) | (!b1 & d1);
                let f3 = (b2 | !c2) ^ d2;
                (
                    a1.wrapping_add(f2).wrapping_add(x[R1[j]]).wrapping_add(0x5A827999),
                    a2.wrapping_add(f3).wrapping_add(x[R2[j]]).wrapping_add(0x5C4DD124),
                )
            } else if j < 48 {
                let f3 = (b1 | !c1) ^ d1;
                let f2 = (b2 & c2) | (!b2 & d2);
                (
                    a1.wrapping_add(f3).wrapping_add(x[R1[j]]).wrapping_add(0x6ED9EBA1),
                    a2.wrapping_add(f2).wrapping_add(x[R2[j]]).wrapping_add(0x6D703EF3),
                )
            } else {
                let f4 = (b1 & d1) | (c1 & !d1);
                let f1 = b2 ^ c2 ^ d2;
                (
                    a1.wrapping_add(f4).wrapping_add(x[R1[j]]).wrapping_add(0x8F1BBCDC),
                    a2.wrapping_add(f1).wrapping_add(x[R2[j]]),
                )
            };
            let t1 = t1.rotate_left(S1[j]);
            let t2 = t2.rotate_left(S2[j]);
            a1 = d1;
            d1 = c1;
            c1 = b1;
            b1 = t1;
            a2 = d2;
            d2 = c2;
            c2 = b2;
            b2 = t2;
        }
        let t = h[1].wrapping_add(c1).wrapping_add(d2);
        h[1] = h[2].wrapping_add(d1).wrapping_add(a2);
        h[2] = h[3].wrapping_add(a1).wrapping_add(b2);
        h[3] = h[0].wrapping_add(b1).wrapping_add(c2);
        h[0] = t;
    }
    let mut out = [0u8; 16];
    for (i, w) in h.iter().enumerate() {
        out[i * 4..(i + 1) * 4].copy_from_slice(&w.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::ZlibEncoder;
    use flate2::Compression;
    use std::io::Write;

    fn write_test_v12_mdx(path: &Path, entries: &[(&str, &str)]) {
        let xml = "<Dictionary GeneratedByEngineVersion=\"1.2\" Encrypted=\"0\" Encoding=\"UTF-8\" Title=\"Test OALD\"/>\0";
        let hdr: Vec<u8> = xml.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        let mut rec_raw = Vec::new();
        let mut offsets = Vec::new();
        for (k, v) in entries {
            offsets.push((*k, rec_raw.len() as u32));
            rec_raw.extend_from_slice(v.as_bytes());
            rec_raw.push(0);
        }
        let mut rec_enc = ZlibEncoder::new(Vec::new(), Compression::default());
        rec_enc.write_all(&rec_raw).unwrap();
        let mut rec_blk = Vec::new();
        rec_blk.extend_from_slice(&0x02000000u32.to_be_bytes());
        rec_blk.extend_from_slice(&0u32.to_be_bytes());
        rec_blk.extend_from_slice(&rec_enc.finish().unwrap());

        let mut kb_raw = Vec::new();
        for (k, off) in &offsets {
            kb_raw.extend_from_slice(&off.to_be_bytes());
            kb_raw.extend_from_slice(k.as_bytes());
            kb_raw.push(0);
        }
        let mut kb_enc = ZlibEncoder::new(Vec::new(), Compression::default());
        kb_enc.write_all(&kb_raw).unwrap();
        let mut kb_blk = Vec::new();
        kb_blk.extend_from_slice(&0x02000000u32.to_be_bytes());
        kb_blk.extend_from_slice(&0u32.to_be_bytes());
        kb_blk.extend_from_slice(&kb_enc.finish().unwrap());

        let first = entries.first().unwrap().0;
        let last = entries.last().unwrap().0;
        let mut kidx = Vec::new();
        kidx.extend_from_slice(&(entries.len() as u32).to_be_bytes());
        kidx.push(first.len() as u8);
        kidx.extend_from_slice(first.as_bytes());
        kidx.push(last.len() as u8);
        kidx.extend_from_slice(last.as_bytes());
        kidx.extend_from_slice(&(kb_blk.len() as u32).to_be_bytes());
        kidx.extend_from_slice(&(kb_raw.len() as u32).to_be_bytes());

        let mut f = File::create(path).unwrap();
        f.write_all(&(hdr.len() as u32).to_be_bytes()).unwrap();
        f.write_all(&hdr).unwrap();
        f.write_all(&0u32.to_le_bytes()).unwrap();
        f.write_all(&1u32.to_be_bytes()).unwrap();
        f.write_all(&(entries.len() as u32).to_be_bytes()).unwrap();
        f.write_all(&(kidx.len() as u32).to_be_bytes()).unwrap();
        f.write_all(&(kb_blk.len() as u32).to_be_bytes()).unwrap();
        f.write_all(&kidx).unwrap();
        f.write_all(&kb_blk).unwrap();
        f.write_all(&1u32.to_be_bytes()).unwrap();
        f.write_all(&(entries.len() as u32).to_be_bytes()).unwrap();
        f.write_all(&8u32.to_be_bytes()).unwrap();
        f.write_all(&(rec_blk.len() as u32).to_be_bytes()).unwrap();
        f.write_all(&(rec_blk.len() as u32).to_be_bytes()).unwrap();
        f.write_all(&(rec_raw.len() as u32).to_be_bytes()).unwrap();
        f.write_all(&rec_blk).unwrap();
    }

    #[test]
    fn imports_mdx_resolves_link_redirect_and_removes_cleanly() {
        let dir = std::env::temp_dir().join(format!("ga-mdict-unit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mdx_path = dir.join("oald.mdx");
        write_test_v12_mdx(
            &mdx_path,
            &[
                ("sanction", "<div><b>sanction</b>: official approval</div>"),
                ("sanctioned", "@@@LINK=sanction"),
            ],
        );

        let storage = Storage::open_in_memory().unwrap();
        let registry = MdictRegistry::new(dir.join("idx"));
        let imported = registry.import_mdx(&storage, &mdx_path, None).unwrap();
        assert_eq!(imported.title, "Test OALD");
        assert_eq!(imported.entry_count, 2);

        let hit = registry
            .lookup_entry(&imported.id, "sanctioned")
            .unwrap()
            .expect("redirect hit");
        assert_eq!(hit.headword, "sanction");
        assert!(hit.html.contains("official approval"));

        assert_eq!(normalize_mdd_key("/audio/test.wav?v=1"), "\\audio\\test.wav");
        assert_eq!(guess_mime_type("oald.css"), "text/css; charset=utf-8");
        assert_eq!(guess_mime_type("sound.wav"), "audio/wav");

        assert!(registry.remove(&storage, &imported.id).unwrap());
        assert!(registry.lookup_entry(&imported.id, "sanction").unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pairs_dropped_mdx_and_mdd_files_and_emits_monotonic_progress() {
        let paired = pair_dropped_mdx_files(&[
            "/tmp/OALD10.mdx".into(),
            "/tmp/oald10.mdd".into(),
            "/tmp/readme.txt".into(),
            "/tmp/LDOCE.MDX".into(),
        ]);
        assert_eq!(paired.len(), 2);
        assert_eq!(paired[0].0, PathBuf::from("/tmp/OALD10.mdx"));
        assert_eq!(paired[0].1, Some(PathBuf::from("/tmp/oald10.mdd")));
        assert_eq!(paired[1].0, PathBuf::from("/tmp/LDOCE.MDX"));
        assert_eq!(paired[1].1, None);

        let dir = std::env::temp_dir().join(format!("ga-mdict-prog-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mdx_path = dir.join("prog.mdx");
        write_test_v12_mdx(&mdx_path, &[("alpha", "<div>a</div>"), ("beta", "<div>b</div>")]);

        let storage = Storage::open_in_memory().unwrap();
        let registry = MdictRegistry::new(dir.join("idx"));
        let mut events = Vec::new();
        let _ = registry
            .import_mdx_with_progress(&storage, &mdx_path, None, |ev| events.push(ev))
            .unwrap();
        assert!(events.len() >= 3);
        assert_eq!(events.first().unwrap().stage, "parsing-mdx");
        assert_eq!(events.last().unwrap().stage, "done");
        assert_eq!(events.last().unwrap().percent, 100);
        for w in events.windows(2) {
            assert!(w[1].percent >= w[0].percent);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_v2_mdd_without_encoding_attribute_as_utf16() {
        let dir = std::env::temp_dir().join(format!("ga-mdd-v2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mdx_path = dir.join("sample.mdx");
        let mdd_path = dir.join("sample.mdd");
        write_test_v12_mdx(&mdx_path, &[("sanction", "<link rel=\"stylesheet\" href=\"oald.css\">")]);

        // Write v2.0 .mdd whose XML header omits Encoding (real MDict .mdd behavior)
        let xml = "<Library_Data GeneratedByEngineVersion=\"2.0\" RequiredEngineVersion=\"2.0\" Encrypted=\"0\"/>\0";
        let hdr: Vec<u8> = xml.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        let css_bytes = b".headword { color: red; }";
        let key_u16: Vec<u8> = "\\oald.css\0".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        let key_units = ("\\oald.css".encode_utf16().count()) as u16;

        let mut rec_enc = ZlibEncoder::new(Vec::new(), Compression::default());
        rec_enc.write_all(css_bytes).unwrap();
        let mut rec_blk = Vec::new();
        rec_blk.extend_from_slice(&0x02000000u32.to_be_bytes());
        rec_blk.extend_from_slice(&0u32.to_be_bytes());
        rec_blk.extend_from_slice(&rec_enc.finish().unwrap());

        let mut kb_raw = Vec::new();
        kb_raw.extend_from_slice(&0u64.to_be_bytes());
        kb_raw.extend_from_slice(&key_u16);
        let mut kb_enc = ZlibEncoder::new(Vec::new(), Compression::default());
        kb_enc.write_all(&kb_raw).unwrap();
        let mut kb_blk = Vec::new();
        kb_blk.extend_from_slice(&0x02000000u32.to_be_bytes());
        kb_blk.extend_from_slice(&0u32.to_be_bytes());
        kb_blk.extend_from_slice(&kb_enc.finish().unwrap());

        let mut kidx_raw = Vec::new();
        kidx_raw.extend_from_slice(&1u64.to_be_bytes());
        kidx_raw.extend_from_slice(&key_units.to_be_bytes());
        kidx_raw.extend_from_slice(&key_u16);
        kidx_raw.extend_from_slice(&key_units.to_be_bytes());
        kidx_raw.extend_from_slice(&key_u16);
        kidx_raw.extend_from_slice(&(kb_blk.len() as u64).to_be_bytes());
        kidx_raw.extend_from_slice(&(kb_raw.len() as u64).to_be_bytes());
        let mut kidx_enc = ZlibEncoder::new(Vec::new(), Compression::default());
        kidx_enc.write_all(&kidx_raw).unwrap();
        let mut kidx_blk = Vec::new();
        kidx_blk.extend_from_slice(&0x02000000u32.to_be_bytes());
        kidx_blk.extend_from_slice(&0u32.to_be_bytes());
        kidx_blk.extend_from_slice(&kidx_enc.finish().unwrap());

        let mut f = File::create(&mdd_path).unwrap();
        f.write_all(&(hdr.len() as u32).to_be_bytes()).unwrap();
        f.write_all(&hdr).unwrap();
        f.write_all(&0u32.to_le_bytes()).unwrap();
        f.write_all(&1u64.to_be_bytes()).unwrap();
        f.write_all(&1u64.to_be_bytes()).unwrap();
        f.write_all(&(kidx_raw.len() as u64).to_be_bytes()).unwrap();
        f.write_all(&(kidx_blk.len() as u64).to_be_bytes()).unwrap();
        f.write_all(&(kb_blk.len() as u64).to_be_bytes()).unwrap();
        f.write_all(&0u32.to_be_bytes()).unwrap();
        f.write_all(&kidx_blk).unwrap();
        f.write_all(&kb_blk).unwrap();
        f.write_all(&1u64.to_be_bytes()).unwrap();
        f.write_all(&1u64.to_be_bytes()).unwrap();
        f.write_all(&16u64.to_be_bytes()).unwrap();
        f.write_all(&(rec_blk.len() as u64).to_be_bytes()).unwrap();
        f.write_all(&(rec_blk.len() as u64).to_be_bytes()).unwrap();
        f.write_all(&(css_bytes.len() as u64).to_be_bytes()).unwrap();
        f.write_all(&rec_blk).unwrap();
        drop(f);

        let storage = Storage::open_in_memory().unwrap();
        let registry = MdictRegistry::new(dir.join("idx"));
        let imported = registry.import_mdx(&storage, &mdx_path, Some(&mdd_path)).unwrap();
        let (bytes, mime) = registry
            .read_mdd_asset(&imported.id, "./oald.css")
            .unwrap()
            .expect("mdd ./ css asset");
        assert_eq!(bytes, css_bytes);
        assert_eq!(mime, "text/css; charset=utf-8");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn same_second_non_ascii_imports_produce_unique_ids_and_block_non_asset_siblings() {
        let dir = std::env::temp_dir().join(format!("ga-mdict-sec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mdx_a = dir.join("牛津.mdx");
        let mdx_b = dir.join("朗文.mdx");
        write_test_v12_mdx(
            &mdx_a,
            &[
                ("sanction", "<p>approve</p>"),
                ("sanctioned", "@@@LINK=sanction#verb"),
            ],
        );
        write_test_v12_mdx(&mdx_b, &[("sanction", "<p>penalty</p>")]);
        std::fs::write(dir.join("secrets.env"), b"OPENAI_API_KEY=secret").unwrap();
        std::fs::write(dir.join("theme.css"), b"body{color:red}").unwrap();

        let storage = Storage::open_in_memory().unwrap();
        let registry = MdictRegistry::new(dir.join("idx"));
        let a = registry.import_mdx(&storage, &mdx_a, None).unwrap();
        let b = registry.import_mdx(&storage, &mdx_b, None).unwrap();
        assert_ne!(a.id, b.id, "distinct dictionaries must not collide on dict_id");

        assert!(
            registry.read_mdd_asset(&a.id, "secrets.env").unwrap().is_none(),
            "non-asset sibling file must be rejected"
        );
        let (css, _) = registry
            .read_mdd_asset(&a.id, "./theme.css")
            .unwrap()
            .expect("allowed sibling css asset");
        assert_eq!(css, b"body{color:red}");

        let hit = registry
            .lookup_entry(&a.id, "sanctioned")
            .unwrap()
            .expect("@@@LINK=sanction#verb must resolve sanction");
        assert!(hit.html.contains("approve"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn malformed_header_returns_error_without_panicking() {
        let dir = std::env::temp_dir().join(format!("ga-mdict-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bad_mdx = dir.join("bad.mdx");

        let header = r#"<Dictionary GeneratedByEngineVersion="2.0" Encrypted="0" Encoding="UTF-8" Title="Bad"/>"#;
        let hdr_u16: Vec<u8> = header.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut f = File::create(&bad_mdx).unwrap();
        f.write_all(&(hdr_u16.len() as u32).to_be_bytes()).unwrap();
        f.write_all(&hdr_u16).unwrap();
        f.write_all(&0u32.to_le_bytes()).unwrap();
        f.write_all(&1u64.to_be_bytes()).unwrap();
        f.write_all(&1u64.to_be_bytes()).unwrap();
        f.write_all(&1u64.to_be_bytes()).unwrap();
        f.write_all(&u64::MAX.to_be_bytes()).unwrap();
        f.write_all(&0u64.to_be_bytes()).unwrap();
        f.write_all(&0u32.to_be_bytes()).unwrap();
        drop(f);

        let err = parse_mdict_file(&bad_mdx).err().expect("must return Err");
        assert!(matches!(err, DictError::InvalidDatabase(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
