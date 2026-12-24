use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

pub const DEFAULT_LOG_FILE_NAME: &str = "grammatical-analysis.log";
pub const MAX_LOG_FILE_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_ROTATED_LOG_FILES: usize = 5;

const REDACTED_FIELDS: &[&str] = &[
    "api_key",
    "apikey",
    "secret",
    "secret_value",
    "token",
    "authorization",
    "auth_header",
    "cookie",
    "credential",
    "private_key",
    "password",
    "source_text",
    "sentence",
    "prose",
    "raw_json",
    "user_prompt",
    "system_prompt",
    "clipboard_text",
];

const SECRET_PREFIXES: &[&str] = &[
    "sk-ant-",
    "sk-proj-",
    "sk-",
    "AIza",
    "ghp_",
    "gho_",
    "xoxb-",
    "xoxp-",
    "AKIA",
];

static ACTIVE_LOG_DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn default_log_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    if let Ok(home) = std::env::var("HOME") {
        let trimmed = home.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed)
                .join("Library")
                .join("Logs")
                .join("com.grammaticalanalysis.app");
        }
    }
    std::env::temp_dir()
        .join("grammatical-analysis")
        .join("logs")
}

pub fn active_log_dir() -> PathBuf {
    ACTIVE_LOG_DIR
        .get()
        .cloned()
        .unwrap_or_else(default_log_dir)
}

pub fn init_logging(log_dir: Option<PathBuf>) -> PathBuf {
    let dir = log_dir.unwrap_or_else(default_log_dir);
    let _ = fs::create_dir_all(&dir);
    let _ = ACTIVE_LOG_DIR.set(dir.clone());
    let subscriber = RedactingFileSubscriber::new(
        dir.clone(),
        DEFAULT_LOG_FILE_NAME,
        MAX_LOG_FILE_BYTES,
        MAX_ROTATED_LOG_FILES,
    );
    let _ = tracing::subscriber::set_global_default(subscriber);
    dir
}

pub fn is_redacted_field_name(name: &str) -> bool {
    let normalized: String = name
        .chars()
        .filter(|c| *c != '_' && *c != '-')
        .map(|c| c.to_ascii_lowercase())
        .collect();
    REDACTED_FIELDS.iter().any(|needle| {
        let norm_needle: String = needle.chars().filter(|c| *c != '_' && *c != '-').collect();
        normalized == norm_needle || normalized.ends_with(&norm_needle)
    })
}

pub fn redact_sensitive_text(input: &str) -> String {
    let mut out = scrub_prefixed_tokens(input);
    out = scrub_authorization_header(&out);
    out = scrub_auth_scheme(&out, "bearer");
    out = scrub_auth_scheme(&out, "basic");
    out = scrub_auth_scheme(&out, "digest");
    for key in [
        "x-api-key",
        "x-goog-api-key",
        "anthropic-api-key",
        "authorization",
        "api_key",
        "apikey",
        "access_token",
        "password",
        "secret_value",
        "secretvalue",
        "secret",
        "token",
        "key",
    ] {
        out = scrub_labeled_secret(&out, key);
    }
    out
}

fn is_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'+' | b'/' | b'=')
}

