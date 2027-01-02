use crate::storage::flashcards::{
    CreateFlashcardInput, FlashcardRatingMode, FlashcardSettings, FlashcardStatus,
    DEFAULT_FLASHCARD_DAILY_NEW_LIMIT, MAX_FLASHCARD_DAILY_NEW_LIMIT,
    MIN_FLASHCARD_DAILY_NEW_LIMIT,
};
use crate::storage::fsrs::{FsrsRating, DEFAULT_DESIRED_RETENTION, MS_PER_DAY};
use crate::storage::Storage;

fn sample_input(word: &str, sentence: &str, meaning: &str) -> CreateFlashcardInput {
    CreateFlashcardInput {
        word: word.into(),
        lemma: word.to_ascii_lowercase(),
        pos: "v.".into(),
        phonetic: "/ˈsæŋkʃən/".into(),
        source_sentence: sentence.into(),
        sense_meaning: meaning.into(),
        dict_gloss: "approve or penalize".into(),
        source_app: "Safari".into(),
    }
}

#[test]
fn create_update_suspend_and_delete_flashcard_lifecycle() {
    let storage = Storage::open_in_memory().expect("open storage");

    assert!(storage
        .create_flashcard(&sample_input("  ", "Sentence.", "义项"))
        .is_err());
    assert!(storage
        .create_flashcard(&sample_input("sanction", "  ", "义项"))
        .is_err());
    assert!(storage
        .create_flashcard(&sample_input("sanction", "Sentence.", "  "))
        .is_err());

    let c1 = storage
        .create_flashcard(&sample_input(
            "Sanction",
            "The board refused to sanction the overrun.",
            "批准；认可",
        ))
        .expect("create c1");
    let c2 = storage
        .create_flashcard(&sample_input(
            "sanction",
            "Economic sanctions were imposed last month.",
            "制裁",
        ))
        .expect("create c2");

    assert!(c1.id.starts_with("fc_"));
    assert_eq!(c1.word_lower, "sanction");
    assert_eq!(c1.status, FlashcardStatus::Active);
    assert_eq!(c1.learning_step, None);
    assert_ne!(c1.context_hash, c2.context_hash);

    assert!(storage
        .has_any_flashcard_for_word("SANCTION")
        .expect("has any for sanction"));
    assert!(!storage
        .has_any_flashcard_for_word("unknown-word")
        .expect("has any for unknown"));
    assert!(storage
        .has_flashcard_with_context("sanction", &c1.context_hash)
        .expect("has exact context"));
    assert!(!storage
        .has_flashcard_with_context("sanction", "nonexistent-hash")
        .expect("missing context hash"));

    let for_word = storage
        .list_flashcards_for_word("SANCTION")
        .expect("list for word");
    assert_eq!(for_word.len(), 2);

    let updated = storage
        .update_flashcard_content(
            &c1.id,
            "正式批准",
            Some("The committee refused to sanction the budget."),
        )
        .expect("update content");
    assert_eq!(updated.sense_meaning, "正式批准");
    assert_ne!(updated.context_hash, c1.context_hash);

    assert!(storage
        .set_flashcard_status(&c2.id, FlashcardStatus::Suspended)
        .expect("suspend c2"));
    let active_only = storage
        .list_all_flashcards(Some(FlashcardStatus::Active), 0, 0)
        .expect("list active");
    assert_eq!(active_only.len(), 1);
    assert_eq!(active_only[0].id, c1.id);

    let now = 1_700_000_000_000i64;
    storage
        .submit_flashcard_review(&c1.id, FsrsRating::Good, now)
        .expect("submit review before delete");
    assert!(storage.delete_flashcard(&c1.id).expect("delete c1"));
    assert!(!storage.delete_flashcard(&c1.id).expect("delete missing"));

    let remaining = storage
        .list_all_flashcards(None, 0, 0)
        .expect("list all after delete");
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, c2.id);

    let queue = storage
        .list_due_flashcard_queue(now + MS_PER_DAY, 0)
        .expect("queue after delete");
    assert!(queue.is_empty(), "suspended c2 must not enter due queue");
}

