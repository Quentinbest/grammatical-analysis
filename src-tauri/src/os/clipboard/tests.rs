use super::*;

#[test]
fn captures_selected_text_and_restores_prior_clipboard_on_success() {
    let clipboard = FakeClipboard::new(
        Some("PRIOR_CLIPBOARD_TEST".to_string()),
        FakeCopyBehavior::WriteImmediately("The book Maya recommended won a prize.".to_string()),
    );

    let captured = capture_selected_text_with_interval(&clipboard, Some(4242), 50, 1)
        .expect("capture should succeed");

    assert_eq!(captured, "The book Maya recommended won a prize.");
    assert_eq!(clipboard.copy_count(), 1);
    assert_eq!(clipboard.last_target_pid(), Some(4242));
    assert_eq!(
        clipboard.current_text().as_deref(),
        Some("PRIOR_CLIPBOARD_TEST")
    );
}

#[test]
fn detects_identical_text_copy_via_change_count_without_sentinel() {
    let clipboard = FakeClipboard::new(
        Some("Same sentence".to_string()),
        FakeCopyBehavior::WriteImmediately("Same sentence".to_string()),
    );

    let captured = capture_selected_text_with_interval(&clipboard, None, 50, 1)
        .expect("capture should detect fresh copy matching prior text via change_count");

    assert_eq!(captured, "Same sentence");
    assert_eq!(clipboard.current_text().as_deref(), Some("Same sentence"));
    assert_eq!(clipboard.restore_count(), 1);
}

#[test]
fn preserves_multi_type_non_text_snapshot_on_success_timeout_and_error() {
    let png_bytes = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0xFF];
    let rtf_bytes = br"{\rtf1\ansi\b Hello\b0 }".to_vec();
    let original_items = vec![vec![
        PasteboardRepresentation {
            uti: "public.png".to_string(),
            data: png_bytes,
        },
        PasteboardRepresentation {
            uti: "public.rtf".to_string(),
            data: rtf_bytes,
        },
    ]];

    let ok_clip = FakeClipboard::with_items(
        original_items.clone(),
        FakeCopyBehavior::WriteImmediately("Selected text".to_string()),
    );
    let captured = capture_selected_text_with_interval(&ok_clip, None, 50, 1)
        .expect("capture should succeed");
    assert_eq!(captured, "Selected text");
    assert_eq!(ok_clip.current_items(), original_items);

    let timeout_clip =
        FakeClipboard::with_items(original_items.clone(), FakeCopyBehavior::NoChange);
    let err = capture_selected_text_with_interval(&timeout_clip, None, 15, 2)
        .expect_err("capture should time out");
    assert_eq!(err, ClipboardError::CaptureTimeout { timeout_ms: 15 });
    assert_eq!(timeout_clip.current_items(), original_items);

    let err_clip = FakeClipboard::with_items(
        original_items.clone(),
        FakeCopyBehavior::AccessibilityDenied,
    );
    let err = capture_selected_text_with_interval(&err_clip, None, 50, 1)
        .expect_err("capture should surface AccessibilityDenied");
    assert_eq!(err, ClipboardError::AccessibilityDenied);
    assert_eq!(err_clip.current_items(), original_items);
}

#[test]
fn sensitive_skipped_concealed_type_does_not_overwrite_pasteboard_on_drop() {
    let secret_items = vec![vec![
        PasteboardRepresentation {
            uti: PASTEBOARD_TYPE_UTF8_PLAIN_TEXT.to_string(),
            data: b"super-secret-password".to_vec(),
        },
        PasteboardRepresentation {
            uti: PASTEBOARD_TYPE_CONCEALED.to_string(),
            data: Vec::new(),
        },
    ]];

    let clipboard = FakeClipboard::with_items(
        secret_items,
        FakeCopyBehavior::WriteImmediately("Public sentence".to_string()),
    );

    let captured = capture_selected_text_with_interval(&clipboard, None, 50, 1)
        .expect("capture should still succeed when prior item was concealed");

    assert_eq!(captured, "Public sentence");
    assert_eq!(
        clipboard.restore_count(),
        0,
        "ClipboardGuard must not overwrite pasteboard when snapshot is SensitiveSkipped"
    );
    assert_eq!(clipboard.current_text().as_deref(), Some("Public sentence"));
}

