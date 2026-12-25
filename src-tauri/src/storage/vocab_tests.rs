use rusqlite::params;

use crate::storage::fsrs::{FsrsRating, MS_PER_DAY};
use crate::storage::vocab::{WordLookupInput, DUE_REVIEW_WORDS_SQL};
use crate::storage::{unix_timestamp_millis, Storage, DEFAULT_MAX_WORD_CONTEXTS};

#[test]
fn word_lookups_upsert_increments_count_preserves_context_and_deletes() {
    let storage = Storage::open_in_memory().expect("in-memory db");

    let first = storage
        .record_word_lookup(&WordLookupInput {
            word: "Sanction".into(),
            lemma: "sanction".into(),
            context_note: "批准；认可".into(),
            source_sentence: Some("The board refused to sanction the overrun.".into()),
            source_app: "Google Chrome".into(),
        })
        .expect("first lookup");
    assert_eq!(first.word_lower, "sanction");
    assert_eq!(first.lookup_count, 1);
    assert_eq!(first.context_note, "批准；认可");

    let second = storage
        .record_word_lookup(&WordLookupInput {
            word: "sanction".into(),
            lemma: "".into(),
            context_note: "".into(),
            source_sentence: None,
            source_app: "".into(),
        })
        .expect("second lookup");
    assert_eq!(second.id, first.id);
    assert_eq!(second.lookup_count, 2);
    assert_eq!(second.lemma, "sanction");
    assert_eq!(second.context_note, "批准；认可");
    assert_eq!(
        second.source_sentence.as_deref(),
        Some("The board refused to sanction the overrun.")
    );
    assert_eq!(second.source_app, "Google Chrome");

    storage
        .update_word_lookup_context(
            "sanction",
            "sanction",
            "制裁（无上下文通用义）",
            None,
        )
        .expect("context-free update must not overwrite existing contextual pair");
    let after_no_ctx = storage.list_word_lookups(0, 0).expect("list all lookups");
    assert_eq!(after_no_ctx.len(), 1);
    assert_eq!(after_no_ctx[0].context_note, "批准；认可");
    assert_eq!(
        after_no_ctx[0].source_sentence.as_deref(),
        Some("The board refused to sanction the overrun.")
    );

    storage
        .update_word_lookup_context(
            "sanction",
            "sanction",
            "制裁",
            Some("The council voted to impose a sanction."),
        )
        .expect("contextual update replaces sentence and note together");
    let listed = storage.list_word_lookups(10, 0).expect("list lookups");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].context_note, "制裁");
    assert_eq!(
        listed[0].source_sentence.as_deref(),
        Some("The council voted to impose a sanction.")
    );
    assert_eq!(listed[0].lookup_count, 2);

    assert!(storage.delete_word_lookup(&first.id).expect("delete lookup"));
    assert!(storage.list_word_lookups(10, 0).expect("list after delete").is_empty());
}

