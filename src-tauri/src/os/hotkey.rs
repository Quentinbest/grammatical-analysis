use std::fmt;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::os::clipboard::{capture_selected_text, ClipboardError, ClipboardPort};
use crate::os::floating_window::{
    show_floating_window_near_cursor, Point, DEFAULT_WINDOW_MARGIN,
};
use crate::os::lookup_popover::{show_word_popover_near_cursor, WORD_POPOVER_WINDOW_LABEL};
use crate::os::selection_monitor::{
    recommend_selection_mode, SelectionMode, WordLookupTriggerPayload, WORD_LOOKUP_TRIGGER_EVENT,
};

pub const DEFAULT_HOTKEY: &str = "Alt+E";
pub const SECONDARY_HOTKEY: &str = "CommandOrControl+Shift+E";
pub const SELECTION_CAPTURED_EVENT: &str = "selection://captured";
pub const SELECTION_ERROR_EVENT: &str = "selection://error";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Modifier {
    Control,
    Alt,
    Shift,
    Super,
}

impl fmt::Display for Modifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Control => f.write_str("Ctrl"),
            Self::Alt => f.write_str("Alt"),
            Self::Shift => f.write_str("Shift"),
            Self::Super => f.write_str("Super"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyError {
    Empty,
    EmptyToken,
    DuplicateModifier(Modifier),
    MissingModifier,
    MissingKey,
    MultipleKeys { first: String, second: String },
    InvalidKey(String),
    RegistrationFailed(String),
    CaptureFailed(ClipboardError),
    EmitFailed(String),
}

impl fmt::Display for HotkeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("hotkey string cannot be empty"),
            Self::EmptyToken => f.write_str("hotkey contains an empty '+' segment"),
            Self::DuplicateModifier(m) => write!(f, "duplicate modifier '{m}' in hotkey"),
            Self::MissingModifier => {
                f.write_str("global hotkey must include at least one modifier")
            }
            Self::MissingKey => f.write_str("hotkey must include a non-modifier trigger key"),
            Self::MultipleKeys { first, second } => {
                write!(f, "hotkey cannot specify multiple keys ('{first}' and '{second}')")
            }
            Self::InvalidKey(k) => write!(f, "unsupported hotkey key '{k}'"),
            Self::RegistrationFailed(msg) => write!(f, "failed to register global hotkey: {msg}"),
            Self::CaptureFailed(err) => write!(f, "hotkey selection capture failed: {err}"),
            Self::EmitFailed(msg) => write!(f, "failed to emit {SELECTION_CAPTURED_EVENT}: {msg}"),
        }
    }
}

impl std::error::Error for HotkeyError {}

/// Parsed and validated global hotkey specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeySpec {
    pub modifiers: Vec<Modifier>,
    pub key: String,
}

impl Default for HotkeySpec {
    fn default() -> Self {
        Self::parse(DEFAULT_HOTKEY).expect("DEFAULT_HOTKEY must be valid")
    }
}

impl fmt::Display for HotkeySpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for modifier in &self.modifiers {
            write!(f, "{modifier}+")?;
        }
        f.write_str(&self.key)
    }
}

impl HotkeySpec {
    pub fn parse(raw: &str) -> Result<Self, HotkeyError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(HotkeyError::Empty);
        }

        let mut modifiers = Vec::new();
        let mut key: Option<String> = None;

        for segment in trimmed.split('+') {
            let token = segment.trim();
            if token.is_empty() {
                return Err(HotkeyError::EmptyToken);
            }

            if let Some(modifier) = parse_modifier(token) {
                if modifiers.contains(&modifier) {
                    return Err(HotkeyError::DuplicateModifier(modifier));
                }
                modifiers.push(modifier);
            } else {
                let normalized = normalize_key(token)?;
                if let Some(first) = key {
                    return Err(HotkeyError::MultipleKeys {
                        first,
                        second: normalized,
                    });
                }
                key = Some(normalized);
            }
        }

        if modifiers.is_empty() {
            return Err(HotkeyError::MissingModifier);
        }
        let key = key.ok_or(HotkeyError::MissingKey)?;

        modifiers.sort();
        Ok(Self { modifiers, key })
    }
}

