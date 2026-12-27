use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime, Url};

use crate::commands::AppState;
use crate::llm::prompt_guard::strip_control_and_bidi;
use crate::os::floating_window::{Point, DEFAULT_WINDOW_MARGIN};
use crate::os::hotkey::{SelectionCapturedPayload, SELECTION_CAPTURED_EVENT};
use crate::os::lookup_popover::{show_word_popover_near_cursor, WORD_POPOVER_WINDOW_LABEL};
use crate::os::selection_monitor::{
    SelectionAssistantState, WordLookupTriggerPayload, WORD_LOOKUP_TRIGGER_EVENT,
};
use crate::os::tray::show_and_focus_main;

pub const DEEP_LINK_SCHEME: &str = "grammatical-analysis";
pub const DEEP_LINK_HOTKEY_LABEL: &str = "DeepLink";
pub const MAX_RAW_URL_BYTES: usize = 32_768;
pub const MAX_DEEP_LINK_ANALYZE_CHARS: usize = 4_000;
pub const MAX_DEEP_LINK_LOOKUP_CHARS: usize = 128;
pub const MAX_DEEP_LINK_CONTEXT_CHARS: usize = 2_000;
pub const MAX_DEEP_LINK_APP_CHARS: usize = 64;
pub const MAX_PENDING_DEEP_LINKS: usize = 8;
pub const DEEP_LINK_DEDUP_WINDOW: Duration = Duration::from_millis(1_500);
pub const DEEP_LINK_RATE_WINDOW: Duration = Duration::from_secs(10);
pub const DEEP_LINK_MAX_PER_WINDOW: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum DeepLinkAction {
    Analyze {
        text: String,
        #[serde(rename = "sourceApp")]
        source_app: Option<String>,
    },
    Lookup {
        text: String,
        #[serde(rename = "contextSentence")]
        context_sentence: Option<String>,
        #[serde(rename = "sourceApp")]
        source_app: Option<String>,
    },
}

impl DeepLinkAction {
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::Analyze { .. } => "analyze",
            Self::Lookup { .. } => "lookup",
        }
    }

    pub fn text_char_len(&self) -> usize {
        match self {
            Self::Analyze { text, .. } | Self::Lookup { text, .. } => text.chars().count(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PendingDeepLinkPayload {
    Analyze { payload: SelectionCapturedPayload },
    Lookup { payload: WordLookupTriggerPayload },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeepLinkError {
    UrlTooLong,
    MalformedUrl,
    InvalidScheme,
    InvalidHost,
    CredentialsNotAllowed,
    PortNotAllowed,
    UnexpectedPath,
    DuplicateParam(&'static str),
    EmptyText,
    TextTooLong { max: usize },
    ContextTooLong { max: usize },
    SourceAppTooLong { max: usize },
}

impl fmt::Display for DeepLinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UrlTooLong => write!(f, "deep link exceeds {MAX_RAW_URL_BYTES} bytes"),
            Self::MalformedUrl => f.write_str("malformed deep link URL"),
            Self::InvalidScheme => f.write_str("unsupported deep link scheme"),
            Self::InvalidHost => f.write_str("unsupported deep link action host"),
            Self::CredentialsNotAllowed => f.write_str("deep link credentials are not allowed"),
            Self::PortNotAllowed => f.write_str("deep link port is not allowed"),
            Self::UnexpectedPath => f.write_str("deep link path must be empty"),
            Self::DuplicateParam(name) => write!(f, "duplicate deep link query parameter '{name}'"),
            Self::EmptyText => f.write_str("deep link text parameter is empty"),
            Self::TextTooLong { max } => write!(f, "deep link text exceeds {max} characters"),
            Self::ContextTooLong { max } => {
                write!(f, "deep link contextSentence exceeds {max} characters")
            }
            Self::SourceAppTooLong { max } => {
                write!(f, "deep link sourceApp exceeds {max} characters")
            }
        }
    }
}

impl std::error::Error for DeepLinkError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeepLinkGuardRejection {
    Duplicate,
    RateLimited,
}

impl fmt::Display for DeepLinkGuardRejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Duplicate => f.write_str("duplicate deep link within dedup window"),
            Self::RateLimited => f.write_str("deep link rate limit exceeded"),
        }
    }
}

