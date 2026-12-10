use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::menu::CheckMenuItem;
use tauri::{AppHandle, Emitter, Manager, Runtime, Wry};

use crate::os::floating_window::{
    show_pill_window_near_cursor, Point, Rect, DEFAULT_WINDOW_MARGIN, SELECTION_PILL_WINDOW_LABEL,
};
use crate::storage::DEFAULT_PRIVACY_BLACKLIST_APPS;

pub const SELECTION_CANDIDATE_EVENT: &str = "selection://candidate";
pub const WORD_LOOKUP_TRIGGER_EVENT: &str = "selection://word-lookup";
pub const ASSISTANT_STATUS_EVENT: &str = "assistant://status";
pub const PILL_AUTO_DISMISS_DURATION: Duration = Duration::from_secs(6);
pub const SELECTION_SETTLE_DELAY: Duration = Duration::from_millis(45);

const MIN_DRAG_DISTANCE: f64 = 12.0;
const MIN_DRAG_DURATION_MS: u64 = 50;
const MAX_DRAG_DURATION_MS: u64 = 15_000;
const MAX_MULTI_CLICK_DISTANCE: f64 = 10.0;
const MAX_ANALYZABLE_CHARS: usize = 2_400;
const MIN_ASCII_LETTERS: usize = 1;
const MAX_WORD_RECOMMEND_WORDS: usize = 3;
const MAX_WORD_RECOMMEND_CHARS: usize = 32;
const MAX_CONTEXT_SENTENCE_CHARS: usize = 320;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SelectionMode {
    Word,
    Grammar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseGestureEvent {
    LeftMouseDown {
        point: Point,
        at_ms: u64,
        click_count: i64,
    },
    LeftMouseDragged {
        point: Point,
    },
    LeftMouseUp {
        point: Point,
        at_ms: u64,
        click_count: i64,
    },
    OtherInteraction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GestureOutcome {
    Candidate { cursor: Point },
    DismissPill,
    Ignore,
}

#[derive(Debug, Clone, Copy)]
struct ActivePress {
    start_point: Point,
    start_at_ms: u64,
    click_count: i64,
    dragged: bool,
}

#[derive(Debug, Default, Clone)]
pub struct SelectionGestureDetector {
    active_press: Option<ActivePress>,
}

impl SelectionGestureDetector {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn handle_event(&mut self, event: MouseGestureEvent) -> GestureOutcome {
        match event {
            MouseGestureEvent::LeftMouseDown {
                point,
                at_ms,
                click_count,
            } => self.on_mouse_down(point, at_ms, click_count),
            MouseGestureEvent::LeftMouseDragged { point } => self.on_mouse_drag(point),
            MouseGestureEvent::LeftMouseUp {
                point,
                at_ms,
                click_count,
            } => self.on_mouse_up(point, at_ms, click_count),
            MouseGestureEvent::OtherInteraction => self.on_other_interaction(),
        }
    }

    pub fn on_mouse_down(&mut self, point: Point, at_ms: u64, click_count: i64) -> GestureOutcome {
        self.active_press = Some(ActivePress {
            start_point: point,
            start_at_ms: at_ms,
            click_count,
            dragged: false,
        });
        GestureOutcome::Ignore
    }

    pub fn on_mouse_drag(&mut self, _point: Point) -> GestureOutcome {
        if let Some(press) = &mut self.active_press {
            press.dragged = true;
        }
        GestureOutcome::Ignore
    }

    pub fn on_mouse_up(&mut self, point: Point, at_ms: u64, click_count: i64) -> GestureOutcome {
        let Some(press) = self.active_press.take() else {
            return GestureOutcome::Ignore;
        };

        let dx = f64::from(point.x.saturating_sub(press.start_point.x));
        let dy = f64::from(point.y.saturating_sub(press.start_point.y));
        let distance = (dx * dx + dy * dy).sqrt();
        let duration_ms = at_ms.saturating_sub(press.start_at_ms);
        let effective_clicks = click_count.max(press.click_count);

        if press.dragged && distance >= MIN_DRAG_DISTANCE {
            if (MIN_DRAG_DURATION_MS..=MAX_DRAG_DURATION_MS).contains(&duration_ms) {
                return GestureOutcome::Candidate { cursor: point };
            }
            return GestureOutcome::Ignore;
        }

        if effective_clicks >= 2 && distance <= MAX_MULTI_CLICK_DISTANCE {
            return GestureOutcome::Candidate { cursor: point };
        }

        if effective_clicks <= 1 && distance < MIN_DRAG_DISTANCE {
            return GestureOutcome::DismissPill;
        }

        GestureOutcome::Ignore
    }

    pub fn on_other_interaction(&mut self) -> GestureOutcome {
        self.active_press = None;
        GestureOutcome::DismissPill
    }
}

pub fn is_analyzable_selection(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }

    let mut char_count = 0usize;
    let mut ascii_letters = 0usize;
    let mut only_word_chars = true;
    for ch in trimmed.chars() {
        char_count += 1;
        if char_count > MAX_ANALYZABLE_CHARS {
            return false;
        }
        if ch.is_ascii_alphabetic() {
            ascii_letters += 1;
        } else if !matches!(ch, '\'' | '-' | '\u{2019}') {
            only_word_chars = false;
        }
    }

    if ascii_letters < MIN_ASCII_LETTERS {
        return false;
    }
    if ascii_letters == 1 {
        return char_count == 1 && matches!(trimmed.to_ascii_lowercase().as_str(), "a" | "i");
    }
    if ascii_letters <= 3 {
        return only_word_chars && char_count <= 5;
    }
    true
}

pub fn recommend_selection_mode(text: Option<&str>) -> SelectionMode {
    let Some(raw) = text else {
        return SelectionMode::Grammar;
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_WORD_RECOMMEND_CHARS {
        return SelectionMode::Grammar;
    }
    if trimmed.contains(['.', '?', '!', ';', '\n']) {
        return SelectionMode::Grammar;
    }
    let word_count = trimmed.split_whitespace().count();
    if (1..=MAX_WORD_RECOMMEND_WORDS).contains(&word_count) {
        SelectionMode::Word
    } else {
        SelectionMode::Grammar
    }
}

fn find_word_match_byte_index(window: &str, selected: &str) -> Option<usize> {
    let win_lower = window.to_ascii_lowercase();
    let sel_lower = selected.to_ascii_lowercase();
    let is_ascii_word = selected.chars().all(|c| c.is_ascii_alphanumeric());
    let midpoint = window.len() / 2;

    let mut best_whole: Option<(usize, usize)> = None;
    let mut best_any: Option<(usize, usize)> = None;
    let mut search_from = 0;

    while let Some(rel) = win_lower[search_from..].find(&sel_lower) {
        let idx = search_from + rel;
        let end = idx + selected.len();
        if window.is_char_boundary(idx) && window.is_char_boundary(end) {
            let dist = idx.abs_diff(midpoint);
            if best_any.is_none_or(|(_, d)| dist < d) {
                best_any = Some((idx, dist));
            }
            if is_ascii_word {
                let left_ok = window[..idx]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !c.is_ascii_alphanumeric());
                let right_ok = window[end..]
                    .chars()
                    .next()
                    .is_none_or(|c| !c.is_ascii_alphanumeric());
                if left_ok && right_ok && best_whole.is_none_or(|(_, d)| dist < d) {
                    best_whole = Some((idx, dist));
                }
            }
        }
        search_from = idx + 1;
        while search_from < win_lower.len() && !win_lower.is_char_boundary(search_from) {
            search_from += 1;
        }
    }

    best_whole.or(best_any).map(|(idx, _)| idx)
}

pub fn extract_context_sentence(window: &str, selected: &str) -> Option<String> {
    let sel = selected.trim();
    let win = window.trim();
    if sel.is_empty() || win.is_empty() || win.len() <= sel.len() {
        return None;
    }

    let match_idx = find_word_match_byte_index(win, sel);

    let candidate = if let Some(idx) = match_idx {
        let before = &win[..idx];
        let start = before
            .rfind(['.', '?', '!', '。', '？', '！', '\n'])
            .map(|pos| pos + before[pos..].chars().next().map_or(1, char::len_utf8))
            .unwrap_or(0);
        let after_start = (idx + sel.len()).min(win.len());
        let after = &win[after_start..];
        let end = after
            .find(['.', '?', '!', '。', '？', '！', '\n'])
            .map(|pos| after_start + pos + after[pos..].chars().next().map_or(1, char::len_utf8))
            .unwrap_or(win.len());
        win[start..end].trim()
    } else {
        win
    };

    let normalized: String = candidate.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.is_empty() || normalized.eq_ignore_ascii_case(sel) {
        return None;
    }
    if normalized.chars().count() <= MAX_CONTEXT_SENTENCE_CHARS {
        Some(normalized)
    } else {
        let truncated: String = normalized.chars().take(MAX_CONTEXT_SENTENCE_CHARS).collect();
        Some(truncated.trim_end().to_string())
    }
}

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
    pub resident_in_tray: bool,
}