fn parse_modifier(token: &str) -> Option<Modifier> {
    match token.to_ascii_lowercase().as_str() {
        "alt" | "option" | "opt" => Some(Modifier::Alt),
        "ctrl" | "control" => Some(Modifier::Control),
        "shift" => Some(Modifier::Shift),
        "super" | "cmd" | "command" | "meta" | "win" | "cmdorctrl" | "commandorcontrol" => {
            Some(Modifier::Super)
        }
        _ => None,
    }
}

fn normalize_key(token: &str) -> Result<String, HotkeyError> {
    let upper = token.to_ascii_uppercase();
    if upper.len() == 1 && upper.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Ok(upper);
    }

    if let Some(rest) = upper.strip_prefix("KEY") {
        if rest.len() == 1 && rest.chars().all(|c| c.is_ascii_alphabetic()) {
            return Ok(rest.to_string());
        }
    }

    if let Some(rest) = upper.strip_prefix("DIGIT") {
        if rest.len() == 1 && rest.chars().all(|c| c.is_ascii_digit()) {
            return Ok(rest.to_string());
        }
    }

    if let Some(rest) = upper.strip_prefix('F') {
        if !rest.starts_with('0') {
            if let Ok(num) = rest.parse::<u8>() {
                if (1..=24).contains(&num) {
                    return Ok(upper);
                }
            }
        }
    }

    match upper.as_str() {
        "SPACE" => Ok("Space".to_string()),
        "TAB" => Ok("Tab".to_string()),
        "ENTER" | "RETURN" => Ok("Enter".to_string()),
        "ESC" | "ESCAPE" => Ok("Escape".to_string()),
        _ => Err(HotkeyError::InvalidKey(token.to_string())),
    }
}

/// Event payload emitted on `selection://captured` when the global hotkey fires.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionCapturedPayload {
    pub text: String,
    pub cursor: Point,
    pub hotkey: String,
    pub latency_ms: u64,
}

/// Port for platform global shortcut registration backends.
pub trait HotkeyRegistrar {
    fn register(&self, spec: &HotkeySpec) -> Result<(), HotkeyError>;
    fn unregister(&self, spec: &HotkeySpec) -> Result<(), HotkeyError>;
}

/// Active global hotkey registration handle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyRegistration {
    spec: HotkeySpec,
}

impl HotkeyRegistration {
    pub fn spec(&self) -> &HotkeySpec {
        &self.spec
    }
}

/// Validates `shortcut` and registers it via `registrar`.
pub fn register_global_hotkey<R: HotkeyRegistrar>(
    registrar: &R,
    shortcut: &str,
) -> Result<HotkeyRegistration, HotkeyError> {
    let spec = HotkeySpec::parse(shortcut)?;
    registrar.register(&spec)?;
    Ok(HotkeyRegistration { spec })
}

/// Event payload emitted on `selection://error` when global hotkey capture fails.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionErrorPayload {
    pub code: String,
    pub message: String,
    pub hotkey: String,
}

/// Emits `selection://captured` to all Tauri webview listeners.
pub fn emit_selection_captured<R: Runtime>(
    app: &AppHandle<R>,
    payload: &SelectionCapturedPayload,
) -> Result<(), HotkeyError> {
    app.emit(SELECTION_CAPTURED_EVENT, payload)
        .map_err(|e| HotkeyError::EmitFailed(e.to_string()))
}

pub fn emit_selection_error<R: Runtime>(
    app: &AppHandle<R>,
    payload: &SelectionErrorPayload,
) -> Result<(), HotkeyError> {
    app.emit(SELECTION_ERROR_EVENT, payload)
        .map_err(|e| HotkeyError::EmitFailed(e.to_string()))
}