fn scrub_prefixed_tokens(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        let mut matched = false;
        if prev_ok {
            for prefix in SECRET_PREFIXES {
                if bytes[i..].starts_with(prefix.as_bytes()) {
                    let mut end = i + prefix.len();
                    while end < bytes.len() && is_token_byte(bytes[end]) {
                        end += 1;
                    }
                    if end - i >= prefix.len() + 6 {
                        out.push_str("[REDACTED]");
                        i = end;
                        matched = true;
                        break;
                    }
                }
            }
        }
        if !matched {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn scrub_authorization_header(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let needle = "authorization";
    if !lower.contains(needle) {
        return input.to_string();
    }
    let bytes = input.as_bytes();
    let lower_bytes = lower.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        if prev_ok && lower_bytes[i..].starts_with(needle.as_bytes()) {
            let mut j = i + needle.len();
            if j < bytes.len() && bytes[j] == b':' {
                j += 1;
                while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
                    j += 1;
                }
                out.push_str(&input[i..j]);
                i = j;
                let start = i;
                while i < bytes.len() && !matches!(bytes[i], b'\r' | b'\n') {
                    i += 1;
                }
                if i > start {
                    out.push_str("[REDACTED]");
                }
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn scrub_auth_scheme(input: &str, scheme_lower: &str) -> String {
    let lower = input.to_ascii_lowercase();
    if !lower.contains(scheme_lower) {
        return input.to_string();
    }
    let bytes = input.as_bytes();
    let lower_bytes = lower.as_bytes();
    let scheme_bytes = scheme_lower.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        if prev_ok
            && lower_bytes[i..].starts_with(scheme_bytes)
            && i + scheme_bytes.len() < bytes.len()
            && matches!(bytes[i + scheme_bytes.len()], b' ' | b'\t')
        {
            out.push_str(&input[i..i + scheme_bytes.len()]);
            i += scheme_bytes.len();
            while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
                out.push(bytes[i] as char);
                i += 1;
            }
            let start = i;
            while i < bytes.len()
                && !bytes[i].is_ascii_whitespace()
                && !matches!(bytes[i], b'"' | b'\'' | b',' | b'}' | b')' | b';' | b'\\')
            {
                i += 1;
            }
            if i > start {
                out.push_str("[REDACTED]");
            }
        } else {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn scrub_labeled_secret(input: &str, key_lower: &str) -> String {
    let lower = input.to_ascii_lowercase();
    if !lower.contains(key_lower) {
        return input.to_string();
    }
    let bytes = input.as_bytes();
    let lower_bytes = lower.as_bytes();
    let key_bytes = key_lower.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        let prev_ok = i == 0
            || (!bytes[i - 1].is_ascii_alphanumeric() && !matches!(bytes[i - 1], b'_' | b'-'));
        let is_query_param = i > 0 && matches!(bytes[i - 1], b'?' | b'&');
        if prev_ok && lower_bytes[i..].starts_with(key_bytes) {
            let mut j = i + key_bytes.len();
            // Allow optional closing quote after JSON key: "api_key": "..." or \"api_key\": \"...\"
            if j + 1 < bytes.len() && bytes[j] == b'\\' && matches!(bytes[j + 1], b'"' | b'\'') {
                j += 2;
            } else if j < bytes.len() && matches!(bytes[j], b'"' | b'\'') {
                j += 1;
            }
            while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
                j += 1;
            }
            if j < bytes.len() && matches!(bytes[j], b':' | b'=') {
                j += 1;
                while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
                    j += 1;
                }
                out.push_str(&input[i..j]);
                i = j;
                // Handle escaped quote \"...\" or plain quote "..." or '...'
                if i + 1 < bytes.len() && bytes[i] == b'\\' && matches!(bytes[i + 1], b'"' | b'\'')
                {
                    let q = bytes[i + 1];
                    out.push('\\');
                    out.push(q as char);
                    i += 2;
                    let start = i;
                    while i < bytes.len() {
                        if bytes[i] == b'\\' && i + 1 < bytes.len() && bytes[i + 1] == q {
                            break;
                        }
                        if bytes[i] == q {
                            break;
                        }
                        i += 1;
                    }
                    if i > start {
                        out.push_str("[REDACTED]");
                    }
                } else if i < bytes.len() && matches!(bytes[i], b'"' | b'\'') {
                    let q = bytes[i];
                    out.push(q as char);
                    i += 1;
                    let start = i;
                    while i < bytes.len() {
                        if bytes[i] == b'\\' && i + 1 < bytes.len() {
                            // Consume escaped character (e.g. \") as part of the secret value.
                            i += 2;
                            continue;
                        }
                        if bytes[i] == q {
                            break;
                        }
                        i += 1;
                    }
                    if i > start {
                        out.push_str("[REDACTED]");
                    }
                } else {
                    let start = i;
                    while i < bytes.len()
                        && !bytes[i].is_ascii_whitespace()
                        && !matches!(bytes[i], b'"' | b'\'' | b',' | b'}' | b')' | b';')
                        && !(is_query_param && bytes[i] == b'&')
                    {
                        i += 1;
                    }
                    if i > start {
                        out.push_str("[REDACTED]");
                    }
                }
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub struct RotatingLogWriter {
    dir: PathBuf,
    file_name: String,
    max_bytes: u64,
    max_files: usize,
    file: Option<File>,
    current_bytes: u64,
}

impl RotatingLogWriter {
    pub fn new(dir: PathBuf, file_name: impl Into<String>, max_bytes: u64, max_files: usize) -> Self {
        Self {
            dir,
            file_name: file_name.into(),
            max_bytes: max_bytes.max(1024),
            max_files: max_files.max(1),
            file: None,
            current_bytes: 0,
        }
    }

    pub fn active_path(&self) -> PathBuf {
        self.dir.join(&self.file_name)
    }

    pub fn write_line(&mut self, line: &str) -> std::io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        if self.file.is_none() {
            let path = self.active_path();
            self.current_bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            self.file = Some(OpenOptions::new().create(true).append(true).open(&path)?);
        }
        let needed = line.len() as u64 + 1;
        if self.current_bytes.saturating_add(needed) > self.max_bytes {
            self.rotate()?;
        }
        if let Some(file) = self.file.as_mut() {
            file.write_all(line.as_bytes())?;
            file.write_all(b"\n")?;
            file.flush()?;
            self.current_bytes = self.current_bytes.saturating_add(needed);
        }
        Ok(())
    }

    fn rotate(&mut self) -> std::io::Result<()> {
        self.file = None;
        for idx in (1..self.max_files).rev() {
            let src = self.rotated_path(idx);
            let dst = self.rotated_path(idx + 1);
            if src.exists() {
                let _ = fs::rename(&src, &dst);
            }
        }
        let active = self.active_path();
        if active.exists() {
            let _ = fs::rename(&active, self.rotated_path(1));
        }
        self.current_bytes = 0;
        self.file = Some(OpenOptions::new().create(true).append(true).open(&active)?);
        Ok(())
    }

    fn rotated_path(&self, index: usize) -> PathBuf {
        self.dir.join(format!("{}.{index}", self.file_name))
    }
}

struct RedactingFieldVisitor {
    message: String,
    fields: Vec<(String, String)>,
}

impl RedactingFieldVisitor {
    fn new() -> Self {
        Self {
            message: String::new(),
            fields: Vec::new(),
        }
    }

    fn record_value(&mut self, name: &str, raw: String) {
        let sanitized = if is_redacted_field_name(name) {
            "[REDACTED]".to_string()
        } else {
            redact_sensitive_text(&raw)
                .replace('\r', " ")
                .replace('\n', " ")
        };
        if name == "message" {
            self.message = sanitized;
        } else {
            self.fields.push((name.to_string(), sanitized));
        }
    }
}

impl Visit for RedactingFieldVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.record_value(field.name(), format!("{value:?}"));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.record_value(field.name(), value.to_string());
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.record_value(field.name(), value.to_string());
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.record_value(field.name(), value.to_string());
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.record_value(field.name(), value.to_string());
    }
}

pub struct RedactingFileSubscriber {
    writer: Arc<Mutex<RotatingLogWriter>>,
    next_span_id: AtomicU64,
    max_level: Level,
}

impl RedactingFileSubscriber {
    pub fn new(
        dir: PathBuf,
        file_name: impl Into<String>,
        max_bytes: u64,
        max_files: usize,
    ) -> Self {
        Self {
            writer: Arc::new(Mutex::new(RotatingLogWriter::new(
                dir, file_name, max_bytes, max_files,
            ))),
            next_span_id: AtomicU64::new(1),
            max_level: Level::INFO,
        }
    }
}

impl Subscriber for RedactingFileSubscriber {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        *metadata.level() <= self.max_level
    }

    fn new_span(&self, _span: &Attributes<'_>) -> Id {
        let id = self.next_span_id.fetch_add(1, Ordering::Relaxed);
        Id::from_u64(id.max(1))
    }

    fn record(&self, _span: &Id, _values: &Record<'_>) {}

    fn record_follows_from(&self, _span: &Id, _follows: &Id) {}

    fn event(&self, event: &Event<'_>) {
        if !self.enabled(event.metadata()) {
            return;
        }
        let mut visitor = RedactingFieldVisitor::new();
        event.record(&mut visitor);

        let ts_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let meta = event.metadata();
        let mut line = format!(
            "{{\"tsMs\":{ts_ms},\"level\":\"{}\",\"target\":\"{}\",\"message\":{}",
            meta.level(),
            meta.target(),
            serde_json::to_string(&visitor.message).unwrap_or_else(|_| "\"\"".into()),
        );
        if !visitor.fields.is_empty() {
            line.push_str(",\"fields\":{");
            for (idx, (k, v)) in visitor.fields.iter().enumerate() {
                if idx > 0 {
                    line.push(',');
                }
                let _ = write!(
                    line,
                    "{}:{}",
                    serde_json::to_string(k).unwrap_or_else(|_| "\"field\"".into()),
                    serde_json::to_string(v).unwrap_or_else(|_| "\"\"".into())
                );
            }
            line.push('}');
        }
        line.push('}');

        if let Ok(mut guard) = self.writer.lock() {
            let _ = guard.write_line(&line);
        }
    }

    fn enter(&self, _span: &Id) {}
    fn exit(&self, _span: &Id) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_api_keys_headers_and_sensitive_fields_before_disk_write() {
        let temp_dir = std::env::temp_dir().join(format!(
            "ga-logging-redact-test-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let sub = RedactingFileSubscriber::new(temp_dir.clone(), DEFAULT_LOG_FILE_NAME, 4096, 3);
        tracing::subscriber::with_default(sub, || {
            tracing::warn!(
                api_key = "sk-proj-supersecretkey1234567890",
                source_text = "The quick brown fox jumped over the lazy dog.",
                provider = "openai",
                "auth failed with Bearer sk-ant-api03-abcdef1234567890 and AIzaSyDummyKey123456789"
            );
        });

        let contents = fs::read_to_string(temp_dir.join(DEFAULT_LOG_FILE_NAME)).unwrap();
        assert!(!contents.contains("sk-proj-supersecretkey"));
        assert!(!contents.contains("sk-ant-api03"));
        assert!(!contents.contains("AIzaSyDummyKey"));
        assert!(!contents.contains("quick brown fox"));
        assert!(contents.contains("[REDACTED]"));
        assert!(contents.contains("\"provider\":\"openai\""));

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn rotates_log_files_when_size_limit_exceeded() {
        let temp_dir = std::env::temp_dir().join(format!(
            "ga-logging-rotate-test-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut writer = RotatingLogWriter::new(temp_dir.clone(), DEFAULT_LOG_FILE_NAME, 1024, 3);
        for i in 0..40 {
            writer
                .write_line(&format!("log line {i}: {}", "x".repeat(80)))
                .unwrap();
        }
        assert!(temp_dir.join(DEFAULT_LOG_FILE_NAME).exists());
        assert!(temp_dir.join(format!("{DEFAULT_LOG_FILE_NAME}.1")).exists());
        assert!(temp_dir.join(format!("{DEFAULT_LOG_FILE_NAME}.2")).exists());
        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn redacts_gateway_headers_query_keys_digest_and_preserves_normal_hyphenated_words() {
        let cases = [
            (
                "https://generativelanguage.googleapis.com/v1beta/openai?key=my-custom-gemini-token-999&alt=json",
                "my-custom-gemini-token-999",
            ),
            ("x-goog-api-key: my-custom-goog-key-888", "my-custom-goog-key-888"),
            (
                "anthropic-api-key: my-custom-ant-key-777",
                "my-custom-ant-key-777",
            ),
            (r#"{"secret": "my-secret-value-666"}"#, "my-secret-value-666"),
            (
                r#"{"access_token": "tok_live_abc123456789"}"#,
                "tok_live_abc123456789",
            ),
            ("https://example.com?token=customtoken123456", "customtoken123456"),
            (
                r#"x-api-key: "prefix\"escapedsecret999""#,
                "escapedsecret999",
            ),
            (
                r#"Authorization: Digest username="alice", response="deadbeef123456""#,
                "deadbeef123456",
            ),
            ("x-api-key: custom&secret987654", "secret987654"),
            ("password=correct&horse", "horse"),
        ];
        for (input, secret) in cases {
            let out = redact_sensitive_text(input);
            assert!(
                !out.contains(secret),
                "expected secret {secret:?} redacted in {input:?}, got {out:?}"
            );
        }

        // Ordinary hyphenated words containing "sk-" must not be corrupted.
        assert_eq!(
            redact_sensitive_text("disk-partition-manager"),
            "disk-partition-manager"
        );
        assert_eq!(
            redact_sensitive_text("task-scheduler-123"),
            "task-scheduler-123"
        );

        // Additional sensitive field names must be redacted.
        for field in [
            "systemPrompt",
            "system_prompt",
            "auth_header",
            "cookie",
            "credential",
            "private_key",
        ] {
            assert!(
                is_redacted_field_name(field),
                "expected field {field:?} to be redacted"
            );
        }
    }
}