#[test]
fn polls_until_delayed_copy_lands_then_restores() {
    let clipboard = FakeClipboard::new(
        Some("ORIGINAL".to_string()),
        FakeCopyBehavior::WriteAfterPolls {
            text: "While walking home, the rain started.".to_string(),
            delay_polls: 3,
        },
    );

    let captured = capture_selected_text_with_interval(&clipboard, None, 100, 1)
        .expect("capture should succeed after polling");

    assert_eq!(captured, "While walking home, the rain started.");
    assert_eq!(clipboard.current_text().as_deref(), Some("ORIGINAL"));
}

#[test]
fn restores_prior_clipboard_on_timeout() {
    let clipboard = FakeClipboard::new(
        Some("PRIOR_CLIPBOARD_TEST".to_string()),
        FakeCopyBehavior::NoChange,
    );

    let err = capture_selected_text_with_interval(&clipboard, None, 15, 2)
        .expect_err("capture should time out when clipboard does not change");

    assert_eq!(err, ClipboardError::CaptureTimeout { timeout_ms: 15 });
    assert_eq!(
        clipboard.current_text().as_deref(),
        Some("PRIOR_CLIPBOARD_TEST")
    );
}

#[test]
fn restores_prior_clipboard_on_simulate_copy_error() {
    let clipboard = FakeClipboard::new(
        Some("PRIOR_CLIPBOARD_TEST".to_string()),
        FakeCopyBehavior::Fail("CGEventSourceCreate returned null".to_string()),
    );

    let err = capture_selected_text_with_interval(&clipboard, None, 50, 1)
        .expect_err("capture should surface simulate_copy failure");

    assert_eq!(
        err,
        ClipboardError::SimulateCopyFailed("CGEventSourceCreate returned null".to_string())
    );
    assert_eq!(
        clipboard.current_text().as_deref(),
        Some("PRIOR_CLIPBOARD_TEST")
    );
}

#[test]
fn restores_empty_clipboard_when_prior_was_none() {
    let clipboard = FakeClipboard::new(
        None,
        FakeCopyBehavior::WriteImmediately("Selected text".to_string()),
    );

    let captured = capture_selected_text_with_interval(&clipboard, None, 50, 1)
        .expect("capture should succeed");

    assert_eq!(captured, "Selected text");
    assert_eq!(clipboard.current_text(), None);
    assert!(clipboard.current_items().is_empty());
}

#[test]
fn rejects_whitespace_only_selection_and_restores_clipboard() {
    let clipboard = FakeClipboard::new(
        Some("KEEP_ME".to_string()),
        FakeCopyBehavior::WriteImmediately("   \n\t ".to_string()),
    );

    let err = capture_selected_text_with_interval(&clipboard, None, 50, 1)
        .expect_err("whitespace-only selection should error");

    assert_eq!(err, ClipboardError::EmptySelection);
    assert_eq!(clipboard.current_text().as_deref(), Some("KEEP_ME"));
}

