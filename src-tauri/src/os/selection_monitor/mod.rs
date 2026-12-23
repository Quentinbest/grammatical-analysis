mod gesture;
#[cfg(target_os = "macos")]
mod macos;
mod state;

pub use gesture::*;
pub use state::*;

#[cfg(target_os = "macos")]
pub use macos::{
    is_accessibility_trusted, read_ax_selected_text, request_accessibility_permission_prompt,
    start_selection_monitor,
};

#[cfg(target_os = "macos")]
pub fn frontmost_app_identity() -> (Option<String>, Option<String>) {
    macos::frontmost_app_identity_macos()
}

#[cfg(not(target_os = "macos"))]
pub fn frontmost_app_identity() -> (Option<String>, Option<String>) {
    (None, None)
}

#[cfg(not(target_os = "macos"))]
pub fn is_accessibility_trusted() -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub fn request_accessibility_permission_prompt() -> bool {
    false
}

pub const ACCESSIBILITY_PROMPTED_VERSION_PREF: &str = "accessibility_prompted_version";

pub fn should_prompt_accessibility_on_launch(
    accessibility_trusted: bool,
    prompted_version: Option<&str>,
    current_version: &str,
) -> bool {
    if accessibility_trusted {
        return false;
    }
    prompted_version.map(str::trim) != Some(current_version.trim())
}

#[cfg(not(target_os = "macos"))]
pub fn read_ax_selected_text() -> AxSelectionRead {
    AxSelectionRead::Unavailable
}