#[test]
fn phase2_migration_backfills_v030_and_enforces_rolling_contexts_and_cache() {
    let storage = Storage::open_in_memory().expect("in-memory db");
    storage.migrate().expect("re-running migration is idempotent");

    assert!(storage.get_previous_word_lookup("sanction").expect("prev").is_none());

    let _ = storage
        .record_word_lookup(&WordLookupInput {
            word: "sanction".into(),
            lemma: "sanction".into(),
            context_note: "批准".into(),
            source_sentence: Some("The board refused to sanction the overrun.".into()),
            source_app: "Safari".into(),
        })
        .expect("first lookup");

    let prev = storage
        .get_previous_word_lookup("sanction")
        .expect("prev lookup")
        .expect("should have previous");
    assert_eq!(prev.source_app, "Safari");
    assert_eq!(
        prev.source_sentence.as_deref(),
        Some("The board refused to sanction the overrun.")
    );

    let _ = storage
        .record_word_lookup(&WordLookupInput {
            word: "sanction".into(),
            lemma: "sanction".into(),
            context_note: "批准（复查）".into(),
            source_sentence: Some("  The   board refused to\nsanction the overrun. ".into()),
            source_app: "Preview".into(),
        })
        .expect("whitespace-identical sentence deduplicates");
    assert_eq!(
        storage
            .list_word_lookup_contexts("sanction")
            .expect("contexts")
            .len(),
        1
    );

    for i in 0..6 {
        let _ = storage
            .record_word_lookup(&WordLookupInput {
                word: "sanction".into(),
                lemma: "sanction".into(),
                context_note: format!("释义 {i}"),
                source_sentence: Some(format!("Distinct sentence number {i}.")),
                source_app: "Code".into(),
            })
            .expect("distinct lookup");
    }
    let contexts = storage
        .list_word_lookup_contexts("sanction")
        .expect("capped contexts");
    assert_eq!(contexts.len(), DEFAULT_MAX_WORD_CONTEXTS);
    assert_eq!(contexts[0].source_sentence, "Distinct sentence number 5.");

    storage
        .put_word_lookup_cache(
            "sanction",
            Some("The board refused to sanction the overrun."),
            "prov-fast",
            "gpt-4.1-nano",
            r#"{"context_meaning":"批准"}"#,
        )
        .expect("put cache");
    let cached = storage
        .get_word_lookup_cache(
            "SANCTION",
            Some("  The  board refused to sanction the overrun. "),
        )
        .expect("get cache")
        .expect("cache hit");
    assert_eq!(cached.model, "gpt-4.1-nano");
    assert_eq!(cached.raw_json, r#"{"context_meaning":"批准"}"#);

    let default_bl = storage.get_privacy_blacklist().expect("default blacklist");
    assert!(default_bl.iter().any(|a| a == "1Password"));
    assert!(default_bl.iter().any(|a| a == "Keychain Access"));
    let saved_bl = storage
        .set_privacy_blacklist(&["1Password".into(), "  ".into(), "WeChat".into()])
        .expect("set blacklist");
    assert_eq!(saved_bl, vec!["1Password", "WeChat"]);
    assert_eq!(
        storage.get_privacy_blacklist().expect("read blacklist"),
        vec!["1Password", "WeChat"]
    );
}

#[test]
fn blindspot_and_recent_with_contexts_queries_filter_and_order_correctly() {
    let storage = Storage::open_in_memory().unwrap();
    let now = unix_timestamp_millis();

    for i in 0..4 {
        storage
            .record_word_lookup(&WordLookupInput {
                word: "ubiquitous".into(),
                lemma: "ubiquitous".into(),
                context_note: "无处不在的".into(),
                source_sentence: Some(format!("Sensors are ubiquitous in case {i}.")),
                source_app: "Safari".into(),
            })
            .unwrap();
    }
    for i in 0..3 {
        storage
            .record_word_lookup(&WordLookupInput {
                word: "ephemeral".into(),
                lemma: "ephemeral".into(),
                context_note: "短暂的".into(),
                source_sentence: Some(format!("Fame is ephemeral ({i}).")),
                source_app: "Chrome".into(),
            })
            .unwrap();
    }
    storage
        .record_word_lookup(&WordLookupInput {
            word: "rare".into(),
            lemma: "rare".into(),
            context_note: "稀有的".into(),
            source_sentence: Some("A rare sighting.".into()),
            source_app: "Safari".into(),
        })
        .unwrap();

    {
        let conn = storage.conn.lock().unwrap();
        let ten_days_ago = now - 10 * MS_PER_DAY;
        conn.execute(
            "UPDATE word_lookups SET last_looked_up_at = ?1 WHERE word_lower = 'rare'",
            params![ten_days_ago],
        )
        .unwrap();
    }

    let blindspots = storage.list_blindspot_word_lookups(3, 10).unwrap();
    assert_eq!(blindspots.len(), 2);
    assert_eq!(blindspots[0].word_lower, "ubiquitous");
    assert_eq!(blindspots[0].lookup_count, 4);
    assert_eq!(blindspots[1].word_lower, "ephemeral");
    assert_eq!(blindspots[1].lookup_count, 3);

    let recent = storage
        .list_recent_word_lookups_with_contexts(now - 7 * MS_PER_DAY, 10, 2)
        .unwrap();
    assert_eq!(recent.len(), 2);
    assert!(recent.iter().all(|w| w.entry.word_lower != "rare"));
    let ubiq = recent.iter().find(|w| w.entry.word_lower == "ubiquitous").unwrap();
    assert_eq!(ubiq.contexts.len(), 2);
}

#[test]
fn delete_word_lookup_cascades_to_fsrs_state() {
    let storage = Storage::open_in_memory().unwrap();
    let now = unix_timestamp_millis();

    let first = storage
        .record_word_lookup(&WordLookupInput {
            word: "Mitigate".into(),
            lemma: "mitigate".into(),
            context_note: "缓解".into(),
            source_sentence: Some("Policies mitigate risk.".into()),
            source_app: "Safari".into(),
        })
        .unwrap();
    let _second = storage
        .record_word_lookup(&WordLookupInput {
            word: "Candor".into(),
            lemma: "candor".into(),
            context_note: "坦诚".into(),
            source_sentence: Some("She spoke with candor.".into()),
            source_app: "Safari".into(),
        })
        .unwrap();

    storage
        .upsert_word_review_rating("mitigate", FsrsRating::Again, now)
        .unwrap();
    storage
        .upsert_word_review_rating("candor", FsrsRating::Again, now)
        .unwrap();

    assert!(storage.get_word_fsrs_state("mitigate").unwrap().is_some());
    assert!(storage.get_word_fsrs_state("candor").unwrap().is_some());

    let deleted = storage.delete_word_lookup(&first.id).unwrap();
    assert!(deleted);
    assert!(
        storage.get_word_fsrs_state("mitigate").unwrap().is_none(),
        "deleting word_lookup must cascade-delete its fsrs_state row"
    );
    assert!(
        storage.get_word_fsrs_state("candor").unwrap().is_some(),
        "unrelated fsrs_state rows must stay intact"
    );
}

#[test]
fn list_due_review_words_uses_due_at_index_without_temp_btree() {
    let storage = Storage::open_in_memory().unwrap();
    let conn = storage.conn.lock().unwrap();
    let explain_sql = format!("EXPLAIN QUERY PLAN {DUE_REVIEW_WORDS_SQL}");
    let mut stmt = conn.prepare(&explain_sql).expect("prepare explain");
    let details: Vec<String> = stmt
        .query_map(params![1_750_000_000_000i64, 50i64], |row| {
            row.get::<_, String>(3)
        })
        .expect("query explain")
        .collect::<Result<Vec<_>, _>>()
        .expect("collect explain");

    let joined = details.join(" | ");
    assert!(
        joined.contains("idx_fsrs_state_due_at"),
        "expected list_due_review_words to use idx_fsrs_state_due_at, got: {joined}"
    );
    assert!(
        !joined.to_ascii_uppercase().contains("USE TEMP B-TREE FOR ORDER BY"),
        "list_due_review_words must not use a temp B-tree for ORDER BY, got: {joined}"
    );
}

#[test]
fn vocab_review_queries_meet_10ms_p99_on_1000_seeded_rows() {
    let storage = Storage::open_in_memory().unwrap();
    let now = 1_750_000_000_000i64;

    {
        let mut conn = storage.conn.lock().unwrap();
        let tx = conn.transaction().unwrap();
        for i in 0..1000i64 {
            let word = format!("term{i:04}");
            let count = (i % 7) + 1;
            let ts = now - (i * 60_000);
            tx.execute(
                "INSERT INTO word_lookups (
                    id, word, word_lower, lemma, context_note, source_sentence, source_app,
                    lookup_count, first_looked_up_at, last_looked_up_at
                 ) VALUES (?1, ?2, ?2, ?2, '释义', 'Sample context sentence.', 'Safari', ?3, ?4, ?4)",
                params![format!("wl-seed-{i:04}"), word, count, ts],
            )
            .unwrap();

            let due_offset = if i % 2 == 0 {
                -((i + 1) * 1_000)
            } else {
                (i + 1) * 60_000
            };
            tx.execute(
                "INSERT INTO fsrs_state (
                    card_id, stability, difficulty, due_at, reps, lapses, updated_at
                 ) VALUES (?1, 3.7, 5.1, ?2, 1, 0, ?3)",
                params![format!("word:{word}"), now + due_offset, ts],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }

    let iterations = 100usize;
    let mut blindspot_us = Vec::with_capacity(iterations);
    let mut due_us = Vec::with_capacity(iterations);

    for _ in 0..iterations {
        let t0 = std::time::Instant::now();
        let b = storage.list_blindspot_word_lookups(3, 50).unwrap();
        blindspot_us.push(t0.elapsed().as_micros());
        assert_eq!(b.len(), 50);

        let t1 = std::time::Instant::now();
        let d = storage.list_due_review_words(now, 50).unwrap();
        due_us.push(t1.elapsed().as_micros());
        assert_eq!(d.len(), 50);
        assert!(d.windows(2).all(|w| w[0].fsrs.due_at <= w[1].fsrs.due_at));
    }

    blindspot_us.sort_unstable();
    due_us.sort_unstable();
    let blindspot_p99_ms = blindspot_us[98] as f64 / 1000.0;
    let due_p99_ms = due_us[98] as f64 / 1000.0;

    eprintln!(
        "[bench 1000 rows] list_blindspot_word_lookups p99={blindspot_p99_ms:.3}ms, list_due_review_words p99={due_p99_ms:.3}ms"
    );
    assert!(
        blindspot_p99_ms <= 10.0,
        "list_blindspot_word_lookups p99 {blindspot_p99_ms:.3}ms exceeded 10ms"
    );
    assert!(
        due_p99_ms <= 10.0,
        "list_due_review_words p99 {due_p99_ms:.3}ms exceeded 10ms"
    );
}

#[test]
fn review_rating_writes_review_logs_transactionally_and_respects_desired_retention() {
    let storage = Storage::open_in_memory().unwrap();
    let t0 = 1_750_000_000_000i64;

    assert!((storage.get_fsrs_desired_retention().unwrap() - 0.90).abs() < 1e-6);
    assert!((storage.set_fsrs_desired_retention(0.50).unwrap() - 0.80).abs() < 1e-6);
    assert!((storage.set_fsrs_desired_retention(0.99).unwrap() - 0.95).abs() < 1e-6);
    assert!((storage.set_fsrs_desired_retention(0.85).unwrap() - 0.85).abs() < 1e-6);
    assert!((storage.get_fsrs_desired_retention().unwrap() - 0.85).abs() < 1e-6);

    let first = storage
        .upsert_word_review_rating("ephemeral", FsrsRating::Good, t0)
        .unwrap();
    let t1 = first.due_at;
    let second = storage
        .upsert_word_review_rating("ephemeral", FsrsRating::Easy, t1)
        .unwrap();

    let logs = storage.list_word_review_logs("ephemeral", 10).unwrap();
    assert_eq!(logs.len(), 2);
    assert_eq!(logs[0].rating, 4);
    assert_eq!(logs[0].prev_stability, Some(first.stability));
    assert!((logs[0].new_stability - second.stability).abs() < 1e-9);
    assert!((logs[0].desired_retention - 0.85).abs() < 1e-6);
    assert_eq!(logs[1].rating, 3);
    assert_eq!(logs[1].prev_stability, None);
    assert!((logs[1].new_stability - first.stability).abs() < 1e-9);

    let started = std::time::Instant::now();
    let _ = storage
        .upsert_word_review_rating("ephemeral", FsrsRating::Good, second.due_at)
        .unwrap();
    let single_tx_ms = started.elapsed().as_secs_f64() * 1000.0;
    assert!(
        single_tx_ms < 5.0,
        "single review transaction took {single_tx_ms:.3}ms (budget: < 5ms)"
    );
}

#[test]
fn review_rating_rolls_back_fsrs_state_when_review_log_insert_fails() {
    let storage = Storage::open_in_memory().unwrap();
    let t0 = 1_750_000_000_000i64;

    {
        let conn = storage.conn.lock().unwrap();
        conn.execute_batch(
            "CREATE TRIGGER fail_review_log_insert
             BEFORE INSERT ON review_logs
             BEGIN
                 SELECT RAISE(ABORT, 'simulated review_logs failure');
             END;",
        )
        .unwrap();
    }

    let err = storage
        .upsert_word_review_rating("rollbackword", FsrsRating::Good, t0)
        .expect_err("review_logs trigger must abort transaction");
    assert!(err.to_string().contains("simulated review_logs failure"));
    assert!(
        storage.get_word_fsrs_state("rollbackword").unwrap().is_none(),
        "fsrs_state must be rolled back when review_logs insert fails"
    );
    assert!(storage
        .list_word_review_logs("rollbackword", 10)
        .unwrap()
        .is_empty());
}

#[test]
fn ankiconnect_config_persists_and_validates_loopback() {
    let storage = Storage::open_in_memory().unwrap();
    let default_cfg = storage.get_ankiconnect_config().unwrap();
    assert_eq!(default_cfg.url, "http://127.0.0.1:8765");
    assert_eq!(default_cfg.deck, "Default");
    assert_eq!(default_cfg.model, "Basic");

    let saved = storage
        .set_ankiconnect_config(&crate::ankiconnect::AnkiConnectConfig {
            url: "http://localhost:8765".into(),
            deck: "English".into(),
            model: "Basic".into(),
        })
        .unwrap();
    assert_eq!(saved.url, "http://localhost:8765");
    assert_eq!(storage.get_ankiconnect_config().unwrap(), saved);

    let err = storage
        .set_ankiconnect_config(&crate::ankiconnect::AnkiConnectConfig {
            url: "http://example.com:8765".into(),
            deck: "English".into(),
            model: "Basic".into(),
        })
        .expect_err("non-loopback URL must be rejected");
    assert!(err.to_string().contains("loopback"));
}
