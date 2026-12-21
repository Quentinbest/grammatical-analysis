use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::params;

use super::{
    legacy_api_keys_table_exists, migrate_sqlite_api_keys_once, read_legacy_api_keys,
    InMemorySecretStore, MigrationReport, SecretError, SecretStore, PREF_SECRETS_MIGRATED_V1,
};
use crate::storage::Storage;

fn temp_db_path(label: &str) -> (PathBuf, PathBuf) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "ga_secrets_test_{label}_{}_{}",
        std::process::id(),
        nanos
    ));
    let db_path = dir.join("grammatical_analysis.db");
    (dir, db_path)
}

fn seed_legacy_api_key(storage: &Storage, key_ref: &str, secret_value: &str) {
    storage
        .with_conn(|conn| {
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS api_keys (
                    key_ref TEXT PRIMARY KEY NOT NULL,
                    secret_value TEXT NOT NULL,
                    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
                );",
            )?;
            conn.execute(
                "INSERT INTO api_keys (key_ref, secret_value, updated_at)
                 VALUES (?1, ?2, 1700000000)
                 ON CONFLICT(key_ref) DO UPDATE SET secret_value = excluded.secret_value",
                params![key_ref, secret_value],
            )?;
            Ok(())
        })
        .expect("seed legacy api_keys row");
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn in_memory_secret_store_round_trips_set_get_and_delete() {
    let store = InMemorySecretStore::new();
    assert_eq!(store.get("key:openai").expect("get missing"), None);

    store.set("key:openai", "sk-test-123").expect("set secret");
    assert_eq!(store.get("key:openai").expect("get").as_deref(), Some("sk-test-123"));

    store.set("key:openai", "sk-test-updated").expect("overwrite");
    assert_eq!(store.get("key:openai").expect("get").as_deref(), Some("sk-test-updated"));

    store.delete("key:openai").expect("delete");
    assert_eq!(store.get("key:openai").expect("get deleted"), None);
}

