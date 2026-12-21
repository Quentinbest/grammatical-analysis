use std::collections::HashMap;
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};

use super::{unix_timestamp_secs, Storage, StorageError};

pub const DEFAULT_KEYCHAIN_SERVICE: &str = "com.grammatical-analysis.app";
pub const PREF_SECRETS_MIGRATED_V1: &str = "secrets_migrated_v1";

#[derive(Debug, thiserror::Error)]
pub enum SecretError {
    #[error("secret io error: {0}")]
    Io(String),
    #[error("keychain error: {0}")]
    Keychain(String),
    #[error("secret storage error: {0}")]
    Storage(String),
    #[error("secret validation error: {0}")]
    Validation(String),
}

impl From<StorageError> for SecretError {
    fn from(err: StorageError) -> Self {
        Self::Storage(err.to_string())
    }
}

pub trait SecretStore: Send + Sync {
    fn get(&self, key_ref: &str) -> Result<Option<String>, SecretError>;
    fn set(&self, key_ref: &str, value: &str) -> Result<(), SecretError>;
    fn delete(&self, key_ref: &str) -> Result<(), SecretError>;
}

#[derive(Debug, Default)]
pub struct InMemorySecretStore {
    entries: Mutex<HashMap<String, String>>,
}

impl InMemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SecretStore for InMemorySecretStore {
    fn get(&self, key_ref: &str) -> Result<Option<String>, SecretError> {
        let trimmed_ref = key_ref.trim();
        if trimmed_ref.is_empty() {
            return Ok(None);
        }
        let guard = self
            .entries
            .lock()
            .map_err(|_| SecretError::Storage("in-memory secret store lock poisoned".into()))?;
        Ok(guard.get(trimmed_ref).cloned())
    }

    fn set(&self, key_ref: &str, value: &str) -> Result<(), SecretError> {
        let trimmed_ref = key_ref.trim();
        if trimmed_ref.is_empty() {
            return Err(SecretError::Validation("api key ref cannot be empty".into()));
        }
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| SecretError::Storage("in-memory secret store lock poisoned".into()))?;
        guard.insert(trimmed_ref.to_string(), value.to_string());
        Ok(())
    }

    fn delete(&self, key_ref: &str) -> Result<(), SecretError> {
        let trimmed_ref = key_ref.trim();
        if trimmed_ref.is_empty() {
            return Ok(());
        }
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| SecretError::Storage("in-memory secret store lock poisoned".into()))?;
        guard.remove(trimmed_ref);
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct KeychainSecretStore {
    service: String,
}

impl KeychainSecretStore {
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }
}

impl Default for KeychainSecretStore {
    fn default() -> Self {
        Self::new(DEFAULT_KEYCHAIN_SERVICE)
    }
}

#[cfg(target_os = "macos")]
mod macos_keychain {
    use std::ffi::{c_char, c_void, CStr};
    use std::ptr;

    use super::{KeychainSecretStore, SecretError, SecretStore};

    type CFTypeRef = *const c_void;
    type CFStringRef = *const c_void;
    type CFDataRef = *const c_void;
    type CFDictionaryRef = *const c_void;
    type CFAllocatorRef = *const c_void;
    type CFIndex = isize;
    type CFTypeID = usize;
    type CFStringEncoding = u32;
    type OSStatus = i32;

    const K_CF_STRING_ENCODING_UTF8: CFStringEncoding = 0x0800_0100;
    const ERR_SEC_SUCCESS: OSStatus = 0;
    const ERR_SEC_DUPLICATE_ITEM: OSStatus = -25299;
    const ERR_SEC_ITEM_NOT_FOUND: OSStatus = -25300;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        #[link_name = "kCFBooleanTrue"]
        static K_CF_BOOLEAN_TRUE: CFTypeRef;
        #[link_name = "kCFTypeDictionaryKeyCallBacks"]
        static K_CF_TYPE_DICT_KEY_CALLBACKS: c_void;
        #[link_name = "kCFTypeDictionaryValueCallBacks"]
        static K_CF_TYPE_DICT_VALUE_CALLBACKS: c_void;

