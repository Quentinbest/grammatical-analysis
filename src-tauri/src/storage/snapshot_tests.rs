use std::fs;
use std::path::PathBuf;

use crate::domain::types::ProviderConfig;
use crate::storage::fsrs::FsrsRating;
use crate::storage::snapshot::{
    validate_snapshot, PortableSnapshot, SnapshotImportMode, NON_PORTABLE_PREFERENCE_KEYS,
    SNAPSHOT_SCHEMA_VERSION,
};
use crate::storage::{HistoryEntryInput, Storage, WordLookupInput};

fn temp_test_dir(tag: &str) -> PathBuf {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("ga-snapshot-test-{tag}-{ts}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn export_excludes_non_portable_prefs_and_merge_import_is_idempotent() {
    let dir = temp_test_dir("idempotent");
    let src = Storage::open_in_memory().expect("open src");
    src.set_preference("secrets_migrated_v1", "1").unwrap();
    src.set_preference("accessibility_prompted_version", "0.11.0")
        .unwrap();
    src.set_preference("ankiconnect_deck", "MyDeck").unwrap();

    src.save_history(&HistoryEntryInput {
        source_text: "The light that slips through the trees turns the river gold.".into(),
        provider_id: "prov-ollama".into(),
        action_id: "act-grammar".into(),
        raw_json: r#"{"meaning":"光把河水染成金色"}"#.into(),
        latency_ms: 420,
    })
    .unwrap();

    src.record_word_lookup(&WordLookupInput {
        word: "sanction".into(),
        lemma: "sanction".into(),
        context_note: "批准".into(),
        source_sentence: Some("The board refused to sanction the overrun.".into()),
        source_app: "Safari".into(),
    })
    .unwrap();
    src.record_word_lookup(&WordLookupInput {
        word: "sanction".into(),
        lemma: "sanction".into(),
        context_note: "批准".into(),
        source_sentence: Some("The board refused to sanction the overrun.".into()),
        source_app: "Safari".into(),
    })
    .unwrap();
    src.upsert_word_review_rating("sanction", FsrsRating::Good, 1_700_000_000_000)
        .unwrap();

    let (exported_path, counts) = src
        .export_json_snapshot_to_dir(&dir, "0.11.0")
        .expect("export snapshot");
    assert_eq!(counts.word_lookups, 1);
    assert_eq!(counts.history, 1);
    assert_eq!(counts.fsrs_state, 1);
    assert_eq!(counts.review_logs, 1);

    let raw = fs::read_to_string(&exported_path).unwrap();
    for key in NON_PORTABLE_PREFERENCE_KEYS {
        assert!(!raw.contains(key), "snapshot must not contain {key}");
    }

    let dst = Storage::open_in_memory().expect("open dst");
    dst.set_preference("ankiconnect_deck", "KeepLocalDeck")
        .unwrap();

    let first = dst
        .import_json_snapshot_from_path(&exported_path, SnapshotImportMode::Merge, Some(&dir))
        .expect("first merge import");
    assert!(first.rollback_backup_path.is_some());
    assert_eq!(first.applied.word_lookups, 1);
    assert_eq!(first.applied.history, 1);
    assert_eq!(first.applied.fsrs_state, 1);
    assert_eq!(first.applied.review_logs, 1);
    assert_eq!(
        dst.get_preference("ankiconnect_deck").unwrap().as_deref(),
        Some("KeepLocalDeck")
    );

    let second = dst
        .import_json_snapshot_from_path(&exported_path, SnapshotImportMode::Merge, None)
        .expect("second merge import");
    assert_eq!(second.applied.word_lookups, 0);
    assert_eq!(second.applied.word_lookup_contexts, 0);
    assert_eq!(second.applied.history, 0);
    assert_eq!(second.applied.fsrs_state, 0);
    assert_eq!(second.applied.review_logs, 0);

    let words = dst.list_word_lookups(10, 0).unwrap();
    assert_eq!(words.len(), 1);
    assert_eq!(words[0].lookup_count, 2);

    let card = dst
        .get_word_fsrs_state("sanction")
        .unwrap()
        .expect("fsrs state present");
    assert_eq!(card.reps, 1);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn replace_import_overwrites_data_and_preserves_seeded_defaults() {
    let dir = temp_test_dir("replace");
    let src = Storage::open_in_memory().expect("open src");
    src.set_preference("ankiconnect_deck", "ImportedDeck")
        .unwrap();
    src.record_word_lookup(&WordLookupInput {
        word: "ephemeral".into(),
        lemma: "ephemeral".into(),
        context_note: "短暂的".into(),
        source_sentence: Some("Fame is ephemeral.".into()),
        source_app: "Notes".into(),
    })
    .unwrap();
    let (exported_path, _) = src
        .export_json_snapshot_to_dir(&dir, "0.11.0")
        .expect("export");

    let dst = Storage::open_in_memory().expect("open dst");
    dst.record_word_lookup(&WordLookupInput {
        word: "obsolete".into(),
        lemma: "obsolete".into(),
        context_note: "过时的".into(),
        source_sentence: Some("Old word.".into()),
        source_app: "Notes".into(),
    })
    .unwrap();

    dst.import_json_snapshot_from_path(&exported_path, SnapshotImportMode::Replace, None)
        .expect("replace import");
    let words = dst.list_word_lookups(10, 0).unwrap();
    assert_eq!(words.len(), 1);
    assert_eq!(words[0].word_lower, "ephemeral");
    assert_eq!(
        dst.get_preference("ankiconnect_deck").unwrap().as_deref(),
        Some("ImportedDeck")
    );
    assert!(!dst.list_providers().unwrap().is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn validate_snapshot_rejects_future_schema_and_unsafe_provider_urls() {
    let mut bad_version = PortableSnapshot {
        schema_version: SNAPSHOT_SCHEMA_VERSION + 1,
        app_version: "0.11.0".into(),
        exported_at_unix_secs: 1_700_000_000,
        providers: vec![],
        custom_actions: vec![],
        preferences: Default::default(),
        history: vec![],
        word_lookups: vec![],
        word_lookup_contexts: vec![],
        fsrs_state: vec![],
        review_logs: vec![],
        flashcards: vec![],
    };
    assert!(validate_snapshot(&bad_version).is_err());

    bad_version.schema_version = SNAPSHOT_SCHEMA_VERSION;
    bad_version.providers.push(ProviderConfig::OpenaiCompatible {
        id: "p-bad".into(),
        name: "Bad".into(),
        base_url: "file:///etc/passwd".into(),
        api_key_ref: String::new(),
        model: "m".into(),
    });
    assert!(validate_snapshot(&bad_version).is_err());
}

#[test]
fn merge_handles_id_collisions_and_preserves_non_empty_local_metadata() {
    let dir = temp_test_dir("merge-collisions");
    let dst = Storage::open_in_memory().expect("open dst");
    let local_word = dst
        .record_word_lookup(&WordLookupInput {
            word: "sanction".into(),
            lemma: "sanction".into(),
            context_note: "批准".into(),
            source_sentence: Some("The board refused to sanction the overrun.".into()),
            source_app: "Safari".into(),
        })
        .unwrap();

    let snapshot = PortableSnapshot {
        schema_version: SNAPSHOT_SCHEMA_VERSION,
        app_version: "0.11.0".into(),
        exported_at_unix_secs: 1_700_000_000,
        providers: vec![],
        custom_actions: vec![],
        preferences: Default::default(),
        history: vec![],
        word_lookups: vec![
            crate::storage::WordLookupEntry {
                id: local_word.id.clone(),
                word: "ephemeral".into(),
                word_lower: "ephemeral".into(),
                lemma: "ephemeral".into(),
                context_note: "短暂的".into(),
                source_sentence: Some("Fame is ephemeral.".into()),
                source_app: "Notes".into(),
                lookup_count: 1,
                first_looked_up_at: 1_700_000_000_000,
                last_looked_up_at: 1_700_000_000_000,
            },
            crate::storage::WordLookupEntry {
                id: "wl-newer-blank".into(),
                word: "sanction".into(),
                word_lower: "sanction".into(),
                lemma: String::new(),
                context_note: String::new(),
                source_sentence: None,
                source_app: String::new(),
                lookup_count: 3,
                first_looked_up_at: local_word.first_looked_up_at,
                last_looked_up_at: local_word.last_looked_up_at + 10_000,
            },
        ],
        word_lookup_contexts: vec![],
        fsrs_state: vec![],
        review_logs: vec![],
        flashcards: vec![],
    };
    let snap_path = dir.join("collision.json");
    fs::write(&snap_path, serde_json::to_vec(&snapshot).unwrap()).unwrap();

    let res = dst
        .import_json_snapshot_from_path(&snap_path, SnapshotImportMode::Merge, None)
        .expect("merge import succeeds despite colliding id");
    assert_eq!(res.applied.word_lookups, 2);

    let words = dst.list_word_lookups(10, 0).unwrap();
    assert_eq!(words.len(), 2);
    let sanction = words.iter().find(|w| w.word_lower == "sanction").unwrap();
    assert_eq!(sanction.context_note, "批准");
    assert_eq!(sanction.lemma, "sanction");
    assert_eq!(
        sanction.source_sentence.as_deref(),
        Some("The board refused to sanction the overrun.")
    );
    assert_eq!(sanction.lookup_count, 3);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn export_excludes_snapshot_dir_and_concurrent_exports_produce_unique_files() {
    let dir = temp_test_dir("unique-exports");
    let src = Storage::open_in_memory().expect("open src");
    src.set_preference("snapshot_dir", "/Users/alice/private-snapshots")
        .unwrap();

    let (p1, _) = src.export_json_snapshot_to_dir(&dir, "0.11.0").unwrap();
    let (p2, _) = src.export_json_snapshot_to_dir(&dir, "0.11.0").unwrap();
    assert_ne!(p1, p2);
    let raw = fs::read_to_string(&p1).unwrap();
    assert!(!raw.contains("snapshot_dir"));
    assert!(!raw.contains("/Users/alice/private-snapshots"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn validate_snapshot_rejects_unnormalized_word_lower_u64_overflow_empty_pref_and_non_file() {
    let dir = temp_test_dir("validate-edges");
    let storage = Storage::open_in_memory().expect("open storage");
    assert!(storage
        .import_json_snapshot_from_path(&dir, SnapshotImportMode::Merge, None)
        .is_err());

    let mut snap = PortableSnapshot {
        schema_version: SNAPSHOT_SCHEMA_VERSION,
        app_version: "0.11.0".into(),
        exported_at_unix_secs: 1_700_000_000,
        providers: vec![],
        custom_actions: vec![],
        preferences: Default::default(),
        history: vec![],
        word_lookups: vec![],
        word_lookup_contexts: vec![],
        fsrs_state: vec![],
        review_logs: vec![],
        flashcards: vec![],
    };
    snap.preferences.insert("   ".into(), "bad".into());
    assert!(validate_snapshot(&snap).is_err());
    snap.preferences.clear();

    snap.word_lookups.push(crate::storage::WordLookupEntry {
        id: "wl-1".into(),
        word: "Sanction".into(),
        word_lower: " Sanction ".into(),
        lemma: String::new(),
        context_note: String::new(),
        source_sentence: None,
        source_app: String::new(),
        lookup_count: 1,
        first_looked_up_at: 1,
        last_looked_up_at: 1,
    });
    assert!(validate_snapshot(&snap).is_err());

    snap.word_lookups[0].word_lower = "sanction".into();
    snap.word_lookups[0].lookup_count = u64::MAX;
    assert!(validate_snapshot(&snap).is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn replace_preserves_distinct_review_logs_with_same_timestamp_and_rating() {
    let dir = temp_test_dir("replace-logs");
    let src = Storage::open_in_memory().expect("open src");
    src.record_word_lookup(&WordLookupInput {
        word: "sanction".into(),
        lemma: "sanction".into(),
        context_note: "批准".into(),
        source_sentence: Some("Sentence.".into()),
        source_app: "Notes".into(),
    })
    .unwrap();
    src.upsert_word_review_rating("sanction", FsrsRating::Good, 1_700_000_000_000)
        .unwrap();
    src.upsert_word_review_rating("sanction", FsrsRating::Good, 1_700_000_000_000)
        .unwrap();

    let (exported_path, counts) = src.export_json_snapshot_to_dir(&dir, "0.11.0").unwrap();
    assert_eq!(counts.review_logs, 2);

    let dst = Storage::open_in_memory().expect("open dst");
    let res = dst
        .import_json_snapshot_from_path(&exported_path, SnapshotImportMode::Replace, None)
        .unwrap();
    assert_eq!(res.applied.review_logs, 2);
    assert_eq!(res.skipped.review_logs, 0);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn snapshot_v2_round_trips_flashcards_and_accepts_v1_payloads() {
    let dir = temp_test_dir("flashcards-v2");
    let src = Storage::open_in_memory().expect("open src");
    let card = src
        .create_flashcard(&crate::storage::CreateFlashcardInput {
            word: "sanction".into(),
            lemma: "sanction".into(),
            pos: "v.".into(),
            phonetic: "/ˈsæŋkʃən/".into(),
            source_sentence: "The board refused to sanction the overrun.".into(),
            sense_meaning: "批准；认可".into(),
            dict_gloss: "approve".into(),
            source_app: "Safari".into(),
        })
        .expect("create flashcard");
    src.submit_flashcard_review(&card.id, FsrsRating::Good, 1_700_000_000_000)
        .expect("review flashcard");

    let (exported_path, counts) = src.export_json_snapshot_to_dir(&dir, "0.12.1").unwrap();
    assert_eq!(counts.flashcards, 1);
    assert_eq!(counts.fsrs_state, 1);
    assert_eq!(counts.review_logs, 1);

    let dst = Storage::open_in_memory().expect("open dst");
    let first = dst
        .import_json_snapshot_from_path(&exported_path, SnapshotImportMode::Merge, None)
        .expect("merge v2");
    assert_eq!(first.applied.flashcards, 1);
    let second = dst
        .import_json_snapshot_from_path(&exported_path, SnapshotImportMode::Merge, None)
        .expect("merge v2 idempotent");
    assert_eq!(second.applied.flashcards, 0);
    assert_eq!(second.skipped.flashcards, 1);

    let imported = dst.list_flashcards_for_word("sanction").unwrap();
    assert_eq!(imported.len(), 1);
    assert_eq!(imported[0].id, card.id);
    assert_eq!(imported[0].learning_step, Some(1));

    // Legacy v1 JSON without `flashcards` key must still deserialize and import cleanly.
    let v1_json = serde_json::json!({
        "schemaVersion": 1,
        "appVersion": "0.11.0",
        "exportedAtUnixSecs": 1_700_000_000,
        "providers": [],
        "customActions": [],
        "preferences": { "ankiconnect_deck": "V1Deck" },
        "history": [],
        "wordLookups": [],
        "wordLookupContexts": [],
        "fsrsState": [],
        "reviewLogs": []
    });
    let v1_path = dir.join("legacy-v1.json");
    fs::write(&v1_path, serde_json::to_vec(&v1_json).unwrap()).unwrap();
    let v1_dst = Storage::open_in_memory().expect("open v1 dst");
    let v1_res = v1_dst
        .import_json_snapshot_from_path(&v1_path, SnapshotImportMode::Merge, None)
        .expect("import v1 snapshot");
    assert_eq!(v1_res.applied.flashcards, 0);
    assert_eq!(
        v1_dst.get_preference("ankiconnect_deck").unwrap().as_deref(),
        Some("V1Deck")
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn snapshot_v2_merge_preserves_local_learning_step_on_content_only_edit() {
    let dir = temp_test_dir("flashcards-learning-step-merge");
    let dst = Storage::open_in_memory().expect("open dst");
    let card = dst
        .create_flashcard(&crate::storage::CreateFlashcardInput {
            word: "sanction".into(),
            lemma: "sanction".into(),
            pos: "v.".into(),
            phonetic: "/ˈsæŋkʃən/".into(),
            source_sentence: "The board refused to sanction the overrun.".into(),
            sense_meaning: "批准".into(),
            dict_gloss: "approve".into(),
            source_app: "Safari".into(),
        })
        .expect("create flashcard");
    let review = dst
        .submit_flashcard_review(&card.id, FsrsRating::Good, 2_000)
        .expect("review enters learning step 1");
    assert_eq!(review.next_learning_step, Some(1));

    // Incoming content edit is newer (updated_at = 5_000) with learning_step = None,
    // while its fsrs_state is older (updated_at = 1_500, reps = 0) -> must keep local learning_step = Some(1).
    let mut edited_card = card.clone();
    edited_card.sense_meaning = "正式批准".into();
    edited_card.learning_step = None;
    edited_card.updated_at = 5_000;

    let mut older_fsrs = review.next_state.clone();
    older_fsrs.updated_at = 1_500;
    older_fsrs.reps = 0;

    let content_only_snap = PortableSnapshot {
        schema_version: SNAPSHOT_SCHEMA_VERSION,
        app_version: "0.12.1".into(),
        exported_at_unix_secs: 1_700_000_000,
        providers: vec![],
        custom_actions: vec![],
        preferences: Default::default(),
        history: vec![],
        word_lookups: vec![],
        word_lookup_contexts: vec![],
        fsrs_state: vec![older_fsrs],
        review_logs: vec![],
        flashcards: vec![edited_card.clone()],
    };
    let snap_path = dir.join("content-edit.json");
    fs::write(&snap_path, serde_json::to_vec(&content_only_snap).unwrap()).unwrap();
    dst.import_json_snapshot_from_path(&snap_path, SnapshotImportMode::Merge, None)
        .expect("merge content edit");

    let after_content = dst.list_flashcards_for_word("sanction").unwrap();
    assert_eq!(after_content[0].sense_meaning, "正式批准");
    assert_eq!(after_content[0].updated_at, 5_000);
    assert_eq!(
        after_content[0].learning_step,
        Some(1),
        "older incoming fsrs_state must not overwrite local learning_step"
    );

    // Same fsrs_state timestamp/reps with another content edit also preserves local learning_step.
    edited_card.sense_meaning = "正式核准".into();
    edited_card.updated_at = 6_000;
    let equal_fsrs_snap = PortableSnapshot {
        fsrs_state: vec![review.next_state.clone()],
        flashcards: vec![edited_card.clone()],
        ..content_only_snap.clone()
    };
    fs::write(&snap_path, serde_json::to_vec(&equal_fsrs_snap).unwrap()).unwrap();
    dst.import_json_snapshot_from_path(&snap_path, SnapshotImportMode::Merge, None)
        .expect("merge equal fsrs edit");
    let after_equal = dst.list_flashcards_for_word("sanction").unwrap();
    assert_eq!(after_equal[0].sense_meaning, "正式核准");
    assert_eq!(after_equal[0].learning_step, Some(1));

    // Newer incoming fsrs_state (updated_at = 7_000, reps = 2) MUST update learning_step.
    edited_card.learning_step = None;
    edited_card.updated_at = 7_000;
    let mut newer_fsrs = review.next_state;
    newer_fsrs.updated_at = 7_000;
    newer_fsrs.reps = 2;
    let newer_review_snap = PortableSnapshot {
        fsrs_state: vec![newer_fsrs],
        flashcards: vec![edited_card],
        ..content_only_snap
    };
    fs::write(&snap_path, serde_json::to_vec(&newer_review_snap).unwrap()).unwrap();
    dst.import_json_snapshot_from_path(&snap_path, SnapshotImportMode::Merge, None)
        .expect("merge newer review");
    let after_review = dst.list_flashcards_for_word("sanction").unwrap();
    assert_eq!(after_review[0].learning_step, None);

    let _ = fs::remove_dir_all(&dir);
}