#[test]
fn serializes_concurrent_captures_via_capture_lock() {
    use std::sync::Barrier;

    for _ in 0..5 {
        let clipboard = FakeClipboard::new(
            Some("USER_ORIGINAL_TEXT".to_string()),
            FakeCopyBehavior::WriteAfterPolls {
                text: "Selected clause".to_string(),
                delay_polls: 4,
            },
        );
        let barrier = Barrier::new(2);

        let (first, second) = thread::scope(|s| {
            let h1 = s.spawn(|| {
                barrier.wait();
                capture_selected_text_with_interval(&clipboard, None, 200, 2)
            });
            let h2 = s.spawn(|| {
                barrier.wait();
                capture_selected_text_with_interval(&clipboard, None, 200, 2)
            });
            (
                h1.join().expect("first capture thread should not panic"),
                h2.join().expect("second capture thread should not panic"),
            )
        });

        assert_eq!(
            first.expect("first capture should succeed"),
            "Selected clause"
        );
        assert_eq!(
            second.expect("second capture should succeed"),
            "Selected clause"
        );
        assert_eq!(clipboard.copy_count(), 2);
        assert_eq!(clipboard.restore_count(), 2);
        assert_eq!(
            clipboard.current_text().as_deref(),
            Some("USER_ORIGINAL_TEXT")
        );
    }
}

#[test]
fn repeated_captures_survive_transient_restore_marker() {
    let clipboard = FakeClipboard::new(
        Some("ORIGINAL_USER_CLIPBOARD".to_string()),
        FakeCopyBehavior::WriteImmediately("SELECTION_1".to_string()),
    );

    let first = capture_selected_text_with_interval(&clipboard, None, 50, 1)
        .expect("first capture should succeed");
    assert_eq!(first, "SELECTION_1");
    assert_eq!(
        clipboard.current_text().as_deref(),
        Some("ORIGINAL_USER_CLIPBOARD")
    );

    let second = capture_selected_text_with_interval(&clipboard, None, 50, 1)
        .expect("second capture should also restore original clipboard");
    assert_eq!(second, "SELECTION_1");
    assert_eq!(
        clipboard.current_text().as_deref(),
        Some("ORIGINAL_USER_CLIPBOARD")
    );
    assert_eq!(clipboard.restore_count(), 2);
}

#[test]
fn accessibility_denied_without_clipboard_change_skips_restore() {
    let clipboard = FakeClipboard::new(
        Some("UNTOUCHED_CLIPBOARD".to_string()),
        FakeCopyBehavior::AccessibilityDenied,
    );

    let err = capture_selected_text_with_interval(&clipboard, None, 50, 1)
        .expect_err("should surface AccessibilityDenied");
    assert_eq!(err, ClipboardError::AccessibilityDenied);
    assert_eq!(clipboard.restore_count(), 0);
    assert_eq!(
        clipboard.current_text().as_deref(),
        Some("UNTOUCHED_CLIPBOARD")
    );
}

#[test]
fn oversized_clipboard_returns_oversized_skipped_and_does_not_clear() {
    let big = vec![vec![PasteboardRepresentation {
        uti: "public.tiff".to_string(),
        data: vec![0xAB; MAX_SNAPSHOT_BYTES + 1],
    }]];
    let clipboard = FakeClipboard::with_items(big, FakeCopyBehavior::NoChange);
    let err = capture_selected_text_with_interval(&clipboard, None, 10, 2)
        .expect_err("should time out");
    assert_eq!(err, ClipboardError::CaptureTimeout { timeout_ms: 10 });
    assert_eq!(clipboard.restore_count(), 0);
    assert_eq!(clipboard.current_items().len(), 1);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "mutates macOS system pasteboard; run explicitly outside sandbox"]
fn system_clipboard_preserves_utf8_and_multi_type_roundtrip() {
    let _guard = ClipboardGuard::snapshot(&SystemClipboard).expect("snapshot clipboard");
    let sample = "If you’ve “experienced” — a bad one… 中文 😀";

    let snapshot = ClipboardSnapshot::Items(vec![vec![PasteboardRepresentation {
        uti: PASTEBOARD_TYPE_UTF8_PLAIN_TEXT.to_string(),
        data: sample.as_bytes().to_vec(),
    }]]);
    SystemClipboard
        .restore(snapshot)
        .expect("write UTF-8 text to system clipboard");
    let read_back = SystemClipboard
        .read_text()
        .expect("read UTF-8 text from system clipboard");

    assert_eq!(read_back.as_deref(), Some(sample));
}