        fn CFRelease(cf: CFTypeRef);
        fn CFGetTypeID(cf: CFTypeRef) -> CFTypeID;
        fn CFDataGetTypeID() -> CFTypeID;
        fn CFDataCreate(alloc: CFAllocatorRef, bytes: *const u8, length: CFIndex) -> CFDataRef;
        fn CFDataGetLength(the_data: CFDataRef) -> CFIndex;
        fn CFDataGetBytePtr(the_data: CFDataRef) -> *const u8;
        fn CFStringCreateWithBytes(
            alloc: CFAllocatorRef,
            bytes: *const u8,
            num_bytes: CFIndex,
            encoding: CFStringEncoding,
            is_external_representation: u8,
        ) -> CFStringRef;
        fn CFStringGetLength(the_string: CFStringRef) -> CFIndex;
        fn CFStringGetMaximumSizeForEncoding(length: CFIndex, enc: CFStringEncoding) -> CFIndex;
        fn CFStringGetCString(
            the_string: CFStringRef,
            buffer: *mut c_char,
            buffer_size: CFIndex,
            encoding: CFStringEncoding,
        ) -> u8;
        fn CFDictionaryCreate(
            allocator: CFAllocatorRef,
            keys: *const CFTypeRef,
            values: *const CFTypeRef,
            num_values: CFIndex,
            key_call_backs: *const c_void,
            value_call_backs: *const c_void,
        ) -> CFDictionaryRef;
    }

    #[link(name = "Security", kind = "framework")]
    extern "C" {
        #[link_name = "kSecClass"]
        static K_SEC_CLASS: CFTypeRef;
        #[link_name = "kSecClassGenericPassword"]
        static K_SEC_CLASS_GENERIC_PASSWORD: CFTypeRef;
        #[link_name = "kSecAttrService"]
        static K_SEC_ATTR_SERVICE: CFTypeRef;
        #[link_name = "kSecAttrAccount"]
        static K_SEC_ATTR_ACCOUNT: CFTypeRef;
        #[link_name = "kSecValueData"]
        static K_SEC_VALUE_DATA: CFTypeRef;
        #[link_name = "kSecReturnData"]
        static K_SEC_RETURN_DATA: CFTypeRef;
        #[link_name = "kSecMatchLimit"]
        static K_SEC_MATCH_LIMIT: CFTypeRef;
        #[link_name = "kSecMatchLimitOne"]
        static K_SEC_MATCH_LIMIT_ONE: CFTypeRef;

        fn SecItemCopyMatching(query: CFDictionaryRef, result: *mut CFTypeRef) -> OSStatus;
        fn SecItemAdd(attributes: CFDictionaryRef, result: *mut CFTypeRef) -> OSStatus;
        fn SecItemUpdate(query: CFDictionaryRef, attrs: CFDictionaryRef) -> OSStatus;
        fn SecItemDelete(query: CFDictionaryRef) -> OSStatus;
        fn SecCopyErrorMessageString(status: OSStatus, reserved: *mut c_void) -> CFStringRef;
    }

    struct CfGuard(CFTypeRef);

    impl Drop for CfGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0) };
            }
        }
    }

    fn create_cfstring(text: &str) -> Result<CfGuard, SecretError> {
        let ptr = unsafe {
            CFStringCreateWithBytes(
                ptr::null(),
                text.as_ptr(),
                text.len() as CFIndex,
                K_CF_STRING_ENCODING_UTF8,
                0,
            )
        };
        if ptr.is_null() {
            return Err(SecretError::Keychain("failed to allocate CFString".into()));
        }
        Ok(CfGuard(ptr))
    }

    fn create_cfdata(bytes: &[u8]) -> Result<CfGuard, SecretError> {
        let ptr = unsafe { CFDataCreate(ptr::null(), bytes.as_ptr(), bytes.len() as CFIndex) };
        if ptr.is_null() {
            return Err(SecretError::Keychain("failed to allocate CFData".into()));
        }
        Ok(CfGuard(ptr))
    }

    fn create_cfdict(keys: &[CFTypeRef], values: &[CFTypeRef]) -> Result<CfGuard, SecretError> {
        debug_assert_eq!(keys.len(), values.len());
        let ptr = unsafe {
            CFDictionaryCreate(
                ptr::null(),
                keys.as_ptr(),
                values.as_ptr(),
                keys.len() as CFIndex,
                &K_CF_TYPE_DICT_KEY_CALLBACKS as *const c_void,
                &K_CF_TYPE_DICT_VALUE_CALLBACKS as *const c_void,
            )
        };
        if ptr.is_null() {
            return Err(SecretError::Keychain("failed to allocate CFDictionary".into()));
        }
        Ok(CfGuard(ptr))
    }

    fn cfstring_to_string(cf_str: CFStringRef) -> Option<String> {
        if cf_str.is_null() {
            return None;
        }
        let utf16_len = unsafe { CFStringGetLength(cf_str) };
        if utf16_len <= 0 {
            return Some(String::new());
        }
        let max_size = unsafe {
            CFStringGetMaximumSizeForEncoding(utf16_len, K_CF_STRING_ENCODING_UTF8)
        }
        .saturating_add(1);
        if max_size <= 0 {
            return None;
        }
        let mut buf = vec![0u8; max_size as usize];
        let ok = unsafe {
            CFStringGetCString(
                cf_str,
                buf.as_mut_ptr().cast::<c_char>(),
                max_size,
                K_CF_STRING_ENCODING_UTF8,
            )
        };
        if ok == 0 {
            return None;
        }
        CStr::from_bytes_until_nul(&buf)
            .ok()
            .and_then(|cstr| cstr.to_str().ok())
            .map(str::to_owned)
    }

    fn format_os_status(status: OSStatus) -> String {
        let msg_ptr = unsafe { SecCopyErrorMessageString(status, ptr::null_mut()) };
        if !msg_ptr.is_null() {
            let guard = CfGuard(msg_ptr);
            if let Some(msg) = cfstring_to_string(guard.0) {
                return format!("OSStatus {status}: {msg}");
            }
        }
        format!("OSStatus {status}")
    }

    impl SecretStore for KeychainSecretStore {
        fn get(&self, key_ref: &str) -> Result<Option<String>, SecretError> {
            let trimmed_ref = key_ref.trim();
            if trimmed_ref.is_empty() {
                return Ok(None);
            }
            let service_cf = create_cfstring(&self.service)?;
            let account_cf = create_cfstring(trimmed_ref)?;
            let query = unsafe {
                create_cfdict(
                    &[
                        K_SEC_CLASS,
                        K_SEC_ATTR_SERVICE,
                        K_SEC_ATTR_ACCOUNT,
                        K_SEC_RETURN_DATA,
                        K_SEC_MATCH_LIMIT,
                    ],
                    &[
                        K_SEC_CLASS_GENERIC_PASSWORD,
                        service_cf.0,
                        account_cf.0,
                        K_CF_BOOLEAN_TRUE,
                        K_SEC_MATCH_LIMIT_ONE,
                    ],
                )?
            };

            let mut result: CFTypeRef = ptr::null();
            let status = unsafe { SecItemCopyMatching(query.0, &mut result) };
            if status == ERR_SEC_ITEM_NOT_FOUND {
                return Ok(None);
            }
            if status != ERR_SEC_SUCCESS {
                return Err(SecretError::Keychain(format_os_status(status)));
            }
            if result.is_null() {
                return Ok(None);
            }
            let result_guard = CfGuard(result);
            if unsafe { CFGetTypeID(result_guard.0) != CFDataGetTypeID() } {
                return Err(SecretError::Keychain("non-CFData keychain payload".into()));
            }
            let len = unsafe { CFDataGetLength(result_guard.0) };
            if len <= 0 {
                return Ok(Some(String::new()));
            }
            let ptr = unsafe { CFDataGetBytePtr(result_guard.0) };
            if ptr.is_null() {
                return Err(SecretError::Keychain("null CFData pointer".into()));
            }
            let bytes = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
            String::from_utf8(bytes.to_vec())
                .map(Some)
                .map_err(|err| SecretError::Keychain(format!("invalid UTF-8 secret: {err}")))
        }

        fn set(&self, key_ref: &str, value: &str) -> Result<(), SecretError> {
            let trimmed_ref = key_ref.trim();
            if trimmed_ref.is_empty() {
                return Err(SecretError::Validation("api key ref cannot be empty".into()));
            }
            let service_cf = create_cfstring(&self.service)?;
            let account_cf = create_cfstring(trimmed_ref)?;
            let data_cf = create_cfdata(value.as_bytes())?;
            let add_attrs = unsafe {
                create_cfdict(
                    &[K_SEC_CLASS, K_SEC_ATTR_SERVICE, K_SEC_ATTR_ACCOUNT, K_SEC_VALUE_DATA],
                    &[K_SEC_CLASS_GENERIC_PASSWORD, service_cf.0, account_cf.0, data_cf.0],
                )?
            };

            let status = unsafe { SecItemAdd(add_attrs.0, ptr::null_mut()) };
            if status == ERR_SEC_SUCCESS {
                return Ok(());
            }
            if status == ERR_SEC_DUPLICATE_ITEM {
                let query = unsafe {
                    create_cfdict(
                        &[K_SEC_CLASS, K_SEC_ATTR_SERVICE, K_SEC_ATTR_ACCOUNT],
                        &[K_SEC_CLASS_GENERIC_PASSWORD, service_cf.0, account_cf.0],
                    )?
                };
                let update_attrs = unsafe { create_cfdict(&[K_SEC_VALUE_DATA], &[data_cf.0])? };
                let update_status = unsafe { SecItemUpdate(query.0, update_attrs.0) };
                if update_status == ERR_SEC_SUCCESS {
                    return Ok(());
                }
                return Err(SecretError::Keychain(format_os_status(update_status)));
            }
            Err(SecretError::Keychain(format_os_status(status)))
        }

        fn delete(&self, key_ref: &str) -> Result<(), SecretError> {
            let trimmed_ref = key_ref.trim();
            if trimmed_ref.is_empty() {
                return Ok(());
            }
            let service_cf = create_cfstring(&self.service)?;
            let account_cf = create_cfstring(trimmed_ref)?;
            let query = unsafe {
                create_cfdict(
                    &[K_SEC_CLASS, K_SEC_ATTR_SERVICE, K_SEC_ATTR_ACCOUNT],
                    &[K_SEC_CLASS_GENERIC_PASSWORD, service_cf.0, account_cf.0],
                )?
            };
            let status = unsafe { SecItemDelete(query.0) };
            if status == ERR_SEC_SUCCESS || status == ERR_SEC_ITEM_NOT_FOUND {
                return Ok(());
            }
            Err(SecretError::Keychain(format_os_status(status)))
        }
    }
}