/// Parses and validates a `grammatical-analysis://` URL using `tauri::Url`.
///
/// Security invariants:
/// - Enforces a strict 32 KiB pre-parse byte cap.
/// - Allows only `grammatical-analysis://analyze?...` and `grammatical-analysis://lookup?...`.
/// - Rejects embedded credentials, ports, non-empty paths, and duplicate query parameters.
/// - Strips NUL, C0/DEL, and Unicode BiDi controls while preserving `<`, `>`, and `&`.
pub fn parse_deep_link_url(raw: &str) -> Result<DeepLinkAction, DeepLinkError> {
    if raw.len() > MAX_RAW_URL_BYTES {
        return Err(DeepLinkError::UrlTooLong);
    }

    let url = Url::parse(raw).map_err(|_| DeepLinkError::MalformedUrl)?;

    if !url.scheme().eq_ignore_ascii_case(DEEP_LINK_SCHEME) {
        return Err(DeepLinkError::InvalidScheme);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(DeepLinkError::CredentialsNotAllowed);
    }
    if url.port().is_some() {
        return Err(DeepLinkError::PortNotAllowed);
    }
    let path = url.path();
    if !path.is_empty() && path != "/" {
        return Err(DeepLinkError::UnexpectedPath);
    }

    enum ActionKind {
        Analyze,
        Lookup,
    }

    let kind = match url.host_str() {
        Some(host) if host.eq_ignore_ascii_case("analyze") => ActionKind::Analyze,
        Some(host) if host.eq_ignore_ascii_case("lookup") => ActionKind::Lookup,
        _ => return Err(DeepLinkError::InvalidHost),
    };

    let mut raw_text: Option<String> = None;
    let mut raw_context: Option<String> = None;
    let mut raw_source_app: Option<String> = None;

    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "text" => {
                if raw_text.is_some() {
                    return Err(DeepLinkError::DuplicateParam("text"));
                }
                raw_text = Some(value.into_owned());
            }
            "context" | "contextSentence" => {
                if raw_context.is_some() {
                    return Err(DeepLinkError::DuplicateParam("contextSentence"));
                }
                raw_context = Some(value.into_owned());
            }
            "sourceApp" | "source" => {
                if raw_source_app.is_some() {
                    return Err(DeepLinkError::DuplicateParam("sourceApp"));
                }
                raw_source_app = Some(value.into_owned());
            }
            _ => {}
        }
    }

    let source_app = match raw_source_app {
        Some(raw_app) => {
            let cleaned = strip_control_and_bidi(&raw_app, false).trim().to_string();
            if cleaned.is_empty() {
                None
            } else if cleaned.chars().count() > MAX_DEEP_LINK_APP_CHARS {
                return Err(DeepLinkError::SourceAppTooLong {
                    max: MAX_DEEP_LINK_APP_CHARS,
                });
            } else {
                Some(cleaned)
            }
        }
        None => None,
    };

    let raw_text = raw_text.ok_or(DeepLinkError::EmptyText)?;

    match kind {
        ActionKind::Analyze => {
            let normalized = raw_text.replace("\r\n", "\n").replace('\r', "\n");
            let text = strip_control_and_bidi(&normalized, true).trim().to_string();
            if text.is_empty() {
                return Err(DeepLinkError::EmptyText);
            }
            if text.chars().count() > MAX_DEEP_LINK_ANALYZE_CHARS {
                return Err(DeepLinkError::TextTooLong {
                    max: MAX_DEEP_LINK_ANALYZE_CHARS,
                });
            }
            Ok(DeepLinkAction::Analyze { text, source_app })
        }
        ActionKind::Lookup => {
            let normalized = raw_text.replace("\r\n", " ").replace('\r', " ");
            let text = strip_control_and_bidi(&normalized, false).trim().to_string();
            if text.is_empty() {
                return Err(DeepLinkError::EmptyText);
            }
            if text.chars().count() > MAX_DEEP_LINK_LOOKUP_CHARS {
                return Err(DeepLinkError::TextTooLong {
                    max: MAX_DEEP_LINK_LOOKUP_CHARS,
                });
            }
            let context_sentence = match raw_context {
                Some(raw_ctx) => {
                    let normalized_ctx = raw_ctx.replace("\r\n", "\n").replace('\r', "\n");
                    let cleaned = strip_control_and_bidi(&normalized_ctx, true).trim().to_string();
                    if cleaned.is_empty() {
                        None
                    } else if cleaned.chars().count() > MAX_DEEP_LINK_CONTEXT_CHARS {
                        return Err(DeepLinkError::ContextTooLong {
                            max: MAX_DEEP_LINK_CONTEXT_CHARS,
                        });
                    } else {
                        Some(cleaned)
                    }
                }
                None => None,
            };
            Ok(DeepLinkAction::Lookup {
                text,
                context_sentence,
                source_app,
            })
        }
    }
}

