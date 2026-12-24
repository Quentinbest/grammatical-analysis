use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::backup::Backup;
use rusqlite::{Connection, OpenFlags};

use super::StorageError;

pub const BUSY_TIMEOUT_MS: u64 = 5_000;
const BACKUP_PAGES_PER_STEP: i32 = 256;
const BACKUP_STEP_PAUSE: Duration = Duration::from_millis(5);

pub fn pre_migration_backup_path(db_path: &Path) -> PathBuf {
    let mut os = db_path.as_os_str().to_os_string();
    os.push(".bak");
    PathBuf::from(os)
}

pub fn run_quick_check(conn: &Connection) -> Result<(), StorageError> {
    let result: String = conn.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
    if result.eq_ignore_ascii_case("ok") {
        Ok(())
    } else {
        Err(StorageError::CorruptData(format!(
            "sqlite quick_check failed: {result}"
        )))
    }
}

pub fn backup_connection_to_path(conn: &Connection, dest: &Path) -> Result<(), StorageError> {
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let tmp_path = PathBuf::from(format!("{}.tmp", dest.display()));
    let _ = fs::remove_file(&tmp_path);
    let _ = fs::remove_file(format!("{}-wal", tmp_path.display()));
    let _ = fs::remove_file(format!("{}-shm", tmp_path.display()));

    {
        let mut dst_conn = Connection::open(&tmp_path)?;
        dst_conn.busy_timeout(Duration::from_millis(BUSY_TIMEOUT_MS))?;
        {
            let backup = Backup::new(conn, &mut dst_conn)?;
            backup.run_to_completion(BACKUP_PAGES_PER_STEP, BACKUP_STEP_PAUSE, None)?;
        }
        run_quick_check(&dst_conn)?;
    }

    fs::rename(&tmp_path, dest)?;
    remove_wal_sidecars(&tmp_path);
    remove_wal_sidecars(dest);
    Ok(())
}

pub fn restore_connection_from_path(
    live_conn: &mut Connection,
    backup_path: &Path,
) -> Result<(), StorageError> {
    if !backup_path.exists() {
        return Err(StorageError::Validation(format!(
            "backup file not found: {}",
            backup_path.display()
        )));
    }
    let src_conn = Connection::open_with_flags(
        backup_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    run_quick_check(&src_conn)?;
    validate_app_schema(&src_conn)?;

    {
        let backup = Backup::new(&src_conn, live_conn)?;
        backup.run_to_completion(BACKUP_PAGES_PER_STEP, BACKUP_STEP_PAUSE, None)?;
    }
    run_quick_check(live_conn)?;
    Ok(())
}

fn validate_app_schema(conn: &Connection) -> Result<(), StorageError> {
    let required_tables = ["providers", "history"];
    for table in required_tables {
        let exists: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            rusqlite::params![table],
            |row| row.get(0),
        )?;
        if exists == 0 {
            return Err(StorageError::Validation(format!(
                "backup file is missing required table `{table}`"
            )));
        }
    }
    Ok(())
}

fn remove_wal_sidecars(db_path: &Path) {
    let wal = PathBuf::from(format!("{}-wal", db_path.display()));
    let shm = PathBuf::from(format!("{}-shm", db_path.display()));
    let _ = fs::remove_file(wal);
    let _ = fs::remove_file(shm);
}

fn quarantine_corrupt_db(db_path: &Path) -> Option<PathBuf> {
    if !db_path.exists() {
        return None;
    }
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let quarantined = PathBuf::from(format!("{}.corrupt.{ts}", db_path.display()));
    if fs::rename(db_path, &quarantined).is_ok() {
        remove_wal_sidecars(db_path);
        Some(quarantined)
    } else {
        let _ = fs::remove_file(db_path);
        remove_wal_sidecars(db_path);
        None
    }
}

