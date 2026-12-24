use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::backup::Backup;
use rusqlite::{Connection, OpenFlags, OptionalExtension};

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
        scrub_legacy_api_keys_from_backup(&dst_conn)?;
        // Switch the standalone backup out of WAL mode so SQLITE_OPEN_READ_ONLY can open it
        // from read-only directories (e.g. Time Machine snapshots or mounted images).
        dst_conn.execute_batch("PRAGMA journal_mode = DELETE;")?;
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
    scrub_legacy_api_keys_from_backup(live_conn)?;
    run_quick_check(live_conn)?;
    Ok(())
}

fn scrub_legacy_api_keys_from_backup(conn: &Connection) -> Result<(), StorageError> {
    let exists: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'api_keys'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if exists.is_some() {
        conn.execute_batch(
            "DELETE FROM api_keys;
             DROP TABLE IF EXISTS api_keys;
             PRAGMA wal_checkpoint(TRUNCATE);
             VACUUM;
             PRAGMA wal_checkpoint(TRUNCATE);",
        )?;
    }
    Ok(())
}

fn is_confirmed_corruption(err: &rusqlite::Error) -> bool {
    matches!(
        err,
        rusqlite::Error::SqliteFailure(ffi_err, _)
            if matches!(
                ffi_err.code,
                rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase
            )
    )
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
    open_and_check_with_recovery_timeout(db_path, BUSY_TIMEOUT_MS)
}