#[cfg(not(target_os = "macos"))]
impl SecretStore for KeychainSecretStore {
    fn get(&self, _key_ref: &str) -> Result<Option<String>, SecretError> {
        Err(SecretError::Keychain(
            "KeychainSecretStore is only supported on macOS".into(),
        ))
    }

    fn set(&self, _key_ref: &str, _value: &str) -> Result<(), SecretError> {
        Err(SecretError::Keychain(
            "KeychainSecretStore is only supported on macOS".into(),
        ))
    }

    fn delete(&self, _key_ref: &str) -> Result<(), SecretError> {
        Err(SecretError::Keychain(
            "KeychainSecretStore is only supported on macOS".into(),
        ))
    }
}

impl Storage {
    pub(super) fn init_api_key_refs_schema(conn: &Connection) -> Result<(), StorageError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS api_key_refs (
                key_ref TEXT PRIMARY KEY NOT NULL,
                updated_at INTEGER NOT NULL DEFAULT (unixepoch())
            );",
        )?;
        let migrated: Option<String> = conn
            .query_row(
                "SELECT value FROM app_preferences WHERE key = ?1",
                params![PREF_SECRETS_MIGRATED_V1],
                |row| row.get(0),
            )
            .optional()?;
        if migrated.as_deref() == Some("1") {
            let exists: Option<i64> = conn
                .query_row(
                    "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'api_keys'",
                    [],
                    |row| row.get(0),
                )
                .optional()?;
            if exists.is_some() {
                let row_count: i64 =
                    conn.query_row("SELECT COUNT(*) FROM api_keys", [], |row| row.get(0))?;
                if row_count == 0 {
                    conn.execute_batch("DROP TABLE IF EXISTS api_keys;")?;
                }
            }
        }
        Ok(())
    }

    pub fn upsert_api_key_ref(&self, key_ref: &str) -> Result<(), StorageError> {
        let trimmed_ref = key_ref.trim();
        if trimmed_ref.is_empty() {
            return Err(StorageError::Validation("api key ref cannot be empty".into()));
        }
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO api_key_refs (key_ref, updated_at)
                 VALUES (?1, ?2)
                 ON CONFLICT(key_ref) DO UPDATE SET updated_at = excluded.updated_at",
                params![trimmed_ref, unix_timestamp_secs()],
            )?;
            Ok(())
        })
    }

    pub fn delete_api_key_ref(&self, key_ref: &str) -> Result<(), StorageError> {
        let trimmed_ref = key_ref.trim();
        if trimmed_ref.is_empty() {
            return Ok(());
        }
        self.with_conn(|conn| {
            conn.execute("DELETE FROM api_key_refs WHERE key_ref = ?1", params![trimmed_ref])?;
            Ok(())
        })
    }

    pub fn list_api_key_refs(&self) -> Result<Vec<String>, StorageError> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare("SELECT key_ref FROM api_key_refs ORDER BY key_ref ASC")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MigrationReport {
    pub migrated: usize,
    pub failed: usize,
    pub scrubbed_db: bool,
}