#[cfg(not(target_os = "macos"))]
pub fn start_selection_monitor(
    _app: tauri::AppHandle,
    _assistant: std::sync::Arc<SelectionAssistantState>,
) {
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::os::floating_window::Point;

    #[test]
    fn first_launch_accessibility_prompt_is_version_scoped_and_idempotent() {
        assert!(should_prompt_accessibility_on_launch(false, None, "0.8.3"));
        assert!(!should_prompt_accessibility_on_launch(
            false,
            Some("0.8.3"),
            "0.8.3"
        ));
        assert!(should_prompt_accessibility_on_launch(
            false,
            Some("0.8.2"),
            "0.8.3"
        ));
        assert!(!should_prompt_accessibility_on_launch(true, None, "0.8.3"));
        assert!(!should_prompt_accessibility_on_launch(
            true,
            Some("0.8.2"),
            "0.8.3"
        ));
    }

    #[test]
    fn gesture_detector_dismisses_plain_click_and_short_jitter_click() {
        let mut detector = SelectionGestureDetector::new();

        assert_eq!(
            detector.handle_event(MouseGestureEvent::LeftMouseDown {
                point: Point { x: 200, y: 300 },
                at_ms: 1_000,
                click_count: 1,
            }),
            GestureOutcome::Ignore
        );
        assert_eq!(
            detector.handle_event(MouseGestureEvent::LeftMouseUp {
                point: Point { x: 200, y: 300 },
                at_ms: 1_080,
                click_count: 1,
            }),
            GestureOutcome::DismissPill
        );

        assert_eq!(
            detector.handle_event(MouseGestureEvent::LeftMouseDown {
                point: Point { x: 200, y: 300 },
                at_ms: 2_000,
                click_count: 1,
            }),
            GestureOutcome::Ignore
        );
        assert_eq!(
            detector.handle_event(MouseGestureEvent::LeftMouseDragged {
                point: Point { x: 205, y: 304 },
            }),
            GestureOutcome::Ignore
        );
        assert_eq!(
            detector.handle_event(MouseGestureEvent::LeftMouseUp {
                point: Point { x: 205, y: 304 },
                at_ms: 2_090,
                click_count: 1,
            }),
            GestureOutcome::DismissPill
        );
    }

    #[test]
    fn gesture_detector_accepts_valid_drag_and_enforces_duration_bounds() {
        let mut detector = SelectionGestureDetector::new();

        detector.on_mouse_down(Point { x: 100, y: 120 }, 500, 1);
        detector.on_mouse_drag(Point { x: 180, y: 122 });
        assert_eq!(
            detector.on_mouse_up(Point { x: 260, y: 124 }, 760, 1),
            GestureOutcome::Candidate {
                cursor: Point { x: 260, y: 124 }
            }
        );

        detector.on_mouse_down(Point { x: 320, y: 200 }, 800, 1);
        detector.on_mouse_drag(Point { x: 180, y: 196 });
        assert_eq!(
            detector.on_mouse_up(Point { x: 140, y: 194 }, 960, 1),
            GestureOutcome::Candidate {
                cursor: Point { x: 140, y: 194 }
            }
        );

        detector.on_mouse_down(Point { x: 100, y: 120 }, 1_000, 1);
        detector.on_mouse_drag(Point { x: 140, y: 120 });
        assert_eq!(
            detector.on_mouse_up(Point { x: 140, y: 120 }, 1_020, 1),
            GestureOutcome::Ignore
        );

        detector.on_mouse_down(Point { x: 100, y: 120 }, 2_000, 1);
        detector.on_mouse_drag(Point { x: 240, y: 120 });
        assert_eq!(
            detector.on_mouse_up(Point { x: 240, y: 120 }, 18_000, 1),
            GestureOutcome::Ignore
        );

        detector.on_mouse_down(Point { x: 100, y: 120 }, 3_000, 1);
        assert_eq!(
            detector.on_mouse_up(Point { x: 240, y: 120 }, 3_200, 1),
            GestureOutcome::Ignore
        );
    }

    #[test]
    fn gesture_detector_detects_double_and_triple_clicks_and_dismisses_other_interactions() {
        let mut detector = SelectionGestureDetector::new();

        detector.on_mouse_down(Point { x: 420, y: 260 }, 100, 2);
        assert_eq!(
            detector.on_mouse_up(Point { x: 424, y: 262 }, 140, 2),
            GestureOutcome::Candidate {
                cursor: Point { x: 424, y: 262 }
            }
        );

        detector.on_mouse_down(Point { x: 420, y: 260 }, 300, 3);
        assert_eq!(
            detector.on_mouse_up(Point { x: 420, y: 260 }, 340, 3),
            GestureOutcome::Candidate {
                cursor: Point { x: 420, y: 260 }
            }
        );

        detector.on_mouse_down(Point { x: 420, y: 260 }, 500, 2);
        assert_eq!(
            detector.on_mouse_up(Point { x: 450, y: 260 }, 540, 2),
            GestureOutcome::Ignore
        );

        detector.on_mouse_down(Point { x: 100, y: 100 }, 600, 1);
        detector.on_mouse_drag(Point { x: 180, y: 100 });
        assert_eq!(
            detector.handle_event(MouseGestureEvent::OtherInteraction),
            GestureOutcome::DismissPill
        );
        assert_eq!(
            detector.on_mouse_up(Point { x: 180, y: 100 }, 700, 1),
            GestureOutcome::Ignore
        );
    }

    #[test]
    fn is_analyzable_selection_filters_noise_and_accepts_english_text() {
        assert!(is_analyzable_selection(
            "The book Maya recommended won a prize."
        ));
        assert!(is_analyzable_selection("  syntax  "));
        assert!(is_analyzable_selection("ok"));
        assert!(is_analyzable_selection("run"));
        assert!(is_analyzable_selection("a"));
        assert!(is_analyzable_selection("I"));
        assert!(is_analyzable_selection("I'm"));
        assert!(is_analyzable_selection(&"a".repeat(2_400)));

        assert!(!is_analyzable_selection(""));
        assert!(!is_analyzable_selection("   \n\t  "));
        assert!(!is_analyzable_selection("2026"));
        assert!(!is_analyzable_selection("x"));
        assert!(!is_analyzable_selection("a1"));
        assert!(!is_analyzable_selection("纯中文界面标签 123"));
        assert!(!is_analyzable_selection("纯中文 ok"));
        assert!(!is_analyzable_selection(&"a".repeat(2_401)));
    }

    #[test]
    fn recommend_selection_mode_distinguishes_words_phrases_and_sentences() {
        assert_eq!(recommend_selection_mode(Some("bank")), SelectionMode::Word);
        assert_eq!(
            recommend_selection_mode(Some("bite the bullet")),
            SelectionMode::Word
        );
        assert_eq!(
            recommend_selection_mode(Some("We sat on the river bank.")),
            SelectionMode::Grammar
        );
        assert_eq!(
            recommend_selection_mode(Some("Done.")),
            SelectionMode::Grammar
        );
        assert_eq!(recommend_selection_mode(None), SelectionMode::Grammar);
    }

    #[test]
    fn extract_context_sentence_isolates_surrounding_sentence() {
        let window =
            "First sentence here. The board refused to sanction the overrun. Next sentence follows.";
        assert_eq!(
            extract_context_sentence(window, "sanction").as_deref(),
            Some("The board refused to sanction the overrun.")
        );
        assert_eq!(extract_context_sentence("sanction", "sanction"), None);
    }

    #[test]
    fn generation_guarded_auto_dismiss_never_clobbers_newer_pending_selection() {
        let state = SelectionAssistantState::new();
        assert!(state.is_popup_enabled());
        assert!(!state.is_exiting());
        assert!(!state.has_pending());

        let gen1 = state.record_pending(PendingSelection::Resolved {
            text: "First selected sentence.".into(),
            context_sentence: None,
            source_app: Some("Google Chrome".into()),
            cursor: Point { x: 120, y: 200 },
        });
        assert!(state.has_pending());

        let gen2 = state.record_pending(PendingSelection::DeferredCopy {
            cursor: Point { x: 340, y: 420 },
            source_pid: Some(4242),
            source_app: Some("Obsidian".into()),
            context_window: None,
        });
        assert!(gen2 > gen1);
        assert!(state.has_pending_fast());

        assert!(!state.expire_generation(gen1));
        assert!(state.has_pending());
        assert!(state.has_pending_fast());

        assert!(state.expire_generation(gen2));
        assert!(!state.has_pending());
        assert!(!state.has_pending_fast());

        let gen3 = state.record_pending(PendingSelection::Resolved {
            text: "Confirmed sentence.".into(),
            context_sentence: Some("Confirmed sentence.".into()),
            source_app: None,
            cursor: Point { x: 90, y: 110 },
        });
        assert_eq!(
            state.take_pending(),
            Some(PendingSelection::Resolved {
                text: "Confirmed sentence.".into(),
                context_sentence: Some("Confirmed sentence.".into()),
                source_app: None,
                cursor: Point { x: 90, y: 110 },
            })
        );
        assert!(!state.has_pending_fast());
        assert!(!state.expire_generation(gen3));

        let gen4 = state.record_pending(PendingSelection::DeferredCopy {
            cursor: Point { x: 50, y: 60 },
            source_pid: None,
            source_app: None,
            context_window: None,
        });
        assert!(state.set_popup_enabled(false));
        assert!(!state.is_popup_enabled());
        assert!(!state.has_pending());
        assert!(!state.expire_generation(gen4));
    }

    #[test]
    fn word_popover_guards_track_pin_and_input_active_and_reset_cleanly() {
        let state = SelectionAssistantState::new();
        assert!(!state.is_word_popover_pinned());
        assert!(!state.is_word_popover_input_active());
        assert!(!state.should_keep_word_popover_open());

        state.set_word_popover_pinned(true);
        assert!(state.is_word_popover_pinned());
        assert!(!state.is_word_popover_input_active());
        assert!(state.should_keep_word_popover_open());

        state.set_word_popover_pinned(false);
        assert!(!state.should_keep_word_popover_open());

        state.set_word_popover_input_active(true);
        assert!(!state.is_word_popover_pinned());
        assert!(state.is_word_popover_input_active());
        assert!(state.should_keep_word_popover_open());

        state.set_word_popover_pinned(true);
        assert!(state.should_keep_word_popover_open());

        state.reset_word_popover_guards();
        assert!(!state.is_word_popover_pinned());
        assert!(!state.is_word_popover_input_active());
        assert!(!state.should_keep_word_popover_open());
    }
}