fn open_and_check_with_recovery_timeout(
    db_path: &Path,
    busy_timeout_ms: u64,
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
                conn.busy_timeout(Duration::from_millis(busy_timeout_ms))?;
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
            Err(err) if is_confirmed_corruption(&err) => {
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
                        conn.busy_timeout(Duration::from_millis(busy_timeout_ms))?;
                        tracing::warn!("recovered database from pre-migration backup snapshot");
                        return Ok((
                            conn,
                            Some("Recovered local database from automatic backup snapshot.".into()),
                        ));
                    }
                }
                let conn = Connection::open(db_path)?;
                conn.busy_timeout(Duration::from_millis(busy_timeout_ms))?;
                return Ok((
                    conn,
                    Some("Detected corrupt database with no valid backup; initialized a clean database.".into()),
                ));
            }
            Err(err) => {
                tracing::error!(error = %err, "database open/check failed with operational error; refusing destructive recovery");
                return Err(StorageError::from(err));
            }
        }
    }

    let conn = Connection::open(db_path)?;
    conn.busy_timeout(Duration::from_millis(busy_timeout_ms))?;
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

    #[test]
    fn automatic_backup_scrubs_legacy_plaintext_api_keys_while_preserving_live_db() {
        let dir = unique_temp_dir("ga-backup-scrub-keys");
        let db_path = dir.join("legacy.db");
        let secret = "sk-legacy-plaintext-secret-99999";

        {
            let storage = Storage::open(&db_path).unwrap();
            let conn = storage.conn.lock().unwrap();
            conn.execute_batch(
                "CREATE TABLE api_keys (key_ref TEXT PRIMARY KEY, secret_value TEXT NOT NULL);
                 INSERT INTO api_keys (key_ref, secret_value) VALUES ('openai', 'sk-legacy-plaintext-secret-99999');",
            )
            .unwrap();
        }

        // Reopening triggers pre-migration automatic `.bak` creation before Keychain migration runs.
        let reopened = Storage::open(&db_path).unwrap();
        let bak_path = pre_migration_backup_path(&db_path);
        assert!(bak_path.exists(), "expected automatic .bak to be created");

        // The `.bak` snapshot must not contain the `api_keys` table or raw secret bytes.
        let bak_conn = Connection::open(&bak_path).unwrap();
        let bak_has_table: Option<i64> = bak_conn
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'api_keys'",
                [],
                |row| row.get(0),
            )
            .optional()
            .unwrap();
        assert!(bak_has_table.is_none(), "backup must drop legacy api_keys table");
        drop(bak_conn);

        let raw_bak = fs::read(&bak_path).unwrap();
        assert!(
            !raw_bak
                .windows(secret.len())
                .any(|w| w == secret.as_bytes()),
            "backup file bytes must not retain plaintext secret"
        );

        // Live DB still retains `api_keys` so `migrate_sqlite_api_keys_once` can migrate/retry it.
        let live_conn = reopened.conn.lock().unwrap();
        let live_count: i64 = live_conn
            .query_row("SELECT COUNT(*) FROM api_keys", [], |row| row.get(0))
            .unwrap();
        assert_eq!(live_count, 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sqlite_busy_during_startup_check_propagates_error_without_quarantining_db() {
        let dir = unique_temp_dir("ga-busy-no-quarantine");
        let db_path = dir.join("locked.db");

        {
            let storage = Storage::open(&db_path).unwrap();
            storage
                .save_history(&HistoryEntryInput {
                    source_text: "Must survive lock contention.".into(),
                    provider_id: "openai".into(),
                    action_id: "analyze".into(),
                    raw_json: "{}".into(),
                    latency_ms: 7,
                })
                .unwrap();
        }

        // Hold an EXCLUSIVE locking_mode write lock so `PRAGMA quick_check` fails with SQLITE_BUSY even in WAL mode.
        let locker = Connection::open(&db_path).unwrap();
        locker
            .execute_batch(
                "PRAGMA locking_mode = EXCLUSIVE;
                 BEGIN EXCLUSIVE;
                 UPDATE history SET latency_ms = 8;",
            )
            .unwrap();

        let err = open_and_check_with_recovery_timeout(&db_path, 50)
            .expect_err("expected SQLITE_BUSY operational error");
        assert!(
            matches!(err, StorageError::Sqlite(_)),
            "expected Sqlite error, got {err:?}"
        );

        // Confirm no `.corrupt.*` quarantine file was created and original DB is intact.
        let has_corrupt_file = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| e.file_name().to_string_lossy().contains(".corrupt."));
        assert!(
            !has_corrupt_file,
            "operational SQLITE_BUSY must never quarantine a healthy database"
        );

        locker.execute_batch("COMMIT;").unwrap();
        drop(locker);

        let reopened = Storage::open(&db_path).unwrap();
        assert!(reopened.recovery_notice().is_none());
        let rows = reopened.list_history(10, 0).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].source_text, "Must survive lock contention.");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn restore_from_legacy_backup_scrubs_plaintext_api_keys_from_live_db_and_wal() {
        let dir = unique_temp_dir("ga-restore-scrub-keys");
        let live_path = dir.join("live.db");
        let legacy_bak = dir.join("legacy-v083.db");
        let secret = "sk-legacy-restore-secret-77777";

        {
            let legacy = Storage::open(&legacy_bak).unwrap();
            let conn = legacy.conn.lock().unwrap();
            conn.execute_batch(
                "CREATE TABLE api_keys (key_ref TEXT PRIMARY KEY, secret_value TEXT NOT NULL);
                 INSERT INTO api_keys (key_ref, secret_value) VALUES ('openai', 'sk-legacy-restore-secret-77777');
                 PRAGMA wal_checkpoint(TRUNCATE);",
            )
            .unwrap();
        }

        let live = Storage::open(&live_path).unwrap();
        live.restore_from(&legacy_bak).unwrap();

        {
            let conn = live.conn.lock().unwrap();
            let has_table: Option<i64> = conn
                .query_row(
                    "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'api_keys'",
                    [],
                    |row| row.get(0),
                )
                .optional()
                .unwrap();
            assert!(has_table.is_none(), "restored live DB must not retain legacy api_keys table");
        }

        for candidate in [&live_path, &PathBuf::from(format!("{}-wal", live_path.display()))] {
            if let Ok(bytes) = fs::read(candidate) {
                assert!(
                    !bytes.windows(secret.len()).any(|w| w == secret.as_bytes()),
                    "restored file {} must not contain plaintext secret bytes",
                    candidate.display()
                );
            }
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn restore_from_backup_in_readonly_directory_succeeds() {
        use std::os::unix::fs::PermissionsExt;

        let dir = unique_temp_dir("ga-restore-readonly");
        let ro_dir = dir.join("readonly");
        fs::create_dir_all(&ro_dir).unwrap();
        let db_path = dir.join("live.db");
        let snap_path = ro_dir.join("snap.db");

        let storage = Storage::open(&db_path).unwrap();
        storage
            .save_history(&HistoryEntryInput {
                source_text: "Readonly restore works.".into(),
                provider_id: "openai".into(),
                action_id: "analyze".into(),
                raw_json: "{}".into(),
                latency_ms: 5,
            })
            .unwrap();
        storage.backup_to(&snap_path).unwrap();

        // Make backup directory read-only (0o555) to simulate Time Machine or mounted images.
        fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o555)).unwrap();
        let res = storage.restore_from(&snap_path);
        fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o755)).unwrap();

        res.expect("restore from backup in read-only directory must succeed");
        let rows = storage.list_history(10, 0).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].source_text, "Readonly restore works.");

        let _ = fs::remove_dir_all(&dir);
    }
}