/// Burst deduplication (1.5s) and sliding-window rate limiter (`6 / 10s`) for deep links.
#[derive(Debug, Default)]
pub struct DeepLinkGuard {
    recent_dedup: VecDeque<(DeepLinkAction, Instant)>,
    recent_timestamps: VecDeque<Instant>,
}

impl DeepLinkGuard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn check_and_record(
        &mut self,
        action: &DeepLinkAction,
        now: Instant,
    ) -> Result<(), DeepLinkGuardRejection> {
        while let Some((_, ts)) = self.recent_dedup.front() {
            if now.saturating_duration_since(*ts) >= DEEP_LINK_DEDUP_WINDOW {
                self.recent_dedup.pop_front();
            } else {
                break;
            }
        }
        if self.recent_dedup.iter().any(|(prev, _)| prev == action) {
            return Err(DeepLinkGuardRejection::Duplicate);
        }

        while let Some(ts) = self.recent_timestamps.front() {
            if now.saturating_duration_since(*ts) >= DEEP_LINK_RATE_WINDOW {
                self.recent_timestamps.pop_front();
            } else {
                break;
            }
        }
        if self.recent_timestamps.len() >= DEEP_LINK_MAX_PER_WINDOW {
            return Err(DeepLinkGuardRejection::RateLimited);
        }

        self.recent_dedup.push_back((action.clone(), now));
        self.recent_timestamps.push_back(now);
        Ok(())
    }

    pub fn check_and_record_now(
        &mut self,
        action: &DeepLinkAction,
    ) -> Result<(), DeepLinkGuardRejection> {
        self.check_and_record(action, Instant::now())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum EnqueueOutcome {
    EmitImmediately(PendingDeepLinkPayload),
    Queued,
}

/// Coordinates race-free cold-start buffering and atomic draining per window label.
#[derive(Debug, Default)]
pub struct PendingDeepLinkQueue {
    ready_windows: HashSet<String>,
    queues: HashMap<String, VecDeque<PendingDeepLinkPayload>>,
}

impl PendingDeepLinkQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_window_ready(&self, window_label: &str) -> bool {
        self.ready_windows.contains(window_label)
    }

    pub fn enqueue_or_ready(
        &mut self,
        window_label: &str,
        payload: PendingDeepLinkPayload,
    ) -> EnqueueOutcome {
        if self.ready_windows.contains(window_label) {
            return EnqueueOutcome::EmitImmediately(payload);
        }
        let queue = self.queues.entry(window_label.to_string()).or_default();
        while queue.len() >= MAX_PENDING_DEEP_LINKS {
            queue.pop_front();
        }
        queue.push_back(payload);
        EnqueueOutcome::Queued
    }

    /// Atomically marks `window_label` ready and drains any buffered payloads in FIFO order.
    /// Repeated calls for the same window return an empty vector.
    pub fn claim(&mut self, window_label: &str) -> Vec<PendingDeepLinkPayload> {
        self.ready_windows.insert(window_label.to_string());
        self.queues
            .remove(window_label)
            .map(|queue| queue.into_iter().collect())
            .unwrap_or_default()
    }
}

fn current_cursor<R: Runtime>(app: &AppHandle<R>) -> Point {
    app.get_webview_window("main")
        .and_then(|w| w.cursor_position().ok())
        .map(|pos| Point {
            x: pos.x.round() as i32,
            y: pos.y.round() as i32,
        })
        .unwrap_or(Point { x: 240, y: 180 })
}

