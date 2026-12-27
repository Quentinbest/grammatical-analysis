use tauri::State;

use crate::os::deep_link::PendingDeepLinkPayload;

use super::state::AppState;

pub(crate) fn claim_pending_deep_links_from_state(
    state: &AppState,
    window_label: &str,
) -> Result<Vec<PendingDeepLinkPayload>, String> {
    let trimmed = window_label.trim();
    if trimmed.is_empty() {
        return Err("window_label cannot be empty".to_string());
    }
    let mut queue = state
        .pending_deep_links
        .lock()
        .map_err(|_| "pending deep link queue lock poisoned".to_string())?;
    Ok(queue.claim(trimmed))
}

#[tauri::command]
pub fn claim_pending_deep_links(
    window_label: String,
    state: State<'_, AppState>,
) -> Result<Vec<PendingDeepLinkPayload>, String> {
    claim_pending_deep_links_from_state(&state, &window_label)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::os::deep_link::{EnqueueOutcome, DEEP_LINK_HOTKEY_LABEL};
    use crate::os::floating_window::Point;
    use crate::os::hotkey::SelectionCapturedPayload;
    use crate::os::selection_monitor::WordLookupTriggerPayload;
    use crate::storage::Storage;

    use super::*;

    #[test]
    fn claim_pending_deep_links_is_atomic_and_idempotent_per_window() {
        let storage = Arc::new(Storage::open_in_memory().expect("in-memory db"));
        let state = AppState::new(storage);

        let main_payload = PendingDeepLinkPayload::Analyze {
            payload: SelectionCapturedPayload {
                text: "I saw the man with the telescope.".into(),
                cursor: Point { x: 100, y: 120 },
                hotkey: DEEP_LINK_HOTKEY_LABEL.into(),
                latency_ms: 0,
            },
        };
        let popover_payload = PendingDeepLinkPayload::Lookup {
            payload: WordLookupTriggerPayload {
                word: "sanction".into(),
                context_sentence: Some("The board refused to sanction the overrun.".into()),
                source_app: Some("PopClip".into()),
                cursor: Point { x: 100, y: 120 },
                latency_ms: 0,
            },
        };

        {
            let mut queue = state.pending_deep_links.lock().expect("lock queue");
            assert_eq!(
                queue.enqueue_or_ready("main", main_payload.clone()),
                EnqueueOutcome::Queued
            );
            assert_eq!(
                queue.enqueue_or_ready("word-popover", popover_payload.clone()),
                EnqueueOutcome::Queued
            );
        }

        let claimed_main =
            claim_pending_deep_links_from_state(&state, "main").expect("claim main");
        assert_eq!(claimed_main, vec![main_payload]);

        // Repeat call is idempotent and returns empty.
        let repeat_main =
            claim_pending_deep_links_from_state(&state, "main").expect("repeat claim main");
        assert!(repeat_main.is_empty());

        // Other window's pending queue remains intact until it claims.
        let claimed_popover = claim_pending_deep_links_from_state(&state, "word-popover")
            .expect("claim word-popover");
        assert_eq!(claimed_popover, vec![popover_payload]);
        assert!(claim_pending_deep_links_from_state(&state, "word-popover")
            .expect("repeat claim word-popover")
            .is_empty());

        // Subsequent enqueues for ready windows emit immediately.
        let warm = PendingDeepLinkPayload::Analyze {
            payload: SelectionCapturedPayload {
                text: "Warm start".into(),
                cursor: Point { x: 0, y: 0 },
                hotkey: DEEP_LINK_HOTKEY_LABEL.into(),
                latency_ms: 0,
            },
        };
        let outcome = state
            .pending_deep_links
            .lock()
            .expect("lock queue")
            .enqueue_or_ready("main", warm.clone());
        assert_eq!(outcome, EnqueueOutcome::EmitImmediately(warm));
    }

    #[test]
    fn claim_pending_deep_links_rejects_empty_window_label() {
        let storage = Arc::new(Storage::open_in_memory().expect("in-memory db"));
        let state = AppState::new(storage);
        assert!(claim_pending_deep_links_from_state(&state, "   ").is_err());
    }
}