#[test]
fn migrate_sqlite_api_keys_once_migrates_and_scrubs_db_and_wal_bytes() {
    let (tmp_dir, db_path) = temp_db_path("full_scrub");
    let secret = "sk-live-secret-987654321";

    let storage = Storage::open(&db_path).expect("open temp db");
    seed_legacy_api_key(&storage, "key:openai", secret);

    let store = InMemorySecretStore::new();
    let report = migrate_sqlite_api_keys_once(&storage, &store).expect("run migration");
    assert_eq!(
        report,
        MigrationReport { migrated: 1, failed: 0, scrubbed_db: true }
    );
    assert_eq!(store.get("key:openai").expect("read secret").as_deref(), Some(secret));
    assert_eq!(storage.list_api_key_refs().expect("list refs"), vec!["key:openai"]);
    assert!(!legacy_api_keys_table_exists(&storage).expect("check dropped"));
    assert_eq!(
        storage.get_preference(PREF_SECRETS_MIGRATED_V1).expect("pref").as_deref(),
        Some("1")
    );
    drop(storage);

    let db_bytes = std::fs::read(&db_path).expect("read db file");
    assert!(!contains_bytes(&db_bytes, secret.as_bytes()), "db still has secret bytes");
    let wal_path = PathBuf::from(format!("{}-wal", db_path.display()));
    if wal_path.exists() {
        let wal_bytes = std::fs::read(&wal_path).expect("read wal file");
        assert!(!contains_bytes(&wal_bytes, secret.as_bytes()), "wal still has secret bytes");
    }

    let reopened = Storage::open(&db_path).expect("reopen migrated db");
    assert!(!legacy_api_keys_table_exists(&reopened).expect("check reopened"));
    assert_eq!(
        migrate_sqlite_api_keys_once(&reopened, &store).expect("second run"),
        MigrationReport::default()
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

struct FailingSecondKeyStore {
    inner: InMemorySecretStore,
    reject_key: String,
    rejected_attempts: AtomicUsize,
}

impl SecretStore for FailingSecondKeyStore {
    fn get(&self, key_ref: &str) -> Result<Option<String>, SecretError> {
        self.inner.get(key_ref)
    }

    fn set(&self, key_ref: &str, value: &str) -> Result<(), SecretError> {
        if key_ref.trim() == self.reject_key {
            self.rejected_attempts.fetch_add(1, Ordering::SeqCst);
            return Err(SecretError::Keychain("simulated keychain failure".into()));
        }
        self.inner.set(key_ref, value)
    }

    fn delete(&self, key_ref: &str) -> Result<(), SecretError> {
        self.inner.delete(key_ref)
    }
}

#[test]
fn migrate_sqlite_api_keys_once_is_idempotent_across_partial_failure() {
    let (tmp_dir, db_path) = temp_db_path("partial_failure");
    let storage = Storage::open(&db_path).expect("open temp db");
    seed_legacy_api_key(&storage, "key:anthropic", "sk-ant-first-111");
    seed_legacy_api_key(&storage, "key:openai", "sk-oai-second-222");

    let failing_store = FailingSecondKeyStore {
        inner: InMemorySecretStore::new(),
        reject_key: "key:openai".into(),
        rejected_attempts: AtomicUsize::new(0),
    };

    let first = migrate_sqlite_api_keys_once(&storage, &failing_store).expect("first run");
    assert_eq!(first, MigrationReport { migrated: 1, failed: 1, scrubbed_db: false });
    assert_eq!(failing_store.rejected_attempts.load(Ordering::SeqCst), 1);
    assert_eq!(
        failing_store.get("key:anthropic").expect("key 1").as_deref(),
        Some("sk-ant-first-111")
    );
    assert_eq!(failing_store.get("key:openai").expect("key 2"), None);
    assert!(legacy_api_keys_table_exists(&storage).expect("api_keys retained"));
    assert_eq!(
        read_legacy_api_keys(&storage).expect("remaining rows"),
        vec![("key:openai".to_string(), "sk-oai-second-222".to_string())]
    );
    assert_eq!(storage.list_api_key_refs().expect("refs"), vec!["key:anthropic"]);

    let second =
        migrate_sqlite_api_keys_once(&storage, &failing_store.inner).expect("second run");
    assert_eq!(second, MigrationReport { migrated: 1, failed: 0, scrubbed_db: true });
    assert_eq!(
        failing_store.inner.get("key:openai").expect("key 2").as_deref(),
        Some("sk-oai-second-222")
    );
    assert!(!legacy_api_keys_table_exists(&storage).expect("table dropped"));
    assert_eq!(
        storage.list_api_key_refs().expect("refs after retry"),
        vec!["key:anthropic", "key:openai"]
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn fresh_db_has_no_api_keys_table_and_reopen_preserves_schema_version() {
    let (tmp_dir, db_path) = temp_db_path("fresh_schema");
    let storage = Storage::open(&db_path).expect("open fresh db");
    assert!(!legacy_api_keys_table_exists(&storage).expect("check fresh"));
    let ver_1: i64 = storage
        .with_conn(|c| c.query_row("PRAGMA schema_version", [], |r| r.get(0)).map_err(Into::into))
        .expect("schema_version 1");
    drop(storage);
    let reopened = Storage::open(&db_path).expect("reopen fresh db");
    let ver_2: i64 = reopened
        .with_conn(|c| c.query_row("PRAGMA schema_version", [], |r| r.get(0)).map_err(Into::into))
        .expect("schema_version 2");
    assert_eq!(ver_1, ver_2);
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn stale_legacy_api_keys_never_overwrites_rotated_or_resurrects_deleted_secrets() {
    let (tmp_dir, db_path) = temp_db_path("stale_replay");
    let storage = Storage::open(&db_path).expect("open db");
    seed_legacy_api_key(&storage, "key:openai", "sk-old-revoked");
    seed_legacy_api_key(&storage, "key:anthropic", "sk-ant-deleted");
    let store = InMemorySecretStore::new();
    store.set("key:openai", "sk-new-rotated").expect("rotate");
    storage.delete_legacy_api_key_if_present("key:anthropic").expect("clear deleted");
    let report = migrate_sqlite_api_keys_once(&storage, &store).expect("migrate");
    assert_eq!(report, MigrationReport { migrated: 0, failed: 0, scrubbed_db: true });
    assert_eq!(store.get("key:openai").expect("oai").as_deref(), Some("sk-new-rotated"));
    assert_eq!(store.get("key:anthropic").expect("ant"), None);
    assert_eq!(storage.list_api_key_refs().expect("refs"), vec!["key:openai"]);
    let _ = std::fs::remove_dir_all(&tmp_dir);
}