/// Validates, rate-limits, and dispatches incoming OS deep-link URLs.
pub fn handle_deep_link_urls<R: Runtime>(app: &AppHandle<R>, urls: &[Url]) {
    let Some(state) = app.try_state::<AppState>() else {
        tracing::warn!("deep link received before AppState initialization");
        return;
    };

    let keep_pinned_popover = app
        .try_state::<Arc<SelectionAssistantState>>()
        .is_some_and(|assistant| assistant.is_word_popover_pinned());

    for url in urls {
        let action = match parse_deep_link_url(url.as_str()) {
            Ok(action) => action,
            Err(err) => {
                tracing::warn!(error = %err, "rejected deep link URL");
                continue;
            }
        };

        let guard_result = state
            .deep_link_guard
            .lock()
            .map(|mut guard| guard.check_and_record_now(&action))
            .unwrap_or(Ok(()));
        if let Err(reason) = guard_result {
            tracing::warn!(
                kind = action.kind_name(),
                reason = %reason,
                "throttled deep link action"
            );
            continue;
        }

        let cursor = current_cursor(app);
        tracing::info!(
            kind = action.kind_name(),
            char_len = action.text_char_len(),
            "dispatching deep link action"
        );

        let (target_label, pending_payload) = match action {
            DeepLinkAction::Analyze { text, .. } => (
                "main",
                PendingDeepLinkPayload::Analyze {
                    payload: SelectionCapturedPayload {
                        text,
                        cursor,
                        hotkey: DEEP_LINK_HOTKEY_LABEL.to_string(),
                        latency_ms: 0,
                    },
                },
            ),
            DeepLinkAction::Lookup {
                text,
                context_sentence,
                source_app,
            } => {
                let target = if app.get_webview_window(WORD_POPOVER_WINDOW_LABEL).is_some() {
                    WORD_POPOVER_WINDOW_LABEL
                } else {
                    "main"
                };
                (
                    target,
                    PendingDeepLinkPayload::Lookup {
                        payload: WordLookupTriggerPayload {
                            word: text,
                            context_sentence,
                            source_app,
                            cursor,
                            latency_ms: 0,
                        },
                    },
                )
            }
        };

        let is_lookup = matches!(pending_payload, PendingDeepLinkPayload::Lookup { .. });

        let outcome = state
            .pending_deep_links
            .lock()
            .map(|mut queue| queue.enqueue_or_ready(target_label, pending_payload))
            .ok();

        if let Some(EnqueueOutcome::EmitImmediately(payload)) = outcome {
            match payload {
                PendingDeepLinkPayload::Analyze { payload } => {
                    if let Err(err) = app.emit_to("main", SELECTION_CAPTURED_EVENT, &payload) {
                        tracing::warn!(error = %err, "failed to emit deep link analyze event");
                    }
                }
                PendingDeepLinkPayload::Lookup { payload } => {
                    if let Err(err) =
                        app.emit_to(target_label, WORD_LOOKUP_TRIGGER_EVENT, &payload)
                    {
                        tracing::warn!(error = %err, "failed to emit deep link lookup event");
                    }
                }
            }
        }

        let ui_app = app.clone();
        let _ = app.run_on_main_thread(move || {
            if is_lookup {
                if let Some(popover) = ui_app.get_webview_window(WORD_POPOVER_WINDOW_LABEL) {
                    let live_cursor = current_cursor(&ui_app);
                    let stay_pinned =
                        keep_pinned_popover && popover.is_visible().unwrap_or(false);
                    if !stay_pinned {
                        if let Err(err) = show_word_popover_near_cursor(
                            &popover,
                            live_cursor,
                            DEFAULT_WINDOW_MARGIN,
                        ) {
                            tracing::warn!(error = %err, "word popover placement failed for deep link");
                        }
                    }
                    return;
                }
            }
            show_and_focus_main(&ui_app);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_percent_encoded_plus_ampersand_and_form_spaces() {
        let cpp = parse_deep_link_url(
            "grammatical-analysis://analyze?text=C%2B%2B%20templates&sourceApp=PopClip",
        )
        .expect("parse C++");
        assert_eq!(
            cpp,
            DeepLinkAction::Analyze {
                text: "C++ templates".into(),
                source_app: Some("PopClip".into()),
            }
        );

        let rnd = parse_deep_link_url(
            "grammatical-analysis://analyze?text=R%26D%20teams&source=Raycast",
        )
        .expect("parse R&D");
        assert_eq!(
            rnd,
            DeepLinkAction::Analyze {
                text: "R&D teams".into(),
                source_app: Some("Raycast".into()),
            }
        );

        let form_plus = parse_deep_link_url("grammatical-analysis://lookup?text=hello+world")
            .expect("parse hello+world");
        assert_eq!(
            form_plus,
            DeepLinkAction::Lookup {
                text: "hello world".into(),
                context_sentence: None,
                source_app: None,
            }
        );
    }

    #[test]
    fn parses_lookup_context_aliases_and_strips_bidi_without_mutating_angle_brackets() {
        let url = "grammatical-analysis://lookup?text=sanction%00%E2%80%AE&context=Use%20%3Ctag%3E%20%26%20%E2%80%8Fsanction%20here.&sourceApp=Safari%E2%80%8E";
        let action = parse_deep_link_url(url).expect("parse lookup with bidi");
        assert_eq!(
            action,
            DeepLinkAction::Lookup {
                text: "sanction".into(),
                context_sentence: Some("Use <tag> & sanction here.".into()),
                source_app: Some("Safari".into()),
            }
        );

        let url_camel = "grammatical-analysis://lookup?text=sanction&contextSentence=A%20sentence.";
        let action_camel = parse_deep_link_url(url_camel).expect("parse contextSentence");
        assert_eq!(
            action_camel,
            DeepLinkAction::Lookup {
                text: "sanction".into(),
                context_sentence: Some("A sentence.".into()),
                source_app: None,
            }
        );
    }

    #[test]
    fn rejects_oversized_malformed_duplicate_and_disallowed_urls() {
        let oversized = format!(
            "grammatical-analysis://analyze?text={}",
            "a".repeat(MAX_RAW_URL_BYTES)
        );
        assert_eq!(parse_deep_link_url(&oversized), Err(DeepLinkError::UrlTooLong));

        assert_eq!(
            parse_deep_link_url("https://analyze?text=hello"),
            Err(DeepLinkError::InvalidScheme)
        );
        assert_eq!(
            parse_deep_link_url("grammatical-analysis://settings?text=hello"),
            Err(DeepLinkError::InvalidHost)
        );
        assert_eq!(
            parse_deep_link_url("grammatical-analysis://analyze/extra?text=hello"),
            Err(DeepLinkError::UnexpectedPath)
        );
        assert_eq!(
            parse_deep_link_url("grammatical-analysis://user:pass@analyze?text=hello"),
            Err(DeepLinkError::CredentialsNotAllowed)
        );
        assert_eq!(
            parse_deep_link_url("grammatical-analysis://analyze:8080?text=hello"),
            Err(DeepLinkError::PortNotAllowed)
        );
        assert_eq!(
            parse_deep_link_url("grammatical-analysis://analyze?text=a&text=b"),
            Err(DeepLinkError::DuplicateParam("text"))
        );
        assert_eq!(
            parse_deep_link_url(
                "grammatical-analysis://lookup?text=a&context=x&contextSentence=y"
            ),
            Err(DeepLinkError::DuplicateParam("contextSentence"))
        );
        assert_eq!(
            parse_deep_link_url("grammatical-analysis://analyze?text=a&source=x&sourceApp=y"),
            Err(DeepLinkError::DuplicateParam("sourceApp"))
        );
        assert_eq!(
            parse_deep_link_url("grammatical-analysis://analyze?text=%20%20"),
            Err(DeepLinkError::EmptyText)
        );

        let too_long_lookup = format!(
            "grammatical-analysis://lookup?text={}",
            "w".repeat(MAX_DEEP_LINK_LOOKUP_CHARS + 1)
        );
        assert_eq!(
            parse_deep_link_url(&too_long_lookup),
            Err(DeepLinkError::TextTooLong {
                max: MAX_DEEP_LINK_LOOKUP_CHARS,
            })
        );

        let exact_lookup = format!(
            "grammatical-analysis://lookup?text={}",
            "w".repeat(MAX_DEEP_LINK_LOOKUP_CHARS)
        );
        assert!(parse_deep_link_url(&exact_lookup).is_ok());

        let too_long_analyze = format!(
            "grammatical-analysis://analyze?text={}",
            "a".repeat(MAX_DEEP_LINK_ANALYZE_CHARS + 1)
        );
        assert_eq!(
            parse_deep_link_url(&too_long_analyze),
            Err(DeepLinkError::TextTooLong {
                max: MAX_DEEP_LINK_ANALYZE_CHARS,
            })
        );
    }

    #[test]
    fn guard_enforces_1500ms_dedup_and_6_per_10s_rate_limit() {
        let mut guard = DeepLinkGuard::new();
        let t0 = Instant::now();
        let action_a = DeepLinkAction::Lookup {
            text: "sanction".into(),
            context_sentence: None,
            source_app: None,
        };

        assert_eq!(guard.check_and_record(&action_a, t0), Ok(()));
        assert_eq!(
            guard.check_and_record(&action_a, t0 + Duration::from_millis(500)),
            Err(DeepLinkGuardRejection::Duplicate)
        );
        assert_eq!(
            guard.check_and_record(&action_a, t0 + DEEP_LINK_DEDUP_WINDOW),
            Ok(())
        );

        let mut rate_guard = DeepLinkGuard::new();
        for idx in 0..DEEP_LINK_MAX_PER_WINDOW {
            let distinct = DeepLinkAction::Lookup {
                text: format!("word-{idx}"),
                context_sentence: None,
                source_app: None,
            };
            assert_eq!(
                rate_guard.check_and_record(&distinct, t0 + Duration::from_millis(idx as u64 * 100)),
                Ok(())
            );
        }

        let seventh = DeepLinkAction::Lookup {
            text: "word-6".into(),
            context_sentence: None,
            source_app: None,
        };
        assert_eq!(
            rate_guard.check_and_record(&seventh, t0 + Duration::from_secs(2)),
            Err(DeepLinkGuardRejection::RateLimited)
        );
        assert_eq!(
            rate_guard.check_and_record(&seventh, t0 + DEEP_LINK_RATE_WINDOW),
            Ok(())
        );
    }

    #[test]
    fn pending_queue_buffers_until_claim_bounds_size_and_is_idempotent() {
        let mut queue = PendingDeepLinkQueue::new();
        assert!(!queue.is_window_ready("main"));

        for idx in 0..(MAX_PENDING_DEEP_LINKS + 2) {
            let payload = PendingDeepLinkPayload::Analyze {
                payload: SelectionCapturedPayload {
                    text: format!("Sentence {idx}"),
                    cursor: Point { x: 0, y: 0 },
                    hotkey: DEEP_LINK_HOTKEY_LABEL.to_string(),
                    latency_ms: 0,
                },
            };
            assert_eq!(
                queue.enqueue_or_ready("main", payload),
                EnqueueOutcome::Queued
            );
        }

        let claimed = queue.claim("main");
        assert_eq!(claimed.len(), MAX_PENDING_DEEP_LINKS);
        assert!(queue.is_window_ready("main"));
        match &claimed[0] {
            PendingDeepLinkPayload::Analyze { payload } => assert_eq!(payload.text, "Sentence 2"),
            other => panic!("expected Analyze payload, got {other:?}"),
        }

        assert!(queue.claim("main").is_empty());

        let warm = PendingDeepLinkPayload::Analyze {
            payload: SelectionCapturedPayload {
                text: "Warm start".into(),
                cursor: Point { x: 0, y: 0 },
                hotkey: DEEP_LINK_HOTKEY_LABEL.to_string(),
                latency_ms: 0,
            },
        };
        assert_eq!(
            queue.enqueue_or_ready("main", warm.clone()),
            EnqueueOutcome::EmitImmediately(warm)
        );
    }

    #[test]
    fn parse_deep_link_url_4000_char_payload_stays_under_1ms() {
        let sentence = "The%20quick%20brown%20fox%20jumps%20over%20the%20lazy%20dog.%20".repeat(88);
        let decoded_len = parse_deep_link_url(&format!(
            "grammatical-analysis://analyze?text={}",
            &sentence[..sentence.len().min(6_000)]
        ));
        let exact_text = "a".repeat(MAX_DEEP_LINK_ANALYZE_CHARS);
        let raw_url = format!(
            "grammatical-analysis://analyze?text={exact_text}&sourceApp=PopClip"
        );
        assert!(decoded_len.is_ok());

        let start = Instant::now();
        let iterations = 100;
        let mut total_chars = 0usize;
        for _ in 0..iterations {
            let parsed = parse_deep_link_url(&raw_url).expect("parse 4000-char URL");
            total_chars += parsed.text_char_len();
        }
        let per_call_ms = (start.elapsed().as_secs_f64() * 1000.0) / iterations as f64;
        assert_eq!(total_chars, MAX_DEEP_LINK_ANALYZE_CHARS * iterations);
        assert!(
            per_call_ms < 1.0,
            "parse_deep_link_url exceeded 1 ms budget on 4,000-char payload: {per_call_ms:.4} ms/call"
        );
    }
}