fn legacy_api_keys_table_exists(storage: &Storage) -> Result<bool, SecretError> {
    storage
        .with_conn(|conn| {
            let exists: Option<i64> = conn
                .query_row(
                    "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'api_keys'",
                    [],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(exists.is_some())
        })
        .map_err(SecretError::from)
}

fn read_legacy_api_keys(storage: &Storage) -> Result<Vec<(String, String)>, SecretError> {
    storage
        .with_conn(|conn| {
            let mut stmt =
                conn.prepare("SELECT key_ref, secret_value FROM api_keys ORDER BY key_ref ASC")?;
            let rows = stmt
                .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .map_err(SecretError::from)
}

fn delete_legacy_api_key(storage: &Storage, raw_key_ref: &str) -> Result<(), SecretError> {
    storage
        .with_conn(|conn| {
            conn.execute("DELETE FROM api_keys WHERE key_ref = ?1", params![raw_key_ref])?;
            Ok(())
        })
        .map_err(SecretError::from)
}

fn scrub_legacy_api_keys_db(storage: &Storage) -> Result<(), SecretError> {
    storage
        .with_conn(|conn| {
            conn.execute_batch(
                "DELETE FROM api_keys;
                 DROP TABLE IF EXISTS api_keys;
                 PRAGMA wal_checkpoint(TRUNCATE);
                 VACUUM;
                 PRAGMA wal_checkpoint(TRUNCATE);",
            )?;
            Ok(())
        })
        .map_err(SecretError::from)
}

pub fn migrate_sqlite_api_keys_once(
    storage: &Storage,
    secrets: &dyn SecretStore,
) -> Result<MigrationReport, SecretError> {
    let table_exists = legacy_api_keys_table_exists(storage)?;
    let already_migrated =
        storage.get_preference(PREF_SECRETS_MIGRATED_V1)?.as_deref() == Some("1");

    if !table_exists {
        if !already_migrated {
            storage.set_preference(PREF_SECRETS_MIGRATED_V1, "1")?;
        }
        return Ok(MigrationReport::default());
    }

    let rows = read_legacy_api_keys(storage)?;
    let mut report = MigrationReport::default();

    for (raw_key_ref, raw_secret) in rows {
        let trimmed_ref = raw_key_ref.trim();
        let trimmed_secret = raw_secret.trim();
        if trimmed_ref.is_empty() || trimmed_secret.is_empty() {
            delete_legacy_api_key(storage, &raw_key_ref)?;
            continue;
        }

        let write_and_verify = secrets
            .set(trimmed_ref, trimmed_secret)
            .and_then(|()| secrets.get(trimmed_ref));

        match write_and_verify {
            Ok(Some(read_back)) if read_back == trimmed_secret => {
                storage.upsert_api_key_ref(trimmed_ref)?;
                delete_legacy_api_key(storage, &raw_key_ref)?;
                report.migrated += 1;
            }
            _ => {
                report.failed += 1;
            }
        }
    }

    if report.failed == 0 {
        scrub_legacy_api_keys_db(storage)?;
        storage.set_preference(PREF_SECRETS_MIGRATED_V1, "1")?;
        report.scrubbed_db = true;
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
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
}
