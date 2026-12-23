use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::menu::CheckMenuItem;
use tauri::{AppHandle, Emitter, Manager, Runtime, Wry};

use crate::os::floating_window::{Point, SELECTION_PILL_WINDOW_LABEL};
use crate::storage::DEFAULT_PRIVACY_BLACKLIST_APPS;

use super::gesture::SelectionMode;
use super::is_accessibility_trusted;

pub const SELECTION_CANDIDATE_EVENT: &str = "selection://candidate";
pub const WORD_LOOKUP_TRIGGER_EVENT: &str = "selection://word-lookup";
pub const ASSISTANT_STATUS_EVENT: &str = "assistant://status";
pub const PILL_AUTO_DISMISS_DURATION: Duration = Duration::from_secs(6);
pub const SELECTION_SETTLE_DELAY: Duration = Duration::from_millis(45);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AxCapturedSelection {
    pub text: String,
    pub context_sentence: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AxSelectionRead {
    Selected(AxCapturedSelection),
    ExplicitlyEmpty,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingSelection {
    Resolved {
        text: String,
        context_sentence: Option<String>,
        source_app: Option<String>,
        cursor: Point,
    },
    DeferredCopy {
        cursor: Point,
        source_pid: Option<i32>,
        source_app: Option<String>,
        context_window: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionCandidatePayload {
    pub preview_text: Option<String>,
    pub recommended_mode: SelectionMode,
    pub cursor: Point,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordLookupTriggerPayload {
    pub word: String,
    pub context_sentence: Option<String>,
    pub source_app: Option<String>,
    pub cursor: Point,
    pub latency_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionAssistantStatus {
    pub popup_enabled: bool,
    pub accessibility_trusted: bool,
    pub event_tap_active: bool,
    pub resident_in_tray: bool,
}

pub struct SelectionAssistantState {
    popup_enabled: AtomicBool,
    exiting: AtomicBool,
    resident_in_tray: AtomicBool,
    event_tap_active: AtomicBool,
    has_pending_flag: AtomicBool,
    word_popover_pinned: AtomicBool,
    word_popover_input_active: AtomicBool,
    generation: AtomicU64,
    pending: Mutex<Option<PendingSelection>>,
    tray_toggle_item: Mutex<Option<CheckMenuItem<Wry>>>,
    privacy_blacklist: RwLock<HashSet<String>>,
}

impl Default for SelectionAssistantState {
    fn default() -> Self {
        Self::new()
    }
}

impl SelectionAssistantState {
    pub fn new() -> Self {
        let defaults: HashSet<String> = DEFAULT_PRIVACY_BLACKLIST_APPS
            .iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .collect();
        Self {
            popup_enabled: AtomicBool::new(true),
            exiting: AtomicBool::new(false),
            resident_in_tray: AtomicBool::new(false),
            event_tap_active: AtomicBool::new(false),
            has_pending_flag: AtomicBool::new(false),
            word_popover_pinned: AtomicBool::new(false),
            word_popover_input_active: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            pending: Mutex::new(None),
            tray_toggle_item: Mutex::new(None),
            privacy_blacklist: RwLock::new(defaults),
        }
    }

    pub fn set_privacy_blacklist(&self, apps: &[String]) {
        let normalized: HashSet<String> = apps
            .iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        if let Ok(mut guard) = self.privacy_blacklist.write() {
            *guard = normalized;
        }
    }

    pub fn is_app_blacklisted(&self, source_app: Option<&str>, bundle_id: Option<&str>) -> bool {
        let Ok(guard) = self.privacy_blacklist.read() else {
            return false;
        };
        for candidate in [source_app, bundle_id].into_iter().flatten() {
            let norm = candidate.trim().to_ascii_lowercase();
            if !norm.is_empty() && guard.contains(&norm) {
                return true;
            }
        }
        false
    }

    pub fn is_popup_enabled(&self) -> bool {
        self.popup_enabled.load(Ordering::SeqCst)
    }

    pub fn set_popup_enabled(&self, enabled: bool) -> bool {
        self.popup_enabled.store(enabled, Ordering::SeqCst);
        if let Ok(guard) = self.tray_toggle_item.lock() {
            if let Some(item) = guard.as_ref() {
                let _ = item.set_checked(enabled);
            }
        }
        if !enabled {
            return self.clear_pending();
        }
        false
    }

    pub fn is_exiting(&self) -> bool {
        self.exiting.load(Ordering::SeqCst)
    }

    pub fn set_exiting(&self, exiting: bool) {
        self.exiting.store(exiting, Ordering::SeqCst);
    }

    pub fn is_resident_in_tray(&self) -> bool {
        self.resident_in_tray.load(Ordering::SeqCst)
    }

    pub fn set_resident_in_tray(&self, resident: bool) {
        self.resident_in_tray.store(resident, Ordering::SeqCst);
    }

    pub fn is_word_popover_pinned(&self) -> bool {
        self.word_popover_pinned.load(Ordering::SeqCst)
    }

    pub fn set_word_popover_pinned(&self, pinned: bool) {
        self.word_popover_pinned.store(pinned, Ordering::SeqCst);
    }

    pub fn is_word_popover_input_active(&self) -> bool {
        self.word_popover_input_active.load(Ordering::SeqCst)
    }

    pub fn set_word_popover_input_active(&self, active: bool) {
        self.word_popover_input_active
            .store(active, Ordering::SeqCst);
    }

    pub fn should_keep_word_popover_open(&self) -> bool {
        self.is_word_popover_pinned() || self.is_word_popover_input_active()
    }

    pub fn reset_word_popover_guards(&self) {
        self.word_popover_pinned.store(false, Ordering::SeqCst);
        self.word_popover_input_active.store(false, Ordering::SeqCst);
    }

    pub fn set_tray_toggle_item(&self, item: CheckMenuItem<Wry>) {
        if let Ok(mut guard) = self.tray_toggle_item.lock() {
            *guard = Some(item);
        }
    }

    pub fn has_pending_fast(&self) -> bool {
        self.has_pending_flag.load(Ordering::Acquire)
    }

    pub fn has_pending(&self) -> bool {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_some()
    }

    pub fn current_generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    pub fn record_pending(&self, selection: PendingSelection) -> u64 {
        let mut guard = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let next_gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        *guard = Some(selection);
        self.has_pending_flag.store(true, Ordering::Release);
        next_gen
    }

    pub fn take_pending(&self) -> Option<PendingSelection> {
        let mut guard = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.is_some() {
            self.generation.fetch_add(1, Ordering::SeqCst);
        }
        let taken = guard.take();
        self.has_pending_flag.store(false, Ordering::Release);
        taken
    }

    pub fn clear_pending(&self) -> bool {
        self.take_pending().is_some()
    }

    pub fn expire_generation(&self, expected_generation: u64) -> bool {
        let mut guard = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if self.generation.load(Ordering::SeqCst) == expected_generation && guard.is_some() {
            *guard = None;
            self.has_pending_flag.store(false, Ordering::Release);
            return true;
        }
        false
    }

    pub fn is_event_tap_active(&self) -> bool {
        self.event_tap_active.load(Ordering::SeqCst)
    }

    pub fn set_event_tap_active(&self, active: bool) -> bool {
        self.event_tap_active.swap(active, Ordering::SeqCst) != active
    }

    pub fn status(&self) -> SelectionAssistantStatus {
        SelectionAssistantStatus {
            popup_enabled: self.is_popup_enabled(),
            accessibility_trusted: is_accessibility_trusted(),
            event_tap_active: self.is_event_tap_active(),
            resident_in_tray: self.is_resident_in_tray(),
        }
    }
}

pub fn hide_pill_window<R: Runtime>(app: &AppHandle<R>) {
    let app_for_main = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(pill) = app_for_main.get_webview_window(SELECTION_PILL_WINDOW_LABEL) {
            let _ = pill.hide();
        }
    });
}

pub fn apply_popup_enabled(
    app: &AppHandle,
    assistant: &SelectionAssistantState,
    enabled: bool,
) -> SelectionAssistantStatus {
    assistant.set_popup_enabled(enabled);
    if !enabled {
        hide_pill_window(app);
    }
    let status = assistant.status();
    let _ = app.emit(ASSISTANT_STATUS_EVENT, &status);
    status
}
