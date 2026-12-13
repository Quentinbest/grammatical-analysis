mod analysis;
mod dict;
mod state;
mod storage;
mod window;
mod word;

pub use crate::os::selection_monitor::SelectionAssistantStatus;
pub use analysis::*;
pub use dict::*;
pub use state::AppState;
pub use storage::*;
pub use window::*;
pub use word::*;

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::domain::types::ProviderConfig;
    use crate::llm::CancellationToken;
    use crate::os::selection_monitor::SelectionAssistantState;
    use crate::storage::Storage;

    use super::state::{resolve_api_key, resolve_resource_dir, AppState};

    #[test]
    fn selection_assistant_status_serializes_camel_case_fields() {
        let state = SelectionAssistantState::new();
        state.set_resident_in_tray(true);
        let status = state.status();
        let json = serde_json::to_value(status).expect("serialize status");
        assert_eq!(json.get("popupEnabled").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(json.get("residentInTray").and_then(|v| v.as_bool()), Some(true));
        assert!(json.get("accessibilityTrusted").and_then(|v| v.as_bool()).is_some());
    }

    #[test]
    fn resolve_api_key_does_not_leak_openai_env_to_custom_provider() {
        let storage = Storage::open_in_memory().expect("in-memory db");
        let custom_provider = ProviderConfig::OpenaiCompatible {
            id: "prov-custom-thirdparty".into(),
            name: "Third Party".into(),
            base_url: "https://thirdparty.example/v1".into(),
            api_key_ref: "key:custom-thirdparty".into(),
            model: "custom-model".into(),
        };

        std::env::set_var("OPENAI_API_KEY", "sk-openai-personal-secret");
        let resolved = resolve_api_key(&storage, &custom_provider).expect("resolve");
        assert_eq!(resolved, None);

        let openai_provider = ProviderConfig::OpenaiCompatible {
            id: "prov-openai".into(),
            name: "Cloud OpenAI".into(),
            base_url: "https://api.openai.com/v1".into(),
            api_key_ref: "key:openai".into(),
            model: "gpt-4.1-mini".into(),
        };
        let resolved_openai = resolve_api_key(&storage, &openai_provider).expect("resolve openai");
        assert_eq!(
            resolved_openai.as_deref(),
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
}
