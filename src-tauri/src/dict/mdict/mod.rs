mod assets;
mod index;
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
use parser::parse_mdict_file;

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

        for entry in enabled {
            let mut reader = entry.mdx.lock().map_err(|_| DictError::LockPoisoned)?;
            if let Some((headword, html)) = reader.lookup_html_with_redirect(trimmed)? {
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
mod tests {
    use super::*;
    use flate2::write::ZlibEncoder;
    use flate2::Compression;
    use std::fs::File;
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
        write_test_v12_mdx(
            &mdx_path,
            &[("alpha", "<div>a</div>"), ("beta", "<div>b</div>")],
        );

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
        write_test_v12_mdx(
            &mdx_path,
            &[("sanction", "<link rel=\"stylesheet\" href=\"oald.css\">")],
        );

        let xml = "<Library_Data GeneratedByEngineVersion=\"2.0\" RequiredEngineVersion=\"2.0\" Encrypted=\"0\"/>\0";
        let hdr: Vec<u8> = xml.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        let css_bytes = b".headword { color: red; }";
        let key_u16: Vec<u8> = "\\oald.css\0"
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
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

    #[test]
    fn strips_mdict_style_script_sound_and_headword_ipa_into_plain_text() {
        let html = r#"
            <style>.hw { font-weight: bold; }</style>
            <script>window.playAudio = function() {};</script>
            <div class="entry">
                <span class="hw">sanction</span>
                <span class="ipa">BrE /ˈsæŋkʃn/ NAmE /ˈsæŋkʃn/</span>
                <a class="audio" href="sound://sanction_uk.mp3">UK</a>
                <p>1. official permission &amp; approval &mdash; formal.</p>
                <p>2. a penalty for disobeying a rule.</p>
            </div>
        "#;
        let plain = strip_mdict_html_to_plain_text(html, Some("sanction"));
        assert!(!plain.contains("font-weight"));
        assert!(!plain.contains("playAudio"));
        assert!(!plain.contains("sound://"));
        assert!(!plain.contains("ˈsæŋkʃn"));
        assert!(plain.starts_with("1. official permission & approval — formal."));
        assert!(plain.contains("2. a penalty for disobeying a rule."));

        let dir = std::env::temp_dir().join(format!("ga-mdict-plain-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mdx_path = dir.join("oald_plain.mdx");
        write_test_v12_mdx(&mdx_path, &[("sanction", html)]);

        let storage = Storage::open_in_memory().unwrap();
        let registry = MdictRegistry::new(dir.join("idx"));
        let _ = registry.import_mdx(&storage, &mdx_path, None).unwrap();

        let (title, text) = registry
            .lookup_first_enabled_plain_text("sanction", 60)
            .unwrap()
            .expect("plain text lookup");
        assert_eq!(title, "Test OALD");
        assert!(text.chars().count() <= 60);
        assert!(text.starts_with("1. official permission & approval"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