pub struct SelectionAssistantState {
    popup_enabled: AtomicBool,
    exiting: AtomicBool,
    resident_in_tray: AtomicBool,
    has_pending_flag: AtomicBool,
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
            has_pending_flag: AtomicBool::new(false),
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

    pub fn status(&self) -> SelectionAssistantStatus {
        SelectionAssistantStatus {
            popup_enabled: self.is_popup_enabled(),
            accessibility_trusted: is_accessibility_trusted(),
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

#[cfg(target_os = "macos")]
mod macos {
    use std::collections::HashSet;
    use std::ffi::{c_char, c_void, CStr};
    use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
    use std::sync::mpsc::{self, Sender};
    use std::sync::{Arc, Mutex, OnceLock};
    use std::time::{Duration, Instant};

    use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

    use crate::os::lookup_popover::{hide_word_popover, WORD_POPOVER_WINDOW_LABEL};

    use super::{
        extract_context_sentence, is_analyzable_selection, recommend_selection_mode,
        show_pill_window_near_cursor, AxCapturedSelection, AxSelectionRead, GestureOutcome,
        MouseGestureEvent, PendingSelection, Point, Rect, SelectionAssistantState,
        SelectionCandidatePayload, SelectionGestureDetector, DEFAULT_WINDOW_MARGIN,
        PILL_AUTO_DISMISS_DURATION, SELECTION_CANDIDATE_EVENT, SELECTION_PILL_WINDOW_LABEL,
        SELECTION_SETTLE_DELAY,
    };

    type CFTypeRef = *const c_void;
    type CFStringRef = *const c_void;
    type CFArrayRef = *const c_void;
    type CFDictionaryRef = *const c_void;
    type CFNumberRef = *const c_void;
    type CFAllocatorRef = *const c_void;
    type CFMachPortRef = *mut c_void;
    type CFRunLoopSourceRef = *mut c_void;
    type CFRunLoopRef = *mut c_void;
    type CFRunLoopMode = CFStringRef;
    type CFIndex = isize;
    type CFTypeID = usize;
    type CFStringEncoding = u32;
    type CFNumberType = CFIndex;

    type AXUIElementRef = CFTypeRef;
    type AXValueRef = CFTypeRef;
    type AXError = i32;
    type AXValueType = u32;

    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    struct CFRange {
        location: CFIndex,
        length: CFIndex,
    }

    type CGEventRef = *mut c_void;
    type CGEventTapProxy = *mut c_void;
    type CGEventMask = u64;
    type CGEventType = u32;
    type CGEventField = u32;
    type CGEventTapLocation = u32;
    type CGEventTapPlacement = u32;
    type CGEventTapOptions = u32;

    #[repr(C)]
    #[derive(Debug, Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    type CGEventTapCallBack = unsafe extern "C" fn(
        proxy: CGEventTapProxy,
        event_type: CGEventType,
        event: CGEventRef,
        user_info: *mut c_void,
    ) -> CGEventRef;

    const K_CF_STRING_ENCODING_UTF8: CFStringEncoding = 0x0800_0100;
    const K_CF_NUMBER_SINT32_TYPE: CFNumberType = 3;
    const K_CF_NUMBER_SINT64_TYPE: CFNumberType = 4;
    const K_AX_ERROR_SUCCESS: AXError = 0;
    const K_AX_VALUE_CF_RANGE_TYPE: AXValueType = 4;
    const AX_CONTEXT_WINDOW_RADIUS: CFIndex = 240;
    const AX_MAX_SAFE_FULL_VALUE_CHARS: i64 = 8_192;
    const AX_IPC_TIMEOUT_SECS: f32 = 0.15;
    const MANUAL_AX_SETTLE_DELAY: Duration = Duration::from_millis(35);
    const AX_PARAGRAPH_NODE_BUDGET: usize = 48;

    const K_CG_WINDOW_LIST_OPTION_ON_SCREEN_ONLY: u32 = 1 << 0;
    const K_CG_WINDOW_LIST_EXCLUDE_DESKTOP_ELEMENTS: u32 = 1 << 4;

    const K_CG_SESSION_EVENT_TAP: CGEventTapLocation = 1;
    const K_CG_HEAD_INSERT_EVENT_TAP: CGEventTapPlacement = 0;
    const K_CG_EVENT_TAP_OPTION_LISTEN_ONLY: CGEventTapOptions = 0x0000_0001;

    const K_CG_EVENT_LEFT_MOUSE_DOWN: CGEventType = 1;
    const K_CG_EVENT_LEFT_MOUSE_UP: CGEventType = 2;
    const K_CG_EVENT_RIGHT_MOUSE_DOWN: CGEventType = 3;
    const K_CG_EVENT_LEFT_MOUSE_DRAGGED: CGEventType = 6;
    const K_CG_EVENT_KEY_DOWN: CGEventType = 10;
    const K_CG_EVENT_SCROLL_WHEEL: CGEventType = 22;
    const K_CG_KEYBOARD_EVENT_KEYCODE: u32 = 9;
    const MACOS_KEYCODE_ESCAPE: i64 = 53;
    const K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT: CGEventType = 0xFFFF_FFFE;
    const K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT: CGEventType = 0xFFFF_FFFF;

    const K_CG_MOUSE_EVENT_CLICK_STATE: CGEventField = 1;
    const TAP_RETRY_INTERVAL: Duration = Duration::from_secs(5);

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        #[link_name = "kCFRunLoopCommonModes"]
        static K_CF_RUN_LOOP_COMMON_MODES: CFRunLoopMode;
        #[link_name = "kCFBooleanTrue"]
        static K_CF_BOOLEAN_TRUE: CFTypeRef;

        fn CFRelease(cf: CFTypeRef);
        fn CFGetTypeID(cf: CFTypeRef) -> CFTypeID;
        fn CFStringGetTypeID() -> CFTypeID;
        fn CFNumberGetTypeID() -> CFTypeID;
        fn CFArrayGetTypeID() -> CFTypeID;
        fn CFNumberGetValue(
            number: CFNumberRef,
            the_type: CFNumberType,
            value_ptr: *mut c_void,
        ) -> u8;
        fn CFArrayGetCount(the_array: CFArrayRef) -> CFIndex;
        fn CFArrayGetValueAtIndex(the_array: CFArrayRef, idx: CFIndex) -> CFTypeRef;
        fn CFDictionaryGetValue(the_dict: CFDictionaryRef, key: CFTypeRef) -> CFTypeRef;
        fn CFStringCreateWithBytes(
            alloc: CFAllocatorRef,
            bytes: *const u8,
            num_bytes: CFIndex,
            encoding: CFStringEncoding,
            is_external_representation: u8,
        ) -> CFStringRef;
        fn CFStringGetLength(the_string: CFStringRef) -> CFIndex;
        fn CFStringGetMaximumSizeForEncoding(
            length: CFIndex,
            encoding: CFStringEncoding,
        ) -> CFIndex;
        fn CFStringGetCString(
            the_string: CFStringRef,
            buffer: *mut c_char,
            buffer_size: CFIndex,
            encoding: CFStringEncoding,
        ) -> u8;
        fn CFMachPortCreateRunLoopSource(
            allocator: CFAllocatorRef,
            port: CFMachPortRef,
            order: CFIndex,
        ) -> CFRunLoopSourceRef;
        fn CFRunLoopGetCurrent() -> CFRunLoopRef;
        fn CFRunLoopAddSource(
            rl: CFRunLoopRef,
            source: CFRunLoopSourceRef,
            mode: CFRunLoopMode,
        );
        fn CFRunLoopRun();
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> u8;
        fn AXUIElementCreateSystemWide() -> AXUIElementRef;
        fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
        fn AXUIElementSetMessagingTimeout(
            element: AXUIElementRef,
            timeout_in_seconds: f32,
        ) -> AXError;
        fn AXUIElementCopyAttributeValue(
            element: AXUIElementRef,
            attribute: CFStringRef,
            value: *mut CFTypeRef,
        ) -> AXError;
        fn AXUIElementSetAttributeValue(
            element: AXUIElementRef,
            attribute: CFStringRef,
            value: CFTypeRef,
        ) -> AXError;
        fn AXUIElementCopyParameterizedAttributeValue(
            element: AXUIElementRef,
            parameterized_attribute: CFStringRef,
            parameter: CFTypeRef,
            result: *mut CFTypeRef,
        ) -> AXError;
        fn AXUIElementCopyElementAtPosition(
            application: AXUIElementRef,
            x: f32,
            y: f32,
            element: *mut AXUIElementRef,
        ) -> AXError;
        fn AXTextMarkerRangeGetTypeID() -> CFTypeID;
        fn AXTextMarkerRangeCopyStartMarker(text_marker_range: CFTypeRef) -> CFTypeRef;
        fn AXValueCreate(the_type: AXValueType, value_ptr: *const c_void) -> AXValueRef;
        fn AXValueGetValue(
            value: AXValueRef,
            the_type: AXValueType,
            value_ptr: *mut c_void,
        ) -> u8;
        fn AXValueGetTypeID() -> CFTypeID;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGWindowListCopyWindowInfo(option: u32, relative_to_window: u32) -> CFArrayRef;
        fn CGEventTapCreate(
            tap: CGEventTapLocation,
            place: CGEventTapPlacement,
            options: CGEventTapOptions,
            events_of_interest: CGEventMask,
            callback: CGEventTapCallBack,
            user_info: *mut c_void,
        ) -> CFMachPortRef;
        fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
        fn CGEventGetLocation(event: CGEventRef) -> CGPoint;
        fn CGEventGetIntegerValueField(event: CGEventRef, field: CGEventField) -> i64;
    }

    struct CfGuard(CFTypeRef);

    impl Drop for CfGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    CFRelease(self.0);
                }
            }
        }
    }

    fn create_cfstring(text: &str) -> CfGuard {
        let ptr = unsafe {
            CFStringCreateWithBytes(
                std::ptr::null(),
                text.as_ptr(),
                text.len() as CFIndex,
                K_CF_STRING_ENCODING_UTF8,
                0,
            )
        };
        CfGuard(ptr)
    }

    fn cfstring_to_string(cf_str: CFStringRef) -> Option<String> {
        if cf_str.is_null() {
            return None;
        }
        let utf16_len = unsafe { CFStringGetLength(cf_str) };
        if utf16_len <= 0 {
            return Some(String::new());
        }
        let max_size =
            unsafe { CFStringGetMaximumSizeForEncoding(utf16_len, K_CF_STRING_ENCODING_UTF8) }
                .saturating_add(1);
        if max_size <= 0 {
            return None;
        }
        let mut buf = vec![0u8; max_size as usize];
        let ok = unsafe {
            CFStringGetCString(
                cf_str,
                buf.as_mut_ptr().cast::<c_char>(),
                max_size,
                K_CF_STRING_ENCODING_UTF8,
            )
        };
        if ok == 0 {
            return None;
        }
        CStr::from_bytes_until_nul(&buf)
            .ok()
            .and_then(|cstr| cstr.to_str().ok())
            .map(str::to_owned)
    }

    pub fn is_accessibility_trusted() -> bool {
        unsafe { AXIsProcessTrusted() != 0 }
    }

    fn is_non_selectable_ax_role(role: &str) -> bool {
        matches!(
            role,
            "AXScrollBar"
                | "AXSlider"
                | "AXSplitter"
                | "AXGrowArea"
                | "AXMenuItem"
                | "AXToolbar"
                | "AXValueIndicator"
                | "AXImage"
                | "AXButton"
                | "AXCheckBox"
                | "AXRadioButton"
                | "AXPopUpButton"
                | "AXMenuButton"
                | "AXTabGroup"
                | "AXOutline"
                | "AXList"
                | "AXIcon"
                | "AXColorWell"
                | "AXBusyIndicator"
                | "AXProgressIndicator"
                | "AXIncrementor"
        )
    }

    fn is_non_text_window_owner(owner_name: &str) -> bool {
        matches!(
            owner_name,
            "Finder"
                | "Dock"
                | "Window Server"
                | "SystemUIServer"
                | "Control Center"
                | "Notification Center"
                | "ScreenSaverEngine"
                | "loginwindow"
        )
    }

    struct FrontmostWindowOwner {
        pid: Option<i32>,
        owner_name: Option<String>,
    }

    fn bundle_id_for_pid(pid: i32) -> Option<String> {
        extern "C" {
            fn objc_getClass(name: *const c_char) -> *const c_void;
            fn sel_registerName(name: *const c_char) -> *const c_void;
            fn objc_msgSend();
        }
        unsafe {
            let cls = objc_getClass(c"NSRunningApplication".as_ptr());
            if cls.is_null() {
                return None;
            }
            let sel_with_pid = sel_registerName(c"runningApplicationWithProcessIdentifier:".as_ptr());
            let fn_with_pid: unsafe extern "C" fn(*const c_void, *const c_void, i32) -> *const c_void =
                std::mem::transmute(objc_msgSend as *const ());
            let app = fn_with_pid(cls, sel_with_pid, pid);
            if app.is_null() {
                return None;
            }
            let sel_bundle = sel_registerName(c"bundleIdentifier".as_ptr());
            let fn_bundle: unsafe extern "C" fn(*const c_void, *const c_void) -> *const c_void =
                std::mem::transmute(objc_msgSend as *const ());
            let ns_str = fn_bundle(app, sel_bundle);
            if ns_str.is_null() {
                return None;
            }
            let sel_utf8 = sel_registerName(c"UTF8String".as_ptr());
            let fn_utf8: unsafe extern "C" fn(*const c_void, *const c_void) -> *const c_char =
                std::mem::transmute(objc_msgSend as *const ());
            let c_ptr = fn_utf8(ns_str, sel_utf8);
            if c_ptr.is_null() {
                return None;
            }
            Some(CStr::from_ptr(c_ptr).to_string_lossy().into_owned())
        }
    }

    pub(super) fn frontmost_app_identity_macos() -> (Option<String>, Option<String>) {
        let owner = inspect_topmost_window_owner();
        let bundle_id = owner.pid.and_then(bundle_id_for_pid);
        (owner.owner_name, bundle_id)
    }

    fn inspect_topmost_window_owner() -> FrontmostWindowOwner {
        let options = K_CG_WINDOW_LIST_OPTION_ON_SCREEN_ONLY
            | K_CG_WINDOW_LIST_EXCLUDE_DESKTOP_ELEMENTS;
        let list_raw = unsafe { CGWindowListCopyWindowInfo(options, 0) };
        if list_raw.is_null() {
            return FrontmostWindowOwner {
                pid: None,
                owner_name: None,
            };
        }
        let list_guard = CfGuard(list_raw);
        let count = unsafe { CFArrayGetCount(list_guard.0) };

        let key_layer = create_cfstring("kCGWindowLayer");
        let key_pid = create_cfstring("kCGWindowOwnerPID");
        let key_owner = create_cfstring("kCGWindowOwnerName");
        if key_layer.0.is_null() || key_pid.0.is_null() || key_owner.0.is_null() {
            return FrontmostWindowOwner {
                pid: None,
                owner_name: None,
            };
        }

        for idx in 0..count {
            let dict = unsafe { CFArrayGetValueAtIndex(list_guard.0, idx) };
            if dict.is_null() {
                continue;
            }
            let layer_ref = unsafe { CFDictionaryGetValue(dict, key_layer.0) };
            if layer_ref.is_null() || unsafe { CFGetTypeID(layer_ref) != CFNumberGetTypeID() } {
                continue;
            }
            let mut layer: i32 = -1;
            let layer_ok = unsafe {
                CFNumberGetValue(
                    layer_ref,
                    K_CF_NUMBER_SINT32_TYPE,
                    (&mut layer as *mut i32).cast::<c_void>(),
                )
            };
            if layer_ok == 0 || layer != 0 {
                continue;
            }

            let mut pid: Option<i32> = None;
            let pid_ref = unsafe { CFDictionaryGetValue(dict, key_pid.0) };
            if !pid_ref.is_null() && unsafe { CFGetTypeID(pid_ref) == CFNumberGetTypeID() } {
                let mut raw_pid: i32 = 0;
                let pid_ok = unsafe {
                    CFNumberGetValue(
                        pid_ref,
                        K_CF_NUMBER_SINT32_TYPE,
                        (&mut raw_pid as *mut i32).cast::<c_void>(),
                    )
                };
                if pid_ok != 0 && raw_pid > 0 {
                    pid = Some(raw_pid);
                }
            }

            let mut owner_name: Option<String> = None;
            let owner_ref = unsafe { CFDictionaryGetValue(dict, key_owner.0) };
            if !owner_ref.is_null() && unsafe { CFGetTypeID(owner_ref) == CFStringGetTypeID() } {
                owner_name = cfstring_to_string(owner_ref);
            }

            return FrontmostWindowOwner { pid, owner_name };
        }

        FrontmostWindowOwner {
            pid: None,
            owner_name: None,
        }
    }

    fn set_ax_timeout(el: AXUIElementRef) {
        if !el.is_null() {
            unsafe {
                AXUIElementSetMessagingTimeout(el, AX_IPC_TIMEOUT_SECS);
            }
        }
    }

    fn copy_ax_attr_raw(el: AXUIElementRef, attr_name: &str) -> Option<CfGuard> {
        let attr = create_cfstring(attr_name);
        if attr.0.is_null() {
            return None;
        }
        let mut raw: CFTypeRef = std::ptr::null();
        let err = unsafe { AXUIElementCopyAttributeValue(el, attr.0, &mut raw) };
        if err != K_AX_ERROR_SUCCESS || raw.is_null() {
            None
        } else {
            Some(CfGuard(raw))
        }
    }

    fn copy_ax_param_raw(
        el: AXUIElementRef,
        attr_name: &str,
        param: CFTypeRef,
    ) -> Option<CfGuard> {
        let attr = create_cfstring(attr_name);
        if attr.0.is_null() {
            return None;
        }
        let mut raw: CFTypeRef = std::ptr::null();
        let err = unsafe {
            AXUIElementCopyParameterizedAttributeValue(el, attr.0, param, &mut raw)
        };
        if err != K_AX_ERROR_SUCCESS || raw.is_null() {
            None
        } else {
            Some(CfGuard(raw))
        }
    }

    fn copy_ax_attr_string(el: AXUIElementRef, attr_name: &str) -> Option<String> {
        let guard = copy_ax_attr_raw(el, attr_name)?;
        if unsafe { CFGetTypeID(guard.0) != CFStringGetTypeID() } {
            return None;
        }
        cfstring_to_string(guard.0)
    }

    fn copy_ax_param_string(
        el: AXUIElementRef,
        attr_name: &str,
        param: CFTypeRef,
    ) -> Option<String> {
        let guard = copy_ax_param_raw(el, attr_name, param)?;
        if unsafe { CFGetTypeID(guard.0) != CFStringGetTypeID() } {
            return None;
        }
        cfstring_to_string(guard.0)
    }

    fn copy_ax_attr_i64(el: AXUIElementRef, attr_name: &str) -> Option<i64> {
        let guard = copy_ax_attr_raw(el, attr_name)?;
        if unsafe { CFGetTypeID(guard.0) != CFNumberGetTypeID() } {
            return None;
        }
        let mut val: i64 = 0;
        let ok = unsafe {
            CFNumberGetValue(
                guard.0,
                K_CF_NUMBER_SINT64_TYPE,
                (&mut val as *mut i64).cast::<c_void>(),
            )
        };
        (ok != 0).then_some(val)
    }

    fn copy_ax_attr_range(el: AXUIElementRef, attr_name: &str) -> Option<CFRange> {
        let guard = copy_ax_attr_raw(el, attr_name)?;
        if unsafe { CFGetTypeID(guard.0) != AXValueGetTypeID() } {
            return None;
        }
        let mut range = CFRange::default();
        let ok = unsafe {
            AXValueGetValue(
                guard.0,
                K_AX_VALUE_CF_RANGE_TYPE,
                (&mut range as *mut CFRange).cast::<c_void>(),
            )
        };
        (ok != 0).then_some(range)
    }

    fn copy_ax_string_for_range(el: AXUIElementRef, range: CFRange) -> Option<String> {
        let range_val = CfGuard(unsafe {
            AXValueCreate(
                K_AX_VALUE_CF_RANGE_TYPE,
                (&range as *const CFRange).cast::<c_void>(),
            )
        });
        if range_val.0.is_null() {
            return None;
        }
        copy_ax_param_string(el, "AXStringForRange", range_val.0)
    }

    fn copy_start_marker(marker_range: CFTypeRef) -> Option<CfGuard> {
        if marker_range.is_null()
            || unsafe { CFGetTypeID(marker_range) != AXTextMarkerRangeGetTypeID() }
        {
            return None;
        }
        let start = unsafe { AXTextMarkerRangeCopyStartMarker(marker_range) };
        if start.is_null() {
            None
        } else {
            Some(CfGuard(start))
        }
    }

    fn is_secure_ax_element(el: AXUIElementRef) -> bool {
        let role = copy_ax_attr_string(el, "AXRole");
        let subrole = copy_ax_attr_string(el, "AXSubrole");
        role.as_deref().map(str::trim) == Some("AXSecureTextField")
            || subrole.as_deref().map(str::trim) == Some("AXSecureTextField")
    }

    fn collect_static_text_bounded(
        el: AXUIElementRef,
        depth: usize,
        out: &mut String,
        budget: &mut usize,
    ) {
        if depth > 3 || *budget == 0 || out.len() >= 1_200 {
            return;
        }
        *budget -= 1;
        set_ax_timeout(el);
        if is_secure_ax_element(el) {
            return;
        }
        let role = copy_ax_attr_string(el, "AXRole").unwrap_or_default();
        if role == "AXStaticText" {
            if let Some(val) = copy_ax_attr_string(el, "AXValue") {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    if !out.is_empty() && !out.ends_with(' ') {
                        out.push(' ');
                    }
                    out.push_str(trimmed);
                }
            }
            return;
        }
        if let Some(children) = copy_ax_attr_raw(el, "AXChildren") {
            if unsafe { CFGetTypeID(children.0) == CFArrayGetTypeID() } {
                let count = unsafe { CFArrayGetCount(children.0) }.min(32);
                for idx in 0..count {
                    let child = unsafe { CFArrayGetValueAtIndex(children.0, idx) };
                    if !child.is_null() {
                        collect_static_text_bounded(child, depth + 1, out, budget);
                    }
                }
            }
        }
    }

    fn read_parent_paragraph_text(el: AXUIElementRef) -> Option<String> {
        let parent = copy_ax_attr_raw(el, "AXParent")?;
        set_ax_timeout(parent.0);
        if is_secure_ax_element(parent.0) {
            return None;
        }
        let p_role = copy_ax_attr_string(parent.0, "AXRole").unwrap_or_default();
        if matches!(
            p_role.as_str(),
            "AXWebArea" | "AXWindow" | "AXApplication" | "AXScrollArea"
        ) {
            return None;
        }
        let mut para = String::new();
        let mut budget = AX_PARAGRAPH_NODE_BUDGET;
        collect_static_text_bounded(parent.0, 0, &mut para, &mut budget);
        (!para.trim().is_empty()).then_some(para)
    }

    fn read_paragraph_text_around_leaf(leaf: AXUIElementRef, selected_text: &str) -> Option<String> {
        set_ax_timeout(leaf);
        if is_secure_ax_element(leaf) {
            return None;
        }
        if let Some(leaf_val) = copy_ax_attr_string(leaf, "AXValue") {
            if let Some(sentence) = extract_context_sentence(&leaf_val, selected_text) {
                return Some(sentence);
            }
        }
        let para = read_parent_paragraph_text(leaf)?;
        extract_context_sentence(&para, selected_text)
    }

    fn read_ax_text_window_at_position(
        owner_pid: Option<i32>,
        cursor_logical: (f64, f64),
    ) -> Option<String> {
        let pid = owner_pid?;
        let app_el = CfGuard(unsafe { AXUIElementCreateApplication(pid) });
        if app_el.0.is_null() {
            return None;
        }
        set_ax_timeout(app_el.0);
        let mut hit_raw: AXUIElementRef = std::ptr::null();
        let err = unsafe {
            AXUIElementCopyElementAtPosition(
                app_el.0,
                cursor_logical.0 as f32,
                cursor_logical.1 as f32,
                &mut hit_raw,
            )
        };
        if err != K_AX_ERROR_SUCCESS || hit_raw.is_null() {
            return None;
        }
        let hit_el = CfGuard(hit_raw);
        set_ax_timeout(hit_el.0);
        if is_secure_ax_element(hit_el.0) {
            return None;
        }
        let role = copy_ax_attr_string(hit_el.0, "AXRole").unwrap_or_default();
        if role == "AXStaticText" {
            if let Some(val) = copy_ax_attr_string(hit_el.0, "AXValue") {
                if val.trim().len() >= 12 {
                    return Some(val);
                }
            }
            return read_parent_paragraph_text(hit_el.0);
        }
        let num_chars = copy_ax_attr_i64(hit_el.0, "AXNumberOfCharacters");
        if matches!(num_chars, Some(total) if total > 0 && total <= AX_MAX_SAFE_FULL_VALUE_CHARS) {
            return copy_ax_attr_string(hit_el.0, "AXValue");
        }
        None
    }

    fn ensure_manual_accessibility_once(pid: i32, app_el: AXUIElementRef) -> bool {
        static ENABLED_PIDS: OnceLock<Mutex<HashSet<i32>>> = OnceLock::new();
        let set = ENABLED_PIDS.get_or_init(|| Mutex::new(HashSet::new()));
        if set.lock().is_ok_and(|guard| guard.contains(&pid)) {
            return false;
        }
        let attr = create_cfstring("AXManualAccessibility");
        if attr.0.is_null() {
            return false;
        }
        let err = unsafe { AXUIElementSetAttributeValue(app_el, attr.0, K_CF_BOOLEAN_TRUE) };
        if err == K_AX_ERROR_SUCCESS {
            if let Ok(mut guard) = set.lock() {
                if guard.len() > 256 {
                    guard.clear();
                }
                guard.insert(pid);
            }
            true
        } else {
            false
        }
    }

    fn resolve_focused_element(owner_pid: Option<i32>) -> Option<CfGuard> {
        let system_wide = CfGuard(unsafe { AXUIElementCreateSystemWide() });
        if !system_wide.0.is_null() {
            set_ax_timeout(system_wide.0);
            if let Some(focused) = copy_ax_attr_raw(system_wide.0, "AXFocusedUIElement") {
                return Some(focused);
            }
        }
        let pid = owner_pid?;
        let app_el = CfGuard(unsafe { AXUIElementCreateApplication(pid) });
        if app_el.0.is_null() {
            return None;
        }
        set_ax_timeout(app_el.0);
        if let Some(focused) = copy_ax_attr_raw(app_el.0, "AXFocusedUIElement") {
            return Some(focused);
        }
        if ensure_manual_accessibility_once(pid, app_el.0) {
            std::thread::sleep(MANUAL_AX_SETTLE_DELAY);
            if let Some(focused) = copy_ax_attr_raw(app_el.0, "AXFocusedUIElement") {
                return Some(focused);
            }
        }
        None
    }

    fn read_context_via_selected_range(
        el: AXUIElementRef,
        num_chars: Option<i64>,
        selected_text: &str,
    ) -> Option<String> {
        let sel_range = copy_ax_attr_range(el, "AXSelectedTextRange")?;
        if sel_range.location < 0 || sel_range.location == CFIndex::MAX || sel_range.length <= 0 {
            return None;
        }
        let start = sel_range
            .location
            .saturating_sub(AX_CONTEXT_WINDOW_RADIUS)
            .max(0);
        let mut end = sel_range
            .location
            .saturating_add(sel_range.length)
            .saturating_add(AX_CONTEXT_WINDOW_RADIUS);
        if let Some(total) = num_chars {
            if total > 0 {
                end = end.min(total as CFIndex);
            }
        }
        if end <= start {
            return None;
        }
        let window_range = CFRange {
            location: start,
            length: end - start,
        };
        let window = copy_ax_string_for_range(el, window_range)?;
        extract_context_sentence(&window, selected_text)
    }

    fn read_context_via_text_marker_range(
        el: AXUIElementRef,
        selected_text: &str,
    ) -> Option<String> {
        let marker_range = copy_ax_attr_raw(el, "AXSelectedTextMarkerRange")?;
        let start_marker = copy_start_marker(marker_range.0)?;
        if let Some(leaf) = copy_ax_param_raw(el, "AXUIElementForTextMarker", start_marker.0) {
            if let Some(sentence) = read_paragraph_text_around_leaf(leaf.0, selected_text) {
                return Some(sentence);
            }
        }
        let line_range =
            copy_ax_param_raw(el, "AXLineTextMarkerRangeForTextMarker", start_marker.0)?;
        let line_str = copy_ax_param_string(el, "AXStringForTextMarkerRange", line_range.0)?;
        extract_context_sentence(&line_str, selected_text)
    }

    fn read_context_via_cursor_hit_test(
        owner_pid: Option<i32>,
        cursor_logical: Option<(f64, f64)>,
        selected_text: &str,
    ) -> Option<String> {
        let window = read_ax_text_window_at_position(owner_pid, cursor_logical?)?;
        extract_context_sentence(&window, selected_text)
    }

    fn read_context_via_bounded_ax_value(
        el: AXUIElementRef,
        role: Option<&str>,
        num_chars: Option<i64>,
        selected_text: &str,
    ) -> Option<String> {
        let allow_full_value = match (role, num_chars) {
            (Some("AXStaticText"), _) => true,
            (_, Some(total)) if total > 0 && total <= AX_MAX_SAFE_FULL_VALUE_CHARS => true,
            _ => false,
        };
        if !allow_full_value {
            return None;
        }
        let full_val = copy_ax_attr_string(el, "AXValue")?;
        extract_context_sentence(&full_val, selected_text)
    }

    fn read_ax_context_sentence(
        el: AXUIElementRef,
        role: Option<&str>,
        selected_text: &str,
        owner_pid: Option<i32>,
        cursor_logical: Option<(f64, f64)>,
    ) -> Option<String> {
        let num_chars = copy_ax_attr_i64(el, "AXNumberOfCharacters");
        read_context_via_selected_range(el, num_chars, selected_text)
            .or_else(|| read_context_via_text_marker_range(el, selected_text))
            .or_else(|| read_context_via_cursor_hit_test(owner_pid, cursor_logical, selected_text))
            .or_else(|| read_context_via_bounded_ax_value(el, role, num_chars, selected_text))
    }

    pub fn read_ax_selected_text() -> AxSelectionRead {
        read_ax_selected_text_with_hint(None, None)
    }

    fn read_ax_selected_text_with_hint(
        owner_pid: Option<i32>,
        cursor_logical: Option<(f64, f64)>,
    ) -> AxSelectionRead {
        if !is_accessibility_trusted() {
            return AxSelectionRead::Unavailable;
        }

        let Some(focused_el) = resolve_focused_element(owner_pid) else {
            return AxSelectionRead::Unavailable;
        };
        set_ax_timeout(focused_el.0);

        if is_secure_ax_element(focused_el.0) {
            return AxSelectionRead::ExplicitlyEmpty;
        }
        let role = copy_ax_attr_string(focused_el.0, "AXRole");

        let direct_selected = copy_ax_attr_string(focused_el.0, "AXSelectedText");
        let selected_text = match &direct_selected {
            Some(s) if !s.trim().is_empty() => Some(s.clone()),
            _ => copy_ax_attr_raw(focused_el.0, "AXSelectedTextMarkerRange").and_then(|mr| {
                if let Some(start) = copy_start_marker(mr.0) {
                    if let Some(leaf) =
                        copy_ax_param_raw(focused_el.0, "AXUIElementForTextMarker", start.0)
                    {
                        set_ax_timeout(leaf.0);
                        if is_secure_ax_element(leaf.0) {
                            return None;
                        }
                    }
                }
                copy_ax_param_string(focused_el.0, "AXStringForTextMarkerRange", mr.0)
                    .filter(|s| !s.trim().is_empty())
            }),
        };

        let Some(raw_text) = selected_text else {
            if let Some(role_name) = role.as_deref() {
                if is_non_selectable_ax_role(role_name.trim()) {
                    return AxSelectionRead::ExplicitlyEmpty;
                }
            }
            if direct_selected.as_deref().is_some_and(|s| s.trim().is_empty()) {
                return AxSelectionRead::ExplicitlyEmpty;
            }
            return AxSelectionRead::Unavailable;
        };

        let trimmed = raw_text.trim();
        if trimmed.is_empty() {
            AxSelectionRead::ExplicitlyEmpty
        } else {
            let context_sentence = read_ax_context_sentence(
                focused_el.0,
                role.as_deref(),
                trimmed,
                owner_pid,
                cursor_logical,
            );
            AxSelectionRead::Selected(AxCapturedSelection {
                text: trimmed.to_string(),
                context_sentence,
            })
        }
    }

    #[derive(Debug, Clone, Copy)]
    struct TapDispatch {
        outcome: GestureOutcome,
        event_logical: (f64, f64),
        down_logical: Option<(f64, f64)>,
    }

    struct TapCallbackContext {
        epoch: Instant,
        assistant: Arc<SelectionAssistantState>,
        has_active_press: AtomicBool,
        detector: Mutex<SelectionGestureDetector>,
        down_logical: Mutex<Option<(f64, f64)>>,
        tap_port: AtomicPtr<c_void>,
        tx: Sender<TapDispatch>,
    }

    unsafe extern "C" fn event_tap_callback(
        _proxy: CGEventTapProxy,
        event_type: CGEventType,
        event: CGEventRef,
        user_info: *mut c_void,
    ) -> CGEventRef {
        if user_info.is_null() {
            return event;
        }
        let ctx = unsafe { &*(user_info.cast::<TapCallbackContext>()) };

        if event_type == K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT
            || event_type == K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT
        {
            let tap = ctx.tap_port.load(Ordering::SeqCst);
            if !tap.is_null() {
                unsafe {
                    CGEventTapEnable(tap, true);
                }
            }
            return event;
        }

        if event.is_null() {
            return event;
        }

        if event_type == K_CG_EVENT_KEY_DOWN {
            let keycode =
                unsafe { CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_KEYCODE) };
            if keycode == MACOS_KEYCODE_ESCAPE {
                let _ = ctx.tx.send(TapDispatch {
                    outcome: GestureOutcome::DismissPill,
                    event_logical: (-1.0, -1.0),
                    down_logical: None,
                });
            }
            return event;
        }

        if (event_type == K_CG_EVENT_SCROLL_WHEEL || event_type == K_CG_EVENT_RIGHT_MOUSE_DOWN)
            && !ctx.assistant.has_pending_fast()
            && !ctx.has_active_press.load(Ordering::Acquire)
        {
            return event;
        }

        let loc = unsafe { CGEventGetLocation(event) };
        let point = Point {
            x: loc.x.round() as i32,
            y: loc.y.round() as i32,
        };
        let at_ms = ctx.epoch.elapsed().as_millis() as u64;

        let mut detector = ctx
            .detector
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut down_slot = ctx
            .down_logical
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        match event_type {
            K_CG_EVENT_LEFT_MOUSE_DOWN => {
                let clicks =
                    unsafe { CGEventGetIntegerValueField(event, K_CG_MOUSE_EVENT_CLICK_STATE) };
                *down_slot = Some((loc.x, loc.y));
                ctx.has_active_press.store(true, Ordering::Release);
                let _ = detector.handle_event(MouseGestureEvent::LeftMouseDown {
                    point,
                    at_ms,
                    click_count: clicks,
                });
            }
            K_CG_EVENT_LEFT_MOUSE_DRAGGED => {
                let _ = detector.handle_event(MouseGestureEvent::LeftMouseDragged { point });
            }
            K_CG_EVENT_LEFT_MOUSE_UP => {
                ctx.has_active_press.store(false, Ordering::Release);
                let clicks =
                    unsafe { CGEventGetIntegerValueField(event, K_CG_MOUSE_EVENT_CLICK_STATE) };
                let down_logical = down_slot.take();
                let outcome = detector.handle_event(MouseGestureEvent::LeftMouseUp {
                    point,
                    at_ms,
                    click_count: clicks,
                });
                if outcome != GestureOutcome::Ignore {
                    let _ = ctx.tx.send(TapDispatch {
                        outcome,
                        event_logical: (loc.x, loc.y),
                        down_logical,
                    });
                }
            }
            K_CG_EVENT_RIGHT_MOUSE_DOWN | K_CG_EVENT_SCROLL_WHEEL => {
                ctx.has_active_press.store(false, Ordering::Release);
                *down_slot = None;
                let outcome = detector.handle_event(MouseGestureEvent::OtherInteraction);
                if ctx.assistant.has_pending_fast() {
                    let _ = ctx.tx.send(TapDispatch {
                        outcome,
                        event_logical: (loc.x, loc.y),
                        down_logical: None,
                    });
                }
            }
            _ => {}
        }

        event
    }

    fn point_in_visible_window(win: &WebviewWindow, logical: (f64, f64)) -> bool {
        if !win.is_visible().unwrap_or(false) {
            return false;
        }
        let (Ok(pos), Ok(size)) = (win.outer_position(), win.outer_size()) else {
            return false;
        };
        let scale = win.scale_factor().unwrap_or(1.0);
        let phys_point = Point {
            x: (logical.0 * scale).round() as i32,
            y: (logical.1 * scale).round() as i32,
        };
        let rect = Rect {
            x: pos.x,
            y: pos.y,
            width: size.width as i32,
            height: size.height as i32,
        };
        rect.contains(phys_point)
    }

    fn is_in_own_visible_windows(
        app: &AppHandle,
        event_logical: (f64, f64),
        down_logical: Option<(f64, f64)>,
    ) -> bool {
        for label in ["main", SELECTION_PILL_WINDOW_LABEL, WORD_POPOVER_WINDOW_LABEL] {
            if let Some(win) = app.get_webview_window(label) {
                if point_in_visible_window(&win, event_logical) {
                    return true;
                }
                if let Some(down) = down_logical {
                    if point_in_visible_window(&win, down) {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn resolve_physical_cursor(win: &WebviewWindow, logical: (f64, f64)) -> Point {
        if let Ok(monitors) = win.available_monitors() {
            for monitor in &monitors {
                let scale = monitor.scale_factor();
                let candidate = Point {
                    x: (logical.0 * scale).round() as i32,
                    y: (logical.1 * scale).round() as i32,
                };
                let rect = Rect {
                    x: monitor.position().x,
                    y: monitor.position().y,
                    width: monitor.size().width as i32,
                    height: monitor.size().height as i32,
                };
                if rect.contains(candidate) {
                    return candidate;
                }
            }
        }
        let scale = win.scale_factor().unwrap_or(1.0);
        Point {
            x: (logical.0 * scale).round() as i32,
            y: (logical.1 * scale).round() as i32,
        }
    }

    fn arm_auto_dismiss_timer(
        app: AppHandle,
        assistant: Arc<SelectionAssistantState>,
        generation: u64,
    ) {
        std::thread::spawn(move || {
            std::thread::sleep(PILL_AUTO_DISMISS_DURATION);
            if assistant.expire_generation(generation) {
                let app_hide = app.clone();
                let _ = app.run_on_main_thread(move || {
                    if let Some(pill) = app_hide.get_webview_window(SELECTION_PILL_WINDOW_LABEL) {
                        let _ = pill.hide();
                    }
                });
            }
        });
    }

    enum ResolvedCandidateKind {
        Text {
            text: String,
            context_sentence: Option<String>,
            source_app: Option<String>,
        },
        Deferred {
            source_pid: Option<i32>,
            source_app: Option<String>,
            context_window: Option<String>,
        },
    }

    fn handle_worker_dispatch(
        app: &AppHandle,
        assistant: &Arc<SelectionAssistantState>,
        dispatch: TapDispatch,
    ) {
        if assistant.is_exiting() {
            return;
        }

        match dispatch.outcome {
            GestureOutcome::Ignore => {}
            GestureOutcome::DismissPill => {
                let app_main = app.clone();
                let assistant_main = Arc::clone(assistant);
                let _ = app.run_on_main_thread(move || {
                    if is_in_own_visible_windows(
                        &app_main,
                        dispatch.event_logical,
                        dispatch.down_logical,
                    ) {
                        return;
                    }
                    hide_word_popover(&app_main);
                    if !assistant_main.has_pending() {
                        return;
                    }
                    if assistant_main.clear_pending() {
                        if let Some(pill) = app_main.get_webview_window(SELECTION_PILL_WINDOW_LABEL)
                        {
                            let _ = pill.hide();
                        }
                    }
                });
            }
            GestureOutcome::Candidate { .. } => {
                if !assistant.is_popup_enabled() {
                    return;
                }

                std::thread::sleep(SELECTION_SETTLE_DELAY);
                if !assistant.is_popup_enabled() || assistant.is_exiting() {
                    return;
                }

                let owner = inspect_topmost_window_owner();
                let self_pid = std::process::id() as i32;
                if owner.pid == Some(self_pid) {
                    return;
                }

                let source_app = owner.owner_name.clone();
                let bundle_id = owner.pid.and_then(bundle_id_for_pid);
                if assistant.is_app_blacklisted(source_app.as_deref(), bundle_id.as_deref()) {
                    return;
                }
                let candidate_kind =
                    match read_ax_selected_text_with_hint(owner.pid, Some(dispatch.event_logical)) {
                        AxSelectionRead::ExplicitlyEmpty => return,
                        AxSelectionRead::Selected(captured) => {
                            if !is_analyzable_selection(&captured.text) {
                                return;
                            }
                            ResolvedCandidateKind::Text {
                                text: captured.text,
                                context_sentence: captured.context_sentence,
                                source_app,
                            }
                        }
                        AxSelectionRead::Unavailable => {
                            if let Some(name) = owner.owner_name.as_deref() {
                                if is_non_text_window_owner(name.trim()) {
                                    return;
                                }
                            }
                            let context_window =
                                read_ax_text_window_at_position(owner.pid, dispatch.event_logical);
                            ResolvedCandidateKind::Deferred {
                                source_pid: owner.pid,
                                source_app,
                                context_window,
                            }
                        }
                    };

                let app_main = app.clone();
                let assistant_main = Arc::clone(assistant);
                let _ = app.run_on_main_thread(move || {
                    if !assistant_main.is_popup_enabled() || assistant_main.is_exiting() {
                        return;
                    }
                    if is_in_own_visible_windows(
                        &app_main,
                        dispatch.event_logical,
                        dispatch.down_logical,
                    ) {
                        return;
                    }
                    let Some(pill) = app_main.get_webview_window(SELECTION_PILL_WINDOW_LABEL)
                    else {
                        return;
                    };

                    let cursor = resolve_physical_cursor(&pill, dispatch.event_logical);
                    let (pending, preview_text) = match candidate_kind {
                        ResolvedCandidateKind::Text {
                            text,
                            context_sentence,
                            source_app,
                        } => (
                            PendingSelection::Resolved {
                                text: text.clone(),
                                context_sentence,
                                source_app,
                                cursor,
                            },
                            Some(text),
                        ),
                        ResolvedCandidateKind::Deferred {
                            source_pid,
                            source_app,
                            context_window,
                        } => (
                            PendingSelection::DeferredCopy {
                                cursor,
                                source_pid,
                                source_app,
                                context_window,
                            },
                            None,
                        ),
                    };

                    let recommended_mode = recommend_selection_mode(preview_text.as_deref());
                    let generation = assistant_main.record_pending(pending);
                    let payload = SelectionCandidatePayload {
                        preview_text,
                        recommended_mode,
                        cursor,
                    };
                    let _ = app_main.emit(SELECTION_CANDIDATE_EVENT, &payload);

                    if let Err(err) =
                        show_pill_window_near_cursor(&pill, cursor, DEFAULT_WINDOW_MARGIN)
                    {
                        eprintln!("selection pill placement failed: {err}");
                        return;
                    }

                    arm_auto_dismiss_timer(app_main, assistant_main, generation);
                });
            }
        }
    }

    pub fn start_selection_monitor(app: AppHandle, assistant: Arc<SelectionAssistantState>) {
        let (tx, rx) = mpsc::channel::<TapDispatch>();

        let worker_app = app;
        let worker_assistant = Arc::clone(&assistant);
        std::thread::Builder::new()
            .name("ga-selection-worker".into())
            .spawn(move || {
                while let Ok(dispatch) = rx.recv() {
                    if worker_assistant.is_exiting() {
                        break;
                    }
                    handle_worker_dispatch(&worker_app, &worker_assistant, dispatch);
                }
            })
            .expect("spawn selection worker thread");

        std::thread::Builder::new()
            .name("ga-selection-event-tap".into())
            .spawn(move || {
                let ctx = Box::new(TapCallbackContext {
                    epoch: Instant::now(),
                    assistant: Arc::clone(&assistant),
                    has_active_press: AtomicBool::new(false),
                    detector: Mutex::new(SelectionGestureDetector::new()),
                    down_logical: Mutex::new(None),
                    tap_port: AtomicPtr::new(std::ptr::null_mut()),
                    tx,
                });
                let ctx_ptr = Box::into_raw(ctx);

                let event_mask: CGEventMask = (1u64 << K_CG_EVENT_LEFT_MOUSE_DOWN)
                    | (1u64 << K_CG_EVENT_LEFT_MOUSE_UP)
                    | (1u64 << K_CG_EVENT_RIGHT_MOUSE_DOWN)
                    | (1u64 << K_CG_EVENT_LEFT_MOUSE_DRAGGED)
                    | (1u64 << K_CG_EVENT_KEY_DOWN)
                    | (1u64 << K_CG_EVENT_SCROLL_WHEEL);

                loop {
                    if assistant.is_exiting() {
                        unsafe {
                            drop(Box::from_raw(ctx_ptr));
                        }
                        return;
                    }

                    let tap = unsafe {
                        CGEventTapCreate(
                            K_CG_SESSION_EVENT_TAP,
                            K_CG_HEAD_INSERT_EVENT_TAP,
                            K_CG_EVENT_TAP_OPTION_LISTEN_ONLY,
                            event_mask,
                            event_tap_callback,
                            ctx_ptr.cast::<c_void>(),
                        )
                    };

                    if tap.is_null() {
                        std::thread::sleep(TAP_RETRY_INTERVAL);
                        continue;
                    }

                    unsafe {
                        (*ctx_ptr).tap_port.store(tap, Ordering::SeqCst);
                    }
                    let _tap_guard = CfGuard(tap.cast_const());

                    let source =
                        unsafe { CFMachPortCreateRunLoopSource(std::ptr::null(), tap, 0) };
                    if source.is_null() {
                        unsafe {
                            (*ctx_ptr)
                                .tap_port
                                .store(std::ptr::null_mut(), Ordering::SeqCst);
                        }
                        std::thread::sleep(TAP_RETRY_INTERVAL);
                        continue;
                    }
                    let _source_guard = CfGuard(source.cast_const());

                    unsafe {
                        let rl = CFRunLoopGetCurrent();
                        CFRunLoopAddSource(rl, source, K_CF_RUN_LOOP_COMMON_MODES);
                        CGEventTapEnable(tap, true);
                        CFRunLoopRun();
                        (*ctx_ptr)
                            .tap_port
                            .store(std::ptr::null_mut(), Ordering::SeqCst);
                    }

                    if assistant.is_exiting() {
                        unsafe {
                            drop(Box::from_raw(ctx_ptr));
                        }
                        return;
                    }
                    std::thread::sleep(TAP_RETRY_INTERVAL);
                }
            })
            .expect("spawn selection event tap thread");
    }
}

#[cfg(target_os = "macos")]
pub use macos::{is_accessibility_trusted, read_ax_selected_text, start_selection_monitor};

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
pub fn read_ax_selected_text() -> AxSelectionRead {
    AxSelectionRead::Unavailable
}

#[cfg(not(target_os = "macos"))]
pub fn start_selection_monitor(_app: AppHandle, _assistant: std::sync::Arc<SelectionAssistantState>) {}

#[cfg(test)]
mod tests {
    use super::*;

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
}
