use serde::{Deserialize, Serialize};

use crate::os::floating_window::Point;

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