pub fn build_selection_error_payload(err: &HotkeyError, hotkey: &str) -> SelectionErrorPayload {
    let (code, message) = match err {
        HotkeyError::CaptureFailed(ClipboardError::AccessibilityDenied) => (
            "accessibility-denied",
            "无法模拟复制选中文本（macOS 辅助功能权限未授权）。请在「系统设置 → 隐私与安全性 → 辅助功能」中允许本应用或终端，或直接使用 Cmd+Shift+E / 粘贴分析。".to_string(),
        ),
        HotkeyError::CaptureFailed(ClipboardError::SimulateCopyFailed(detail)) => {
            let lower = detail.to_ascii_lowercase();
            if lower.contains("1002")
                || lower.contains("not allowed to send keystrokes")
                || lower.contains("assistive")
                || lower.contains("accessibility")
                || lower.contains("system events")
            {
                (
                    "accessibility-denied",
                    format!(
                        "无法模拟复制选中文本（macOS 辅助功能权限未授权）。请在「系统设置 → 隐私与安全性 → 辅助功能」中允许本应用或终端，或直接使用 Cmd+Shift+E / 粘贴分析。({detail})"
                    ),
                )
            } else {
                (
                    "simulate-copy-failed",
                    format!(
                        "无法自动复制选中文本（Simulate copy failed: {detail}）。可手动复制后点击「分析当前剪贴板」或直接粘贴输入。"
                    ),
                )
            }
        }
        HotkeyError::CaptureFailed(ClipboardError::CaptureTimeout { .. })
        | HotkeyError::CaptureFailed(ClipboardError::EmptySelection) => (
            "empty-selection",
            "未捕获到选中文本（No selected text captured）。请确认已选中英文句子并授予「系统设置 → 隐私与安全性 → 辅助功能」权限，或改用 Cmd+Shift+E / 点击「分析当前剪贴板」。".to_string(),
        ),
        other => (
            "capture-failed",
            format!("快捷键取词失败（Hotkey capture failed: {other}）。可点击「分析当前剪贴板」或直接粘贴句子。"),
        ),
    };

    SelectionErrorPayload {
        code: code.to_string(),
        message,
        hotkey: hotkey.to_string(),
    }
}

/// Classification result for text captured via hotkey or OCR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutedCapture {
    pub mode: SelectionMode,
    pub text: String,
}

const OUTER_WORD_PUNCT: &[char] = &[
    '.', ',', ';', ':', '!', '?', '"', '\'', '(', ')', '[', ']', '{', '}', '\u{201C}', '\u{201D}',
    '\u{2018}', '\u{2019}',
];

/// Routes captured text to `Word` or `Grammar`.
///
/// Reuses `recommend_selection_mode` and additionally strips accidental outer
/// punctuation from single-word OCR/selection captures (for example `"sanctioned."`
/// or `"\"ephemeral\","`) so isolated words still open the word popover.
pub fn classify_captured_text(raw: &str) -> RoutedCapture {
    let trimmed = raw.trim();
    if !trimmed.contains('\n') {
        let word_tokens: Vec<&str> = trimmed.split_whitespace().collect();
        if word_tokens.len() == 1 {
            let cleaned = trimmed.trim_matches(OUTER_WORD_PUNCT);
            let ascii_letters = cleaned.chars().filter(|c| c.is_ascii_alphabetic()).count();
            if ascii_letters >= 2 && recommend_selection_mode(Some(cleaned)) == SelectionMode::Word
            {
                return RoutedCapture {
                    mode: SelectionMode::Word,
                    text: cleaned.to_string(),
                };
            }
        } else if (2..=3).contains(&word_tokens.len()) {
            let cleaned = trimmed.trim_matches(&[
                ',', ':', '"', '\'', '(', ')', '[', ']', '{', '}', '\u{201C}', '\u{201D}',
                '\u{2018}', '\u{2019}',
            ][..]);
            if recommend_selection_mode(Some(cleaned)) == SelectionMode::Word {
                return RoutedCapture {
                    mode: SelectionMode::Word,
                    text: cleaned.to_string(),
                };
            }
        }
    }

    if recommend_selection_mode(Some(trimmed)) == SelectionMode::Word {
        return RoutedCapture {
            mode: SelectionMode::Word,
            text: trimmed.to_string(),
        };
    }

    RoutedCapture {
        mode: SelectionMode::Grammar,
        text: trimmed.to_string(),
    }
}

