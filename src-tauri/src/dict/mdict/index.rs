use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OpenFlags, OptionalExtension};

use super::super::DictError;
use super::parser::{decompress_mdict_block, ParsedMdict, RecordBlockMeta};
use super::MdxImportProgress;

const RECORD_LRU_CAPACITY: usize = 8;
const MAX_REDIRECT_DEPTH: usize = 4;
const PROGRESS_BATCH_STEP: usize = 4_096;

pub(super) struct SqliteMdictReader {
    file: File,
    conn: Connection,
    is_utf16: bool,
    record_blocks: Vec<RecordBlockMeta>,
    lru_order: VecDeque<usize>,
    lru_map: HashMap<usize, Vec<u8>>,
}

impl SqliteMdictReader {
    pub(super) fn open(data_path: &Path, idx_path: &Path) -> Result<Self, DictError> {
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
        const MAX_RECORD_SLICE_BYTES: u64 = 64 * 1024 * 1024;
        if rec_len > MAX_RECORD_SLICE_BYTES {
            return Err(DictError::InvalidDatabase(
                "MDict record slice length exceeds limit".into(),
            ));
        }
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
                let decomp = decompress_mdict_block(&comp_buf, Some(blk.decomp_size as usize))?;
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

    pub(super) fn read_raw(&mut self, key_lower: &str) -> Result<Option<Vec<u8>>, DictError> {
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

    pub(super) fn lookup_html_with_redirect(
        &mut self,
        word: &str,
    ) -> Result<Option<(String, String)>, DictError> {
        let mut current = word.trim().to_ascii_lowercase();
        let mut visited = std::collections::HashSet::with_capacity(MAX_REDIRECT_DEPTH);
        for _ in 0..MAX_REDIRECT_DEPTH {
            if !visited.insert(current.clone()) {
                return Ok(None);
            }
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
                    if !next.is_empty() && !visited.contains(&next) && redirect_target.is_none() {
                        redirect_target = Some(next);
                    }
                } else if !text.trim().is_empty() {
                    html_parts.push(text);
                }
            }
            if !html_parts.is_empty() {
                return Ok(Some((
                    current,
                    html_parts.join("<hr class=\"mdx-entry-sep\"/>"),
                )));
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

pub(super) fn mdd_index_path(mdx_idx_path: &Path) -> PathBuf {
    let mut s = mdx_idx_path.to_string_lossy().into_owned();
    if let Some(prefix) = s.strip_suffix(".mdx.idx.sqlite") {
        s = format!("{prefix}.mdd.idx.sqlite");
    } else {
        s.push_str(".mdd.sqlite");
    }
    PathBuf::from(s)
}

pub(super) fn build_sqlite_index_with_progress<F>(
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