#[test]
fn settings_persist_and_clamp_bounds() {
    let storage = Storage::open_in_memory().expect("open storage");
    let defaults = storage.get_flashcard_settings().expect("defaults");
    assert_eq!(defaults.rating_mode, FlashcardRatingMode::FourKey);
    assert!(defaults.learning_steps_enabled);
    assert_eq!(defaults.daily_new_limit, DEFAULT_FLASHCARD_DAILY_NEW_LIMIT);
    assert!((defaults.desired_retention - DEFAULT_DESIRED_RETENTION).abs() < 1e-6);

    let saved = storage
        .set_flashcard_settings(&FlashcardSettings {
            rating_mode: FlashcardRatingMode::TwoKey,
            learning_steps_enabled: false,
            daily_new_limit: 999,
            desired_retention: 0.99,
        })
        .expect("save clamped high");
    assert_eq!(saved.rating_mode, FlashcardRatingMode::TwoKey);
    assert!(!saved.learning_steps_enabled);
    assert_eq!(saved.daily_new_limit, MAX_FLASHCARD_DAILY_NEW_LIMIT);
    assert!((saved.desired_retention - 0.95).abs() < 1e-6);

    let saved_low = storage
        .set_flashcard_settings(&FlashcardSettings {
            rating_mode: FlashcardRatingMode::FourKey,
            learning_steps_enabled: true,
            daily_new_limit: 0,
            desired_retention: 0.50,
        })
        .expect("save clamped low");
    assert_eq!(saved_low.daily_new_limit, MIN_FLASHCARD_DAILY_NEW_LIMIT);
    assert!((saved_low.desired_retention - 0.80).abs() < 1e-6);
}

#[test]
fn queue_ordering_daily_new_quota_and_undo_atomicity() {
    let storage = Storage::open_in_memory().expect("open storage");
    let day0 = 1_700_000_000_000i64 - (1_700_000_000_000i64 % MS_PER_DAY) + 3_600_000;

    storage
        .set_flashcard_settings(&FlashcardSettings {
            rating_mode: FlashcardRatingMode::FourKey,
            learning_steps_enabled: true,
            daily_new_limit: 2,
            desired_retention: DEFAULT_DESIRED_RETENTION,
        })
        .expect("set quota=2");

    let c1 = storage
        .create_flashcard(&sample_input("sanction", "S1", "批准"))
        .unwrap();
    let c2 = storage
        .create_flashcard(&sample_input("sanction", "S2", "制裁"))
        .unwrap();
    let c3 = storage
        .create_flashcard(&sample_input("ephemeral", "S3", "短暂的"))
        .unwrap();

    let summary0 = storage.get_flashcard_queue_summary(day0).unwrap();
    assert_eq!(summary0.due_count, 0);
    assert_eq!(summary0.learning_count, 0);
    assert_eq!(summary0.new_available_today, 2);
    assert_eq!(summary0.new_reviewed_today, 0);
    assert_eq!(summary0.total_active, 3);

    let queue0 = storage.list_due_flashcard_queue(day0, 0).unwrap();
    assert_eq!(queue0.len(), 2);
    assert_eq!(queue0[0].card.id, c1.id);
    assert_eq!(queue0[0].other_senses.len(), 1);
    assert_eq!(queue0[0].other_senses[0].id, c2.id);

    // Rate c1 Good -> enters learning step 1 (10m)
    let r1 = storage
        .submit_flashcard_review(&c1.id, FsrsRating::Good, day0)
        .unwrap();
    assert_eq!(r1.next_learning_step, Some(1));
    assert!(r1.requeue_in_session);

    // Rate c2 Easy -> graduates immediately
    let r2 = storage
        .submit_flashcard_review(&c2.id, FsrsRating::Easy, day0 + 1_000)
        .unwrap();
    assert_eq!(r2.next_learning_step, None);
    assert!(!r2.requeue_in_session);

    // Daily new quota (2) is now exhausted, so c3 is not available today.
    let summary_after_quota = storage
        .get_flashcard_queue_summary(day0 + 600_000)
        .unwrap();
    assert_eq!(summary_after_quota.new_reviewed_today, 2);
    assert_eq!(summary_after_quota.new_available_today, 0);
    assert_eq!(summary_after_quota.learning_count, 1);

    // Fast-forward past c2's due_at: learning card c1 must come before review card c2,
    // and on a new day c3 becomes available as a new card after review cards.
    let future = r2.next_state.due_at + MS_PER_DAY;
    let queue_future = storage.list_due_flashcard_queue(future, 0).unwrap();
    assert_eq!(queue_future.len(), 3);
    assert_eq!(queue_future[0].card.id, c1.id, "learning card first");
    assert_eq!(queue_future[1].card.id, c2.id, "due review card second");
    assert_eq!(queue_future[2].card.id, c3.id, "new card third");
    assert_eq!(queue_future[0].recent_logs.len(), 1);

    // Undo r1 -> restores c1 to brand new (no fsrs_state, learning_step = None, log deleted)
    storage.undo_flashcard_review(&r1.receipt).unwrap();
    let summary_after_undo = storage.get_flashcard_queue_summary(day0 + 2_000).unwrap();
    assert_eq!(summary_after_undo.new_reviewed_today, 1);
    assert_eq!(summary_after_undo.new_available_today, 1);
    assert_eq!(summary_after_undo.learning_count, 0);

    let queue_after_undo = storage.list_due_flashcard_queue(day0 + 2_000, 0).unwrap();
    assert_eq!(queue_after_undo.len(), 1);
    assert_eq!(queue_after_undo[0].card.id, c1.id);
    assert!(queue_after_undo[0].fsrs.is_none());
    assert!(queue_after_undo[0].recent_logs.is_empty());
}