/// Emits the appropriate word-lookup or grammar-analysis event for captured text
/// and shows either the lightweight `word-popover` or the main floating window.
#[allow(clippy::too_many_arguments)]
pub fn dispatch_captured_text<R: Runtime>(
    app: &AppHandle<R>,
    raw_text: String,
    cursor: Point,
    hotkey: String,
    latency_ms: u64,
    trigger_started: Instant,
    source_app: Option<String>,
    keep_pinned_popover: bool,
) -> Result<SelectionMode, HotkeyError> {
    let routed = classify_captured_text(&raw_text);
    match routed.mode {
        SelectionMode::Word => {
            let payload = WordLookupTriggerPayload {
                word: routed.text,
                context_sentence: None,
                source_app,
                cursor,
                latency_ms,
            };
            let target_label = if app.get_webview_window(WORD_POPOVER_WINDOW_LABEL).is_some() {
                WORD_POPOVER_WINDOW_LABEL
            } else {
                "main"
            };
            app.emit_to(target_label, WORD_LOOKUP_TRIGGER_EVENT, &payload)
                .map_err(|err| HotkeyError::EmitFailed(err.to_string()))?;

            let ui_app = app.clone();
            let _ = app.run_on_main_thread(move || {
                if let Some(popover) = ui_app.get_webview_window(WORD_POPOVER_WINDOW_LABEL) {
                    let live_cursor = ui_app
                        .get_webview_window("main")
                        .and_then(|w| w.cursor_position().ok())
                        .map(|pos| Point {
                            x: pos.x.round() as i32,
                            y: pos.y.round() as i32,
                        })
                        .unwrap_or(cursor);
                    let stay_pinned =
                        keep_pinned_popover && popover.is_visible().unwrap_or(false);
                    if !stay_pinned {
                        if let Err(err) = show_word_popover_near_cursor(
                            &popover,
                            live_cursor,
                            DEFAULT_WINDOW_MARGIN,
                        ) {
                            tracing::warn!(error = %err, "word popover placement failed");
                        }
                    }
                } else if let Some(win) = ui_app.get_webview_window("main") {
                    let _ = show_floating_window_near_cursor(
                        &win,
                        cursor,
                        DEFAULT_WINDOW_MARGIN,
                        trigger_started,
                    );
                }
            });
            Ok(SelectionMode::Word)
        }
        SelectionMode::Grammar => {
            let payload = SelectionCapturedPayload {
                text: routed.text,
                cursor,
                hotkey,
                latency_ms,
            };
            emit_selection_captured(app, &payload)?;

            let ui_app = app.clone();
            let _ = app.run_on_main_thread(move || {
                if let Some(win) = ui_app.get_webview_window("main") {
                    let live_cursor = win
                        .cursor_position()
                        .ok()
                        .map(|pos| Point {
                            x: pos.x.round() as i32,
                            y: pos.y.round() as i32,
                        })
                        .unwrap_or(cursor);
                    if let Err(err) = show_floating_window_near_cursor(
                        &win,
                        live_cursor,
                        DEFAULT_WINDOW_MARGIN,
                        trigger_started,
                    ) {
                        tracing::warn!(error = %err, "floating window placement failed");
                    }
                }
            });
            Ok(SelectionMode::Grammar)
        }
    }
}

