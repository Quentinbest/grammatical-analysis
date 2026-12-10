use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use flate2::read::GzDecoder;
use futures_util::StreamExt;
use sha2::{Digest, Sha256};

use super::{open_readonly_dict, DictError};

pub const DEFAULT_DICT_FILENAME: &str = "ecdict-80k.db";
pub const DEFAULT_DICT_URL: &str =
    "https://github.com/Quentinbest/grammatical-analysis/releases/download/dict-ecdict-80k-v1/ecdict-80k.db.gz";
pub const DEFAULT_DICT_SHA256: &str =
    "289af0cbaeda455cd19cdff6e7b05e05eedaf5018669465b8ceae7ba0149f403";

const HTTP_REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const STREAM_CHUNK_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_COMPRESSED_BYTES: u64 = 32 * 1024 * 1024;
const MAX_DECOMPRESSED_BYTES: u64 = 64 * 1024 * 1024;
const PROGRESS_EMIT_INTERVAL_BYTES: u64 = 128 * 1024;

struct TempFileGuard {
    path: PathBuf,
    armed: bool,
}

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn verify_dict_schema(db_path: &Path) -> Result<(), DictError> {
    let conn = open_readonly_dict(db_path)?;
    let ver: String = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |row| row.get(0),
        )
        .map_err(|e| DictError::InvalidDatabase(e.to_string()))?;
    if ver.trim().is_empty() {
        return Err(DictError::InvalidDatabase(
            "empty schema_version in meta table".into(),
        ));
    }
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM entries", [], |row| row.get(0))
        .map_err(|e| DictError::InvalidDatabase(e.to_string()))?;
    if count <= 0 {
        return Err(DictError::InvalidDatabase(
            "dictionary entries table is empty".into(),
        ));
    }
    Ok(())
}

fn decompress_and_verify_sync(gz_tmp: PathBuf, db_tmp: PathBuf) -> Result<(), DictError> {
    let gz_in = File::open(&gz_tmp)?;
    let mut decoder = GzDecoder::new(gz_in).take(MAX_DECOMPRESSED_BYTES + 1);
    let mut db_out = File::create(&db_tmp)?;
    let mut buf = [0u8; 64 * 1024];
    let mut total_written: u64 = 0;
    loop {
        let n = decoder.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total_written = total_written.saturating_add(n as u64);
        if total_written > MAX_DECOMPRESSED_BYTES {
            return Err(DictError::InvalidDatabase(
                "decompressed dictionary exceeds size limit".into(),
            ));
        }
        db_out.write_all(&buf[..n])?;
    }
    db_out.flush()?;
    drop(db_out);

    verify_dict_schema(&db_tmp)
}

pub(crate) async fn download_and_install_gzip_db<F>(
    client: &reqwest::Client,
    url: &str,
    expected_sha256: &str,
    target_path: &Path,
    mut on_progress: F,
) -> Result<(), DictError>
where
    F: FnMut(u64, Option<u64>) + Send,
{
    let expected_norm = expected_sha256.trim().to_ascii_lowercase();
    if expected_norm.len() != 64 || !expected_norm.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(DictError::InvalidDatabase(
            "expected SHA-256 digest must be 64 hex characters".into(),
        ));
    }

    if let Some(parent) = target_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    let base_name = target_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(DEFAULT_DICT_FILENAME);
    let parent = target_path.parent().unwrap_or_else(|| Path::new("."));
    let gz_tmp = parent.join(format!("{base_name}.gz.tmp"));
    let db_tmp = parent.join(format!("{base_name}.tmp"));
    let _ = std::fs::remove_file(&gz_tmp);
    let _ = std::fs::remove_file(&db_tmp);

    let gz_guard = TempFileGuard::new(gz_tmp.clone());
    let mut db_guard = TempFileGuard::new(db_tmp.clone());

    let resp = tokio::time::timeout(HTTP_REQUEST_TIMEOUT, client.get(url).send())
        .await
        .map_err(|_| DictError::Http("dictionary download request timed out".into()))?
        .map_err(|e| DictError::Http(e.to_string()))?;

    if !resp.status().is_success() {
        return Err(DictError::Http(format!(
            "download failed with HTTP {}",
            resp.status()
        )));
    }

    let total_bytes = resp.content_length();
    if let Some(len) = total_bytes {
        if len > MAX_COMPRESSED_BYTES {
            return Err(DictError::Http(format!(
                "remote dictionary archive ({len} bytes) exceeds size limit"
            )));
        }
    }

    let mut stream = resp.bytes_stream();
    let mut gz_file = File::create(&gz_tmp)?;
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut last_emitted: u64 = 0;

    loop {
        let next_item = tokio::time::timeout(STREAM_CHUNK_TIMEOUT, stream.next())
            .await
            .map_err(|_| DictError::Http("dictionary download stream timed out".into()))?;
        let Some(chunk_res) = next_item else {
            break;
        };
        let chunk = chunk_res.map_err(|e| DictError::Http(e.to_string()))?;
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        if downloaded > MAX_COMPRESSED_BYTES {
            return Err(DictError::Http(
                "downloaded dictionary archive exceeds size limit".into(),
            ));
        }
        gz_file.write_all(&chunk)?;
        hasher.update(&chunk);
        if downloaded.saturating_sub(last_emitted) >= PROGRESS_EMIT_INTERVAL_BYTES {
            last_emitted = downloaded;
            on_progress(downloaded, total_bytes);
        }
    }
    gz_file.flush()?;
    drop(gz_file);
    on_progress(downloaded, total_bytes);

    let actual_sha256 = format!("{:x}", hasher.finalize());
    if actual_sha256 != expected_norm {
        return Err(DictError::ChecksumMismatch {
            expected: expected_norm,
            actual: actual_sha256,
        });
    }

    let gz_for_task = gz_tmp.clone();
    let db_for_task = db_tmp.clone();
    tokio::task::spawn_blocking(move || decompress_and_verify_sync(gz_for_task, db_for_task))
        .await
        .map_err(|e| DictError::InvalidDatabase(e.to_string()))??;

    drop(gz_guard);
    std::fs::rename(&db_tmp, target_path)?;
    db_guard.disarm();
    Ok(())
}
