use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use grammatical_analysis_lib::commands::AppState;
use grammatical_analysis_lib::dict::mdict::MdictRegistry;
use grammatical_analysis_lib::diagnostics::{export_diagnostics_to_path, DiagnosticsExportRequest};
use grammatical_analysis_lib::llm::schema::is_schema_unsupported_status_error;
use grammatical_analysis_lib::logging::{
    is_redacted_field_name, redact_sensitive_text, RedactingFileSubscriber, DEFAULT_LOG_FILE_NAME,
};
use grammatical_analysis_lib::os::ocr::{reconstruct_reading_order, OcrObservation};
use grammatical_analysis_lib::storage::backup::pre_migration_backup_path;
use grammatical_analysis_lib::storage::{HistoryEntryInput, Storage};
use rusqlite::Connection;

fn unique_dir(prefix: &str) -> PathBuf {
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
fn bug1_lzo1x_trail_zero_distant_match_then_literal_run_succeeds() {
    // 2050 literal bytes + 3-byte distant match at dist=2049 (trail=0) + 4-byte literal run "END\0" + EOF
    let mut raw = vec![b'A'; 2050];
    raw[1] = b'X';
    raw[2] = b'Y';
    raw[3] = b'Z';
    raw.extend_from_slice(b"XYZ");
    raw.extend_from_slice(b"END\0");
    assert_eq!(raw.len(), 2057);

    // Encode 2050 literals via LZO1X extended literal run (first=0, 7*255 + 247 = 2032 -> 2032+18 = 2050)
    let mut lzo = vec![0u8];
    let mut rem = 2050 - 18;
    while rem > 255 {
        lzo.push(0);
        rem -= 255;
    }
    lzo.push(rem as u8);
    lzo.extend_from_slice(&raw[..2050]);
    // Distant 3-byte match: dist = 2049 = 1 + 0x0800 + (0>>2) + (0<<2), trail = 0 => t=0, b=0
    lzo.push(0x00);
    lzo.push(0x00);
    // Literal run of 4 bytes: lit_len = 1 (4-3) => t=1, then "END\0"
    lzo.push(1);
    lzo.extend_from_slice(b"END\0");
    // EOF
    lzo.extend_from_slice(&[0x11, 0x00, 0x00]);

    // Build minimal v1.2 MDX with this LZO record block
    let xml = "<Dictionary GeneratedByEngineVersion=\"1.2\" Encrypted=\"0\" Encoding=\"UTF-8\" Title=\"LZO Trail0\"/>\0";
    let hdr: Vec<u8> = xml.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let mut rec_blk = Vec::new();
    rec_blk.extend_from_slice(&0x01000000u32.to_be_bytes());
    rec_blk.extend_from_slice(&adler2::adler32_slice(&raw).to_be_bytes());
    rec_blk.extend_from_slice(&lzo);

    let mut kb_raw = Vec::new();
    kb_raw.extend_from_slice(&0u32.to_be_bytes());
    kb_raw.extend_from_slice(b"word\0");
    let mut kb_blk = Vec::new();
    kb_blk.extend_from_slice(&0x00000000u32.to_be_bytes());
    kb_blk.extend_from_slice(&0u32.to_be_bytes());
    kb_blk.extend_from_slice(&kb_raw);

    let mut kidx = Vec::new();
    kidx.extend_from_slice(&1u32.to_be_bytes());
    kidx.push(4);
    kidx.extend_from_slice(b"word");
    kidx.push(4);
    kidx.extend_from_slice(b"word");
    kidx.extend_from_slice(&(kb_blk.len() as u32).to_be_bytes());
    kidx.extend_from_slice(&(kb_raw.len() as u32).to_be_bytes());

    let dir = unique_dir("ga-bug1-lzo");
    let mdx_path = dir.join("trail0.mdx");
    let mut f = fs::File::create(&mdx_path).unwrap();
    f.write_all(&(hdr.len() as u32).to_be_bytes()).unwrap();
    f.write_all(&hdr).unwrap();
    f.write_all(&0u32.to_le_bytes()).unwrap();
    f.write_all(&1u32.to_be_bytes()).unwrap();
    f.write_all(&1u32.to_be_bytes()).unwrap();
    f.write_all(&(kidx.len() as u32).to_be_bytes()).unwrap();
    f.write_all(&(kb_blk.len() as u32).to_be_bytes()).unwrap();
    f.write_all(&kidx).unwrap();
    f.write_all(&kb_blk).unwrap();
    f.write_all(&1u32.to_be_bytes()).unwrap();
    f.write_all(&1u32.to_be_bytes()).unwrap();
    f.write_all(&8u32.to_be_bytes()).unwrap();
    f.write_all(&(rec_blk.len() as u32).to_be_bytes()).unwrap();
    f.write_all(&(rec_blk.len() as u32).to_be_bytes()).unwrap();
    f.write_all(&(raw.len() as u32).to_be_bytes()).unwrap();
    f.write_all(&rec_blk).unwrap();
    drop(f);

    let storage = Storage::open_in_memory().unwrap();
    let registry = MdictRegistry::new(dir.join("idx"));
    let rec = registry.import_mdx(&storage, &mdx_path, None).unwrap();
    let hit = registry.lookup_entry(&rec.id, "word").unwrap().expect("hit");
    assert!(hit.html.ends_with("XYZEND"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn bug2_crafted_mdict_record_offset_rejected_without_panic() {
    let xml = "<Dictionary GeneratedByEngineVersion=\"1.2\" Encrypted=\"0\" Encoding=\"UTF-8\" Title=\"Bad Off\"/>\0";
    let hdr: Vec<u8> = xml.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let rec_raw = b"ok\0";
    let mut rec_blk = Vec::new();
    rec_blk.extend_from_slice(&0x00000000u32.to_be_bytes());
    rec_blk.extend_from_slice(&0u32.to_be_bytes());
    rec_blk.extend_from_slice(rec_raw);

    let mut kb_raw = Vec::new();
    kb_raw.extend_from_slice(&0u32.to_be_bytes());
    kb_raw.extend_from_slice(b"a\0");
    kb_raw.extend_from_slice(&u32::MAX.to_be_bytes());
    kb_raw.extend_from_slice(b"b\0");
    let mut kb_blk = Vec::new();
    kb_blk.extend_from_slice(&0x00000000u32.to_be_bytes());
    kb_blk.extend_from_slice(&0u32.to_be_bytes());
    kb_blk.extend_from_slice(&kb_raw);

    let mut kidx = Vec::new();
    kidx.extend_from_slice(&2u32.to_be_bytes());
    kidx.push(1);
    kidx.extend_from_slice(b"a");
    kidx.push(1);
    kidx.extend_from_slice(b"b");
    kidx.extend_from_slice(&(kb_blk.len() as u32).to_be_bytes());
    kidx.extend_from_slice(&(kb_raw.len() as u32).to_be_bytes());

    let dir = unique_dir("ga-bug2-mdict");
    let mdx_path = dir.join("bad_off.mdx");
    let mut f = fs::File::create(&mdx_path).unwrap();
    f.write_all(&(hdr.len() as u32).to_be_bytes()).unwrap();
    f.write_all(&hdr).unwrap();
    f.write_all(&0u32.to_le_bytes()).unwrap();
    f.write_all(&1u32.to_be_bytes()).unwrap();
    f.write_all(&2u32.to_be_bytes()).unwrap();
    f.write_all(&(kidx.len() as u32).to_be_bytes()).unwrap();
    f.write_all(&(kb_blk.len() as u32).to_be_bytes()).unwrap();
    f.write_all(&kidx).unwrap();
    f.write_all(&kb_blk).unwrap();
    f.write_all(&1u32.to_be_bytes()).unwrap();
    f.write_all(&2u32.to_be_bytes()).unwrap();
    f.write_all(&8u32.to_be_bytes()).unwrap();
    f.write_all(&(rec_blk.len() as u32).to_be_bytes()).unwrap();
    f.write_all(&(rec_blk.len() as u32).to_be_bytes()).unwrap();
    f.write_all(&(rec_raw.len() as u32).to_be_bytes()).unwrap();
    f.write_all(&rec_blk).unwrap();
    drop(f);

    let storage = Storage::open_in_memory().unwrap();
    let registry = MdictRegistry::new(dir.join("idx"));
    assert!(registry.import_mdx(&storage, &mdx_path, None).is_err());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn bug3_backup_to_removes_stale_wal_sidecars_at_dest() {
    let dir = unique_dir("ga-bug3-wal");
    let src_path = dir.join("src.db");
    let dest_path = dir.join("dest.db");

    {
        let stale = Storage::open(&dest_path).unwrap();
        stale
            .save_history(&HistoryEntryInput {
                source_text: "STALE WAL ROW".into(),
                provider_id: "openai".into(),
                action_id: "analyze".into(),
                raw_json: "{}".into(),
                latency_ms: 1,
            })
            .unwrap();
        // Hold open reader so dest.db-wal stays on disk
        let _reader = Connection::open(&dest_path).unwrap();
        let src = Storage::open(&src_path).unwrap();
        src.save_history(&HistoryEntryInput {
            source_text: "FRESH BACKUP ROW".into(),
            provider_id: "openai".into(),
            action_id: "analyze".into(),
            raw_json: "{}".into(),
            latency_ms: 2,
        })
        .unwrap();
        src.backup_to(&dest_path).unwrap();
    }

    assert!(!PathBuf::from(format!("{}-wal", dest_path.display())).exists());
    let reopened = Storage::open(&dest_path).unwrap();
    let rows = reopened.list_history(10, 0).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].source_text, "FRESH BACKUP ROW");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn bug4_restore_rejects_unrelated_db_and_migrates_old_schema() {
    let dir = unique_dir("ga-bug4-restore");
    let live_path = dir.join("live.db");
    let unrelated_path = dir.join("unrelated.db");
    let old_path = dir.join("v01.db");

    let storage = Storage::open(&live_path).unwrap();
    storage
        .save_history(&HistoryEntryInput {
            source_text: "Keep me".into(),
            provider_id: "openai".into(),
            action_id: "analyze".into(),
            raw_json: "{}".into(),
            latency_ms: 1,
        })
        .unwrap();

    // Unrelated SQLite DB must be rejected without touching live data
    {
        let c = Connection::open(&unrelated_path).unwrap();
        c.execute_batch("CREATE TABLE notes (id INTEGER PRIMARY KEY, body TEXT);")
            .unwrap();
    }
    assert!(storage.restore_from(&unrelated_path).is_err());
    assert_eq!(storage.list_history(10, 0).unwrap()[0].source_text, "Keep me");

    // Older v0.1 schema backup must succeed and run migrations so newer tables exist
    {
        let c = Connection::open(&old_path).unwrap();
        c.execute_batch(grammatical_analysis_lib::storage::INIT_MIGRATION_SQL)
            .unwrap();
    }
    storage.restore_from(&old_path).unwrap();
    assert!(storage.list_word_lookup_contexts("any").is_ok());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn bug5_zero_byte_truncated_db_recovers_from_bak() {
    let dir = unique_dir("ga-bug5-zero");
    let db_path = dir.join("app.db");
    {
        let storage = Storage::open(&db_path).unwrap();
        storage
            .save_history(&HistoryEntryInput {
                source_text: "Survive zero-byte truncation.".into(),
                provider_id: "openai".into(),
                action_id: "analyze".into(),
                raw_json: "{}".into(),
                latency_ms: 5,
            })
            .unwrap();
        storage.backup_to(&pre_migration_backup_path(&db_path)).unwrap();
    }
    fs::File::create(&db_path).unwrap(); // truncate to 0 bytes
    let recovered = Storage::open(&db_path).unwrap();
    assert!(recovered.recovery_notice().is_some());
    assert_eq!(recovered.list_history(10, 0).unwrap().len(), 1);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn bug6_redaction_covers_basic_auth_quoted_json_tabs_and_camelcase_fields() {
    let cases = [
        ("Authorization: Basic dXNlcjpzdXBlcnNlY3JldA==", "dXNlcjpzdXBlcnNlY3JldA=="),
        (r#"{"authorization": "Basic dXNlcjpzdXBlcnNlY3JldA=="}"#, "dXNlcjpzdXBlcnNlY3JldA=="),
        (r#"x-api-key: "my-custom-secret-key-999""#, "my-custom-secret-key-999"),
        (r#"{"api_key": "my-custom-secret-key-999"}"#, "my-custom-secret-key-999"),
        (r#"api_key="my-custom-secret-key-999""#, "my-custom-secret-key-999"),
        ("password='hunter2password'", "hunter2password"),
        ("Bearer\tmy-tab-separated-secret-999", "my-tab-separated-secret-999"),
    ];
    for (input, secret) in cases {
        let out = redact_sensitive_text(input);
        assert!(!out.contains(secret), "leaked `{secret}` in `{out}`");
    }
    for field in ["sourceText", "rawJson", "userPrompt", "secretValue", "clipboardText"] {
        assert!(is_redacted_field_name(field), "expected `{field}` to be redacted");
    }

    let dir = unique_dir("ga-bug6-zip");
    let log_dir = dir.join("logs");
    let sub = RedactingFileSubscriber::new(log_dir.clone(), DEFAULT_LOG_FILE_NAME, 8192, 2);
    tracing::subscriber::with_default(sub, || {
        tracing::warn!(
            sourceText = "Confidential quarterly earnings sentence.",
            secretValue = "custom-proxy-secret-abc",
            "upstream failed: Authorization: Basic dXNlcjpzdXBlcnNlY3JldA== api_key=\"my-custom-secret-key-999\""
        );
    });
    let state = AppState::new(Arc::new(Storage::open_in_memory().unwrap()));
    let zip_path = dir.join("diag.zip");
    export_diagnostics_to_path(
        &state,
        &log_dir,
        &zip_path,
        &DiagnosticsExportRequest {
            include_last_failing_sentence: false,
            last_failing_sentence: None,
        },
    )
    .unwrap();
    let log_text = fs::read_to_string(log_dir.join(DEFAULT_LOG_FILE_NAME)).unwrap();
    for secret in [
        "dXNlcjpzdXBlcnNlY3JldA==",
        "my-custom-secret-key-999",
        "Confidential quarterly earnings",
        "custom-proxy-secret-abc",
    ] {
        assert!(!log_text.contains(secret), "leaked `{secret}` in disk log");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn bug7_and_bug8_ocr_skewed_sort_never_panics_and_keeps_footer_at_bottom() {
    // Bug 7: skewed observations that previously triggered non-transitive sort_by panic
    let skewed = vec![
        OcrObservation { text: "A".into(), x: 0.70, y: 0.500, w: 0.1, h: 0.04 },
        OcrObservation { text: "B".into(), x: 0.40, y: 0.515, w: 0.1, h: 0.04 },
        OcrObservation { text: "C".into(), x: 0.10, y: 0.530, w: 0.1, h: 0.04 },
        OcrObservation { text: "D".into(), x: 0.80, y: 0.485, w: 0.1, h: 0.04 },
        OcrObservation { text: "E".into(), x: 0.20, y: 0.545, w: 0.1, h: 0.04 },
    ];
    let text = reconstruct_reading_order(&skewed);
    assert!(!text.is_empty());

    // Bug 8: spanning footer stays at bottom after both columns
    let two_col = vec![
        OcrObservation { text: "TITLE".into(), x: 0.20, y: 0.92, w: 0.60, h: 0.04 },
        OcrObservation { text: "Left1".into(), x: 0.05, y: 0.78, w: 0.38, h: 0.04 },
        OcrObservation { text: "Left2".into(), x: 0.05, y: 0.68, w: 0.38, h: 0.04 },
        OcrObservation { text: "Right1".into(), x: 0.55, y: 0.78, w: 0.38, h: 0.04 },
        OcrObservation { text: "Right2".into(), x: 0.55, y: 0.68, w: 0.38, h: 0.04 },
        OcrObservation { text: "FOOTER".into(), x: 0.20, y: 0.08, w: 0.60, h: 0.04 },
    ];
    assert_eq!(
        reconstruct_reading_order(&two_col),
        "TITLE Left1 Left2 Right1 Right2 FOOTER"
    );
}

#[test]
fn bug9_schema_cache_keys_by_base_url_and_detects_invalid_schema_strings() {
    let state = AppState::new(Arc::new(Storage::open_in_memory().unwrap()));
    state.mark_schema_unsupported("prov-1", "https://old.example/v1", "gpt-4o");
    assert!(state.is_schema_unsupported("prov-1", "https://old.example/v1", "gpt-4o"));
    assert!(!state.is_schema_unsupported("prov-1", "https://new.example/v1", "gpt-4o"));

    assert!(is_schema_unsupported_status_error(
        400,
        "invalid schema: $defs unsupported"
    ));
    assert!(is_schema_unsupported_status_error(
        400,
        "json schema not supported"
    ));
}
