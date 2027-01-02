mod analysis;
mod analysis_alt;
mod deep_link;
mod dict;
mod flashcard_import;
mod flashcards;
mod review;
mod state;
mod storage;
mod system;
mod window;
mod word;

pub use crate::os::selection_monitor::SelectionAssistantStatus;
pub use analysis::*;
pub use analysis_alt::*;
pub use deep_link::*;
pub use dict::*;
pub use flashcard_import::{
    build_batch_example_sentences_prompt, build_example_sentence_prompt,
    fallback_example_sentence, BulkCreateFlashcardsResult, QuickCreateFlashcardInput,
    QuickCreateFlashcardResult,
};
pub use flashcards::*;
pub use review::*;
pub use state::AppState;
pub use storage::*;
pub use system::*;
pub use window::*;
pub use word::*;

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::domain::types::ProviderConfig;
    use crate::llm::CancellationToken;
    use crate::os::selection_monitor::SelectionAssistantState;
    use crate::storage::{InMemorySecretStore, SecretStore, Storage};

    use super::state::{resolve_api_key, resolve_resource_dir, AppState};

    #[test]
    fn selection_assistant_status_serializes_camel_case_fields() {
        let state = SelectionAssistantState::new();
        state.set_resident_in_tray(true);
        assert!(state.set_event_tap_active(true));
        assert!(!state.set_event_tap_active(true));
        let status = state.status();
        let json = serde_json::to_value(status).expect("serialize status");
        assert_eq!(json.get("popupEnabled").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(json.get("residentInTray").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(json.get("eventTapActive").and_then(|v| v.as_bool()), Some(true));
        assert!(json.get("accessibilityTrusted").and_then(|v| v.as_bool()).is_some());
    }

    #[test]
    fn resolve_api_key_does_not_leak_openai_env_to_custom_provider() {
        let secrets = InMemorySecretStore::new();
        let custom_provider = ProviderConfig::OpenaiCompatible {
            id: "prov-custom-thirdparty".into(),
            name: "Third Party".into(),
            base_url: "https://thirdparty.example/v1".into(),
            api_key_ref: "key:custom-thirdparty".into(),
            model: "custom-model".into(),
        };

        std::env::set_var("OPENAI_API_KEY", "sk-openai-personal-secret");
        let resolved = resolve_api_key(&secrets, &custom_provider).expect("resolve");
        assert_eq!(resolved, None);

        let openai_provider = ProviderConfig::OpenaiCompatible {
            id: "prov-openai".into(),
            name: "Cloud OpenAI".into(),
            base_url: "https://api.openai.com/v1".into(),
            api_key_ref: "key:openai".into(),
            model: "gpt-4.1-mini".into(),
        };
        let resolved_openai = resolve_api_key(&secrets, &openai_provider).expect("resolve openai");
        assert_eq!(
            resolved_openai.as_deref(),
            Some("sk-openai-personal-secret")
        );

        secrets.set("key:openai", "   ").expect("seed empty secret");
        let resolved_after_blank =
            resolve_api_key(&secrets, &openai_provider).expect("resolve fallback");
        assert_eq!(
            resolved_after_blank.as_deref(),
            Some("sk-openai-personal-secret")
        );
    }

    #[test]
    fn cancel_in_flight_before_register_cancels_subsequent_token() {
        let storage = Arc::new(Storage::open_in_memory().expect("in-memory db"));
        let state = AppState::new(storage);

        assert!(state.cancel_in_flight("req-early-cancel"));
        let token = CancellationToken::new();
        state.register_in_flight("req-early-cancel", token.clone());
        assert!(token.is_cancelled());
        state.remove_in_flight("req-early-cancel");
    }

    #[test]
    fn resolve_resource_dir_prefers_runtime_resource_dir() {
        let temp_root = std::env::temp_dir().join(format!(
            "ga-resource-dir-test-{}",
            std::process::id()
        ));
        let prompts_dir = temp_root.join("prompts");
        std::fs::create_dir_all(&prompts_dir).expect("create temp prompts dir");

        let resolved = resolve_resource_dir(Some(&temp_root), "prompts");
        assert_eq!(resolved.as_deref(), Some(prompts_dir.as_path()));

        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[test]
    fn app_state_initializes_and_caches_shared_http_client() {
        let storage = Arc::new(Storage::open_in_memory().expect("in-memory db"));
        let state = AppState::new(storage);

        assert!(state.http_client.get().is_none());
        let _first = state.http_client().expect("first http client init");
        assert!(state.http_client.get().is_some());
        let _second = state.http_client().expect("cached http client reuse");
    }

    #[test]
    fn cancel_with_prefix_cancels_matching_active_entries_only() {
        let storage = Arc::new(Storage::open_in_memory().expect("in-memory db"));
        let state = AppState::new(storage);

        let wp1 = CancellationToken::new();
        let wp2 = CancellationToken::new();
        let other = CancellationToken::new();

        state.register_word_in_flight("wp-req-1", wp1.clone());
        state.register_word_in_flight("wp-req-2", wp2.clone());
        state.register_word_in_flight("word-req-1", other.clone());

        let cancelled = state.cancel_word_in_flight_prefix("wp-req-");
        assert_eq!(cancelled, 2);
        assert!(wp1.is_cancelled());
        assert!(wp2.is_cancelled());
        assert!(!other.is_cancelled());

        assert_eq!(state.cancel_word_in_flight_prefix("wp-req-"), 0);
    }

    #[test]
    fn word_followup_pre_cancel_and_prefix_isolation_leave_word_lookups_and_storage_untouched() {
        let storage = Arc::new(Storage::open_in_memory().expect("in-memory db"));
        storage
            .record_word_lookup(&crate::storage::WordLookupInput {
                word: "sanction".into(),
                lemma: "sanction".into(),
                context_note: "批准".into(),
                source_sentence: Some("The board refused to sanction the overrun.".into()),
                source_app: "Preview".into(),
            })
            .expect("seed word lookup");
        storage
            .put_word_lookup_cache(
                "sanction",
                Some("The board refused to sanction the overrun."),
                "prov-fast",
                "gpt-4.1-mini",
                r#"{"word":"sanction","context_meaning":"批准"}"#,
            )
            .expect("seed cache");

        let state = AppState::new(Arc::clone(&storage));

        let lookup_wp = CancellationToken::new();
        let lookup_main = CancellationToken::new();
        state.register_word_in_flight("wp-req-1", lookup_wp.clone());
        state.register_word_in_flight("word-req-1", lookup_main.clone());

        let (fu1_id, fu1_token) = super::word::register_word_followup_token(&state, "word-fu-1");
        assert_eq!(fu1_id, "word-fu-1");
        assert!(!fu1_token.is_cancelled());

        assert!(state.cancel_word_in_flight("word-fu-2"));
        let (fu2_id, fu2_token) = super::word::register_word_followup_token(&state, "word-fu-2");
        assert_eq!(fu2_id, "word-fu-2");
        assert!(fu1_token.is_cancelled());
        assert!(fu2_token.is_cancelled());
        assert!(!lookup_wp.is_cancelled());
        assert!(!lookup_main.is_cancelled());

        let lookups = storage.list_word_lookups(10, 0).expect("list lookups");
        assert_eq!(lookups.len(), 1);
        assert_eq!(lookups[0].lookup_count, 1);
        let cached = storage
            .get_word_lookup_cache(
                "sanction",
                Some("The board refused to sanction the overrun."),
            )
            .expect("get cache")
            .expect("cache entry still present");
        assert_eq!(cached.provider_id, "prov-fast");
        assert_eq!(
            cached.raw_json,
            r#"{"word":"sanction","context_meaning":"批准"}"#
        );
    }

    #[test]
    fn word_followup_cancellation_is_window_scoped_between_popover_and_main() {
        let storage = Arc::new(Storage::open_in_memory().expect("in-memory db"));
        let state = AppState::new(storage);

        let (main1_id, main1_token) =
            super::word::register_word_followup_token(&state, "word-fu-main-1");
        assert_eq!(main1_id, "word-fu-main-1");
        assert!(!main1_token.is_cancelled());

        let (wp2_id, wp2_token) =
            super::word::register_word_followup_token(&state, "word-fu-wp-2");
        assert_eq!(wp2_id, "word-fu-wp-2");
        assert!(!main1_token.is_cancelled());
        assert!(!wp2_token.is_cancelled());

        let (wp3_id, wp3_token) =
            super::word::register_word_followup_token(&state, "word-fu-wp-3");
        assert_eq!(wp3_id, "word-fu-wp-3");
        assert!(wp2_token.is_cancelled());
        assert!(!wp3_token.is_cancelled());
        assert!(!main1_token.is_cancelled());

        let (main2_id, main2_token) =
            super::word::register_word_followup_token(&state, "word-fu-main-2");
        assert_eq!(main2_id, "word-fu-main-2");
        assert!(main1_token.is_cancelled());
        assert!(!main2_token.is_cancelled());
        assert!(!wp3_token.is_cancelled());
    }

    #[test]
    fn word_followup_falls_back_to_persisted_selected_provider_when_request_provider_is_none() {
        let storage = Storage::open_in_memory().expect("in-memory db");
        let providers = storage.list_providers().expect("list default providers");
        assert!(providers.len() >= 2, "expected at least 2 seeded providers");
        let first_id = match &providers[0] {
            ProviderConfig::Ollama { id, .. }
            | ProviderConfig::OpenaiCompatible { id, .. }
            | ProviderConfig::Anthropic { id, .. } => id.clone(),
        };
        let second_id = match &providers[1] {
            ProviderConfig::Ollama { id, .. }
            | ProviderConfig::OpenaiCompatible { id, .. }
            | ProviderConfig::Anthropic { id, .. } => id.clone(),
        };

        assert_eq!(
            super::word::resolve_followup_provider_from_storage(&storage, None).as_deref(),
            Some(first_id.as_str())
        );

        let saved = storage
            .set_selected_provider_id(Some(&second_id))
            .expect("persist selected provider");
        assert_eq!(saved.as_deref(), Some(second_id.as_str()));
        assert_eq!(
            storage.get_selected_provider_id().expect("read selected").as_deref(),
            Some(second_id.as_str())
        );
        assert_eq!(
            super::word::resolve_followup_provider_from_storage(&storage, None).as_deref(),
            Some(second_id.as_str())
        );
        assert_eq!(
            super::word::resolve_followup_provider_from_storage(&storage, Some(&first_id))
                .as_deref(),
            Some(first_id.as_str())
        );

        storage
            .set_selected_provider_id(Some("prov-deleted"))
            .expect("persist stale provider");
        assert_eq!(
            super::word::resolve_followup_provider_from_storage(&storage, None).as_deref(),
            Some(first_id.as_str())
        );
    }

    #[test]
    fn word_escalation_upgrades_cache_on_completion_and_never_pollutes_on_cancel_or_error() {
        let storage = Arc::new(Storage::open_in_memory().expect("in-memory db"));
        let sentence = "We shouldn't try to boil the ocean in v1.";
        let l2_json = r#"{"word":"boil","lemma":"boil","pos":"v.","context_meaning":"煮沸","note":"字面义","escalate":"IDIOM_METAPHOR"}"#;
        let l3_json = r#"{"word":"boil","lemma":"boil","pos":"phr.","context_meaning":"做徒劳无功的庞大工程","note":"boil the ocean 是常见习语，指试图完成不切实际的任务。","escalate":"NONE"}"#;

        storage
            .record_word_lookup(&crate::storage::WordLookupInput {
                word: "boil".into(),
                lemma: "boil".into(),
                context_note: "煮沸 — 字面义".into(),
                source_sentence: Some(sentence.into()),
                source_app: "Cursor".into(),
            })
            .expect("seed word lookup");
        storage
            .put_word_lookup_cache("boil", Some(sentence), "prov-fast", "gpt-4.1-mini", l2_json)
            .expect("seed l2 cache");

        let state = AppState::new(Arc::clone(&storage));
        let lookup_token = CancellationToken::new();
        let fu_token = CancellationToken::new();
        state.register_word_in_flight("wp-req-1", lookup_token.clone());
        state.register_word_in_flight("word-fu-1", fu_token.clone());

        assert!(state.cancel_word_in_flight("word-esc-1"));
        let (esc1_id, esc1_token) = super::word::register_word_escalation_token(&state, "word-esc-1");
        assert_eq!(esc1_id, "word-esc-1");
        assert!(esc1_token.is_cancelled());
        assert!(!lookup_token.is_cancelled());
        assert!(!fu_token.is_cancelled());

        let persisted_cancelled = super::word::persist_word_escalation_completion(
            &storage,
            &esc1_token,
            "boil",
            Some(sentence),
            "prov-fast",
            "gpt-4.1-mini -> claude-sonnet-4",
            l3_json,
        );
        assert!(!persisted_cancelled);

        let persisted_invalid = super::word::persist_word_escalation_completion(
            &storage,
            &CancellationToken::new(),
            "boil",
            Some(sentence),
            "prov-fast",
            "gpt-4.1-mini -> claude-sonnet-4",
            "{broken json",
        );
        assert!(!persisted_invalid);

        let unchanged = storage
            .get_word_lookup_cache("boil", Some(sentence))
            .expect("get cache after cancel/error")
            .expect("cache exists");
        assert_eq!(unchanged.model, "gpt-4.1-mini");
        assert_eq!(unchanged.raw_json, l2_json);

        let (_, esc2_token) = super::word::register_word_escalation_token(&state, "word-esc-2");
        let persisted_ok = super::word::persist_word_escalation_completion(
            &storage,
            &esc2_token,
            "boil",
            Some(sentence),
            "prov-fast",
            "gpt-4.1-mini -> claude-sonnet-4",
            l3_json,
        );
        assert!(persisted_ok);

        let upgraded = storage
            .get_word_lookup_cache("boil", Some(sentence))
            .expect("get upgraded cache")
            .expect("upgraded cache exists");
        assert_eq!(upgraded.provider_id, "prov-fast");
        assert_eq!(upgraded.model, "gpt-4.1-mini -> claude-sonnet-4");
        assert_eq!(upgraded.raw_json, l3_json);

        let lookups = storage.list_word_lookups(10, 0).expect("list lookups");
        assert!(lookups[0].context_note.contains("做徒劳无功的庞大工程"));
        let contexts = storage
            .list_word_lookup_contexts("boil")
            .expect("list contexts");
        assert!(contexts[0].context_note.contains("boil the ocean"));

        storage
            .set_word_escalation_provider_id(Some("prov-strong"))
            .expect("set escalation pref");
        assert_eq!(
            storage
                .get_word_escalation_provider_id()
                .expect("get escalation pref")
                .as_deref(),
            Some("prov-strong")
        );
    }

    #[test]
    fn word_escalation_rejects_invalid_optional_fields_and_preserves_l2_cache() {
        let storage = Storage::open_in_memory().expect("in-memory db");
        let sentence = "We shouldn't try to boil the ocean in v1.";
        let l2_json = r#"{"word":"boil","lemma":"boil","pos":"v.","context_meaning":"煮沸","note":"字面义","escalate":"IDIOM_METAPHOR"}"#;

        storage
            .put_word_lookup_cache("boil", Some(sentence), "prov-fast", "gpt-4.1-mini", l2_json)
            .expect("seed l2 cache");

        let bad_sense_index = r#"{"word":"boil","lemma":"boil","context_meaning":"做徒劳无功的庞大工程","sense_index":"2"}"#;
        let bad_english_hint = r#"{"word":"boil","lemma":"boil","context_meaning":"做徒劳无功的庞大工程","english_hint":42}"#;

        assert!(!super::word::persist_word_escalation_completion(
            &storage,
            &CancellationToken::new(),
            "boil",
            Some(sentence),
            "prov-fast",
            "gpt-4.1-mini -> claude-sonnet-4",
            bad_sense_index,
        ));
        assert!(!super::word::persist_word_escalation_completion(
            &storage,
            &CancellationToken::new(),
            "boil",
            Some(sentence),
            "prov-fast",
            "gpt-4.1-mini -> claude-sonnet-4",
            bad_english_hint,
        ));

        let cached = storage
            .get_word_lookup_cache("boil", Some(sentence))
            .expect("get cache")
            .expect("l2 cache still present");
        assert_eq!(cached.provider_id, "prov-fast");
        assert_eq!(cached.model, "gpt-4.1-mini");
        assert_eq!(cached.raw_json, l2_json);
    }

    #[test]
    fn word_escalation_resolves_persisted_selected_provider_when_request_main_is_none() {
        let storage = Storage::open_in_memory().expect("in-memory db");
        let providers = storage.list_providers().expect("list default providers");
        assert!(providers.len() >= 2, "expected at least 2 seeded providers");
        let first_id = match &providers[0] {
            ProviderConfig::Ollama { id, .. }
            | ProviderConfig::OpenaiCompatible { id, .. }
            | ProviderConfig::Anthropic { id, .. } => id.clone(),
        };
        let second_id = match &providers[1] {
            ProviderConfig::Ollama { id, .. }
            | ProviderConfig::OpenaiCompatible { id, .. }
            | ProviderConfig::Anthropic { id, .. } => id.clone(),
        };

        storage
            .set_preference(crate::storage::PREF_WORD_LOOKUP_PROVIDER_ID, &first_id)
            .expect("set dedicated L2 provider");
        storage
            .set_selected_provider_id(Some(&second_id))
            .expect("persist main strong provider");

        assert_eq!(
            super::word::resolve_main_strong_provider_from_storage(&storage, None).as_deref(),
            Some(second_id.as_str())
        );

        let (l2, l3) = super::word::resolve_escalation_provider_from_storage(&storage, None, None);
        assert_eq!(l2.as_deref(), Some(first_id.as_str()));
        assert_eq!(l3.as_deref(), Some(second_id.as_str()));

        storage
            .set_selected_provider_id(Some("prov-deleted"))
            .expect("persist stale provider");
        let (l2_stale, l3_stale) =
            super::word::resolve_escalation_provider_from_storage(&storage, None, None);
        assert_eq!(l2_stale.as_deref(), Some(first_id.as_str()));
        assert_eq!(l3_stale, None);
    }

    #[test]
    fn word_escalation_cancellation_is_window_scoped_between_popover_and_main() {
        let storage = Arc::new(Storage::open_in_memory().expect("in-memory db"));
        let state = AppState::new(storage);

        let (main1_id, main1_token) =
            super::word::register_word_escalation_token(&state, "word-esc-main-1");
        assert_eq!(main1_id, "word-esc-main-1");
        assert!(!main1_token.is_cancelled());

        let (wp2_id, wp2_token) =
            super::word::register_word_escalation_token(&state, "word-esc-wp-2");
        assert_eq!(wp2_id, "word-esc-wp-2");
        assert!(!main1_token.is_cancelled());
        assert!(!wp2_token.is_cancelled());

        let (wp3_id, wp3_token) =
            super::word::register_word_escalation_token(&state, "word-esc-wp-3");
        assert_eq!(wp3_id, "word-esc-wp-3");
        assert!(wp2_token.is_cancelled());
        assert!(!wp3_token.is_cancelled());
        assert!(!main1_token.is_cancelled());

        let (main2_id, main2_token) =
            super::word::register_word_escalation_token(&state, "word-esc-main-2");
        assert_eq!(main2_id, "word-esc-main-2");
        assert!(main1_token.is_cancelled());
        assert!(!main2_token.is_cancelled());
        assert!(!wp3_token.is_cancelled());
    }
}