/// Captures selected text via the clipboard port with restore protection and
/// routes single words / short phrases to `word-popover` or sentences to `main`.
pub fn trigger_hotkey_capture<R: Runtime, P: ClipboardPort + ?Sized>(
    app: &AppHandle<R>,
    clipboard: &P,
    spec: &HotkeySpec,
    cursor: Point,
    poll_timeout_ms: u64,
    trigger_started: Instant,
    source_app: Option<String>,
    keep_pinned_popover: bool,
) -> Result<SelectionMode, HotkeyError> {
    let started = Instant::now();
    let text = capture_selected_text(clipboard, None, poll_timeout_ms)
        .map_err(HotkeyError::CaptureFailed)?;

    dispatch_captured_text(
        app,
        text,
        cursor,
        spec.to_string(),
        started.elapsed().as_millis() as u64,
        trigger_started,
        source_app,
        keep_pinned_popover,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct FakeRegistrar {
        registered: Mutex<Vec<HotkeySpec>>,
    }

    impl FakeRegistrar {
        fn new() -> Self {
            Self {
                registered: Mutex::new(Vec::new()),
            }
        }
    }

    impl HotkeyRegistrar for FakeRegistrar {
        fn register(&self, spec: &HotkeySpec) -> Result<(), HotkeyError> {
            self.registered.lock().unwrap().push(spec.clone());
            Ok(())
        }

        fn unregister(&self, spec: &HotkeySpec) -> Result<(), HotkeyError> {
            self.registered.lock().unwrap().retain(|s| s != spec);
            Ok(())
        }
    }

    #[test]
    fn parses_default_hotkey_alt_e() {
        let spec = HotkeySpec::default();
        assert_eq!(spec.modifiers, vec![Modifier::Alt]);
        assert_eq!(spec.key, "E");
        assert_eq!(spec.to_string(), "Alt+E");
    }

    #[test]
    fn normalizes_aliases_and_modifier_order() {
        let spec = HotkeySpec::parse(" shift + option + ctrl + g ").expect("valid hotkey");
        assert_eq!(
            spec.modifiers,
            vec![Modifier::Control, Modifier::Alt, Modifier::Shift]
        );
        assert_eq!(spec.key, "G");
        assert_eq!(spec.to_string(), "Ctrl+Alt+Shift+G");

        let fn_key = HotkeySpec::parse("Cmd+F12").expect("valid function key hotkey");
        assert_eq!(fn_key.modifiers, vec![Modifier::Super]);
        assert_eq!(fn_key.key, "F12");
        assert_eq!(fn_key.to_string(), "Super+F12");
    }

    #[test]
    fn rejects_invalid_hotkey_strings() {
        assert_eq!(HotkeySpec::parse(""), Err(HotkeyError::Empty));
        assert_eq!(HotkeySpec::parse("   "), Err(HotkeyError::Empty));
        assert_eq!(HotkeySpec::parse("Alt+"), Err(HotkeyError::EmptyToken));
        assert_eq!(HotkeySpec::parse("+E"), Err(HotkeyError::EmptyToken));
        assert_eq!(
            HotkeySpec::parse("Alt+Option+E"),
            Err(HotkeyError::DuplicateModifier(Modifier::Alt))
        );
        assert_eq!(HotkeySpec::parse("E"), Err(HotkeyError::MissingModifier));
        assert_eq!(
            HotkeySpec::parse("Ctrl+Shift"),
            Err(HotkeyError::MissingKey)
        );
        assert_eq!(
            HotkeySpec::parse("Alt+E+F"),
            Err(HotkeyError::MultipleKeys {
                first: "E".to_string(),
                second: "F".to_string(),
            })
        );
        assert_eq!(
            HotkeySpec::parse("Alt+Banana"),
            Err(HotkeyError::InvalidKey("Banana".to_string()))
        );
        assert_eq!(
            HotkeySpec::parse("Alt+F25"),
            Err(HotkeyError::InvalidKey("F25".to_string()))
        );
    }

    #[test]
    fn registers_validated_hotkey_through_registrar() {
        let registrar = FakeRegistrar::new();
        let reg = register_global_hotkey(&registrar, "Option+E").expect("registration succeeds");
        assert_eq!(reg.spec().to_string(), "Alt+E");
        assert_eq!(registrar.registered.lock().unwrap().len(), 1);
    }

    #[test]
    fn rejects_leading_zero_function_keys_and_accepts_f1_to_f24() {
        assert_eq!(
            HotkeySpec::parse("Alt+F01"),
            Err(HotkeyError::InvalidKey("F01".to_string()))
        );
        assert_eq!(
            HotkeySpec::parse("Alt+F00"),
            Err(HotkeyError::InvalidKey("F00".to_string()))
        );
        assert_eq!(
            HotkeySpec::parse("Alt+f09"),
            Err(HotkeyError::InvalidKey("f09".to_string()))
        );

        for n in 1..=24 {
            let raw = format!("Alt+F{n}");
            let spec = HotkeySpec::parse(&raw)
                .unwrap_or_else(|e| panic!("expected {raw} to parse, got {e}"));
            assert_eq!(spec.modifiers, vec![Modifier::Alt]);
            assert_eq!(spec.key, format!("F{n}"));
            assert_eq!(spec.to_string(), raw);
        }
    }

    #[test]
    fn parses_secondary_hotkey_and_formats_capture_errors() {
        let secondary = HotkeySpec::parse(SECONDARY_HOTKEY).expect("SECONDARY_HOTKEY must parse");
        assert_eq!(secondary.modifiers, vec![Modifier::Shift, Modifier::Super]);
        assert_eq!(secondary.key, "E");

        let from_plugin_secondary = HotkeySpec::parse("shift+super+KeyE")
            .expect("keyboard_types KeyE format must parse");
        assert_eq!(from_plugin_secondary.to_string(), "Shift+Super+E");

        let from_plugin_primary =
            HotkeySpec::parse("alt+KeyE").expect("keyboard_types alt+KeyE format must parse");
        assert_eq!(from_plugin_primary.to_string(), "Alt+E");

        let from_plugin_digit =
            HotkeySpec::parse("ctrl+Digit1").expect("keyboard_types Digit1 format must parse");
        assert_eq!(from_plugin_digit.to_string(), "Ctrl+1");

        let direct_denied = build_selection_error_payload(
            &HotkeyError::CaptureFailed(ClipboardError::AccessibilityDenied),
            "Alt+E",
        );
        assert_eq!(direct_denied.code, "accessibility-denied");
        assert!(direct_denied.message.contains("辅助功能"));
        assert_eq!(direct_denied.hotkey, "Alt+E");

        let denied = build_selection_error_payload(
            &HotkeyError::CaptureFailed(ClipboardError::SimulateCopyFailed(
                "osascript is not allowed to send keystrokes (1002)".into(),
            )),
            "Alt+E",
        );
        assert_eq!(denied.code, "accessibility-denied");
        assert!(denied.message.contains("辅助功能"));
        assert_eq!(denied.hotkey, "Alt+E");

        let empty = build_selection_error_payload(
            &HotkeyError::CaptureFailed(ClipboardError::EmptySelection),
            "Shift+Super+E",
        );
        assert_eq!(empty.code, "empty-selection");
        assert!(empty.message.contains("Cmd+Shift+E"));
    }

    #[test]
    fn classify_captured_text_routes_words_phrases_and_ocr_punctuation_to_word_mode() {
        let single = classify_captured_text("ephemeral");
        assert_eq!(single.mode, SelectionMode::Word);
        assert_eq!(single.text, "ephemeral");

        let ocr_period = classify_captured_text("  sanctioned. ");
        assert_eq!(ocr_period.mode, SelectionMode::Word);
        assert_eq!(ocr_period.text, "sanctioned");

        let ocr_quoted = classify_captured_text("\u{201C}ubiquitous,\u{201D}");
        assert_eq!(ocr_quoted.mode, SelectionMode::Word);
        assert_eq!(ocr_quoted.text, "ubiquitous");

        let phrase = classify_captured_text("bite the bullet,");
        assert_eq!(phrase.mode, SelectionMode::Word);
        assert_eq!(phrase.text, "bite the bullet");

        let sentence = classify_captured_text("We sat on the river bank.");
        assert_eq!(sentence.mode, SelectionMode::Grammar);
        assert_eq!(sentence.text, "We sat on the river bank.");

        let multi_line = classify_captured_text("hello\nworld");
        assert_eq!(multi_line.mode, SelectionMode::Grammar);
    }
}