pub fn open_and_check_with_recovery(
    db_path: &Path,
) -> Result<(Connection, Option<String>), StorageError> {
    if let Some(parent) = db_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let bak = pre_migration_backup_path(db_path);
    let file_len = fs::metadata(db_path).map(|m| m.len()).unwrap_or(0);
    let existed = db_path.exists() && (file_len > 0 || bak.exists());
    if existed {
        let open_res = if file_len == 0 {
            Err(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT),
                Some("database file truncated to 0 bytes".into()),
            ))
        } else {
            Connection::open(db_path).and_then(|conn| {
                conn.busy_timeout(Duration::from_millis(BUSY_TIMEOUT_MS))?;
                let check: String = conn.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
                if check.eq_ignore_ascii_case("ok") {
                    Ok(conn)
                } else {
                    Err(rusqlite::Error::SqliteFailure(
                        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT),
                        Some(check),
                    ))
                }
            })
        };

        match open_res {
            Ok(conn) => {
                let bak = pre_migration_backup_path(db_path);
                if let Err(err) = backup_connection_to_path(&conn, &bak) {
                    tracing::warn!(error = %err, "pre-migration sqlite backup failed");
                }
                return Ok((conn, None));
            }
            Err(err) => {
                tracing::error!(error = %err, "database integrity check failed on startup; attempting recovery");
                let _ = quarantine_corrupt_db(db_path);
                let bak = pre_migration_backup_path(db_path);
                if bak.exists() {
                    let bak_valid = Connection::open_with_flags(
                        &bak,
                        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
                    )
                    .ok()
                    .and_then(|c| run_quick_check(&c).ok())
                    .is_some();
                    if bak_valid {
                        fs::copy(&bak, db_path)?;
                        remove_wal_sidecars(db_path);
                        let conn = Connection::open(db_path)?;
                        conn.busy_timeout(Duration::from_millis(BUSY_TIMEOUT_MS))?;
                        tracing::warn!("recovered database from pre-migration backup snapshot");
                        return Ok((
                            conn,
                            Some("Recovered local database from automatic backup snapshot.".into()),
                        ));
                    }
                }
                let conn = Connection::open(db_path)?;
                conn.busy_timeout(Duration::from_millis(BUSY_TIMEOUT_MS))?;
                return Ok((
                    conn,
                    Some("Detected corrupt database with no valid backup; initialized a clean database.".into()),
                ));
            }
        }
    }

    let conn = Connection::open(db_path)?;
    conn.busy_timeout(Duration::from_millis(BUSY_TIMEOUT_MS))?;
    Ok((conn, None))
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::time::Instant;

    use super::*;
    use crate::storage::{HistoryEntryInput, Storage};

    fn unique_temp_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "{prefix}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn corrupt_db_header_auto_recovers_from_bak_and_preserves_history() {
        let dir = unique_temp_dir("ga-sqlite-recovery");
        let db_path = dir.join("app.db");

        {
            let storage = Storage::open(&db_path).unwrap();
            storage
                .save_history(&HistoryEntryInput {
                    source_text: "Resilience matters.".into(),
                    provider_id: "openai".into(),
                    action_id: "analyze".into(),
                    raw_json: "{}".into(),
                    latency_ms: 42,
                })
                .unwrap();
            // Create an up-to-date backup snapshot as happens before migrations/reopen.
            storage
                .backup_to(&pre_migration_backup_path(&db_path))
                .unwrap();
        }

        // Fault injection: overwrite first 100 header bytes with garbage.
        {
            let mut file = fs::OpenOptions::new().write(true).open(&db_path).unwrap();
            file.write_all(&[0xFFu8; 100]).unwrap();
            file.flush().unwrap();
        }

        let recovered = Storage::open(&db_path).unwrap();
        assert!(
            recovered.recovery_notice().is_some(),
            "expected recovery notice after header corruption"
        );
        let history = recovered.list_history(10, 0).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].source_text, "Resilience matters.");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prototype_online_backup_api_vs_vacuum_into_on_active_wal_db() {
        let dir = unique_temp_dir("ga-backup-proto");
        let db_path = dir.join("wal.db");
        let backup_api_dest = dir.join("via-backup-api.db");
        let vacuum_dest = dir.join("via-vacuum-into.db");

        let storage = Storage::open(&db_path).unwrap();
        for i in 0..100 {
            storage
                .save_history(&HistoryEntryInput {
                    source_text: format!("Sentence {i}"),
                    provider_id: "openai".into(),
                    action_id: "analyze".into(),
                    raw_json: "{}".into(),
                    latency_ms: i,
                })
                .unwrap();
        }

        // Hold an active concurrent reader open in WAL mode while snapshotting.
        let reader = Connection::open(&db_path).unwrap();
        let reader_count: i64 = reader
            .query_row("SELECT COUNT(*) FROM history", [], |r| r.get(0))
            .unwrap();
        assert_eq!(reader_count, 100);

        let t0 = Instant::now();
        storage.backup_to(&backup_api_dest).unwrap();
        let backup_api_ms = t0.elapsed().as_micros();

        let t1 = Instant::now();
        {
            let conn = storage.conn.lock().unwrap();
            conn.execute(
                "VACUUM INTO ?1",
                rusqlite::params![vacuum_dest.to_string_lossy().as_ref()],
            )
            .unwrap();
        }
        let vacuum_ms = t1.elapsed().as_micros();

        // Both produce standalone intact DBs with all 100 rows even without copying -wal.
        for dest in [&backup_api_dest, &vacuum_dest] {
            let check_conn = Connection::open(dest).unwrap();
            run_quick_check(&check_conn).unwrap();
            let count: i64 = check_conn
                .query_row("SELECT COUNT(*) FROM history", [], |r| r.get(0))
                .unwrap();
            assert_eq!(count, 100);
        }
        assert!(backup_api_ms < 2_000_000 && vacuum_ms < 2_000_000);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn busy_timeout_handles_concurrent_writer_lock_without_failing() {
        let dir = unique_temp_dir("ga-busy-timeout");
        let db_path = dir.join("busy.db");
        let storage = Storage::open(&db_path).unwrap();

        let locker = Connection::open(&db_path).unwrap();
        locker.execute_batch("BEGIN IMMEDIATE;").unwrap();

        let handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(120));
            locker.execute_batch("COMMIT;").unwrap();
        });

        storage
            .save_history(&HistoryEntryInput {
                source_text: "Waited cleanly for lock.".into(),
                provider_id: "openai".into(),
                action_id: "analyze".into(),
                raw_json: "{}".into(),
                latency_ms: 10,
            })
            .unwrap();
        handle.join().unwrap();
        assert_eq!(storage.list_history(5, 0).unwrap().len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn restore_from_backup_replaces_live_wal_state_atomically() {
        let dir = unique_temp_dir("ga-restore-live");
        let db_path = dir.join("live.db");
        let snap_path = dir.join("snap.db");
        let storage = Storage::open(&db_path).unwrap();

        storage
            .save_history(&HistoryEntryInput {
                source_text: "Original row".into(),
                provider_id: "openai".into(),
                action_id: "analyze".into(),
                raw_json: "{}".into(),
                latency_ms: 1,
            })
            .unwrap();
        storage.backup_to(&snap_path).unwrap();

        storage
            .save_history(&HistoryEntryInput {
                source_text: "Post-backup row".into(),
                provider_id: "openai".into(),
                action_id: "analyze".into(),
                raw_json: "{}".into(),
                latency_ms: 2,
            })
            .unwrap();
        assert_eq!(storage.list_history(10, 0).unwrap().len(), 2);

        storage.restore_from(&snap_path).unwrap();
        let rows = storage.list_history(10, 0).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].source_text, "Original row");

        let _ = fs::remove_dir_all(&dir);
    }
}
