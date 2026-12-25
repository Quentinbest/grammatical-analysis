use std::sync::Arc;

use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, PhysicalPosition, Position, Runtime,
    WebviewWindow,
};

use crate::commands::AppState;
use crate::os::floating_window::{
    compute_floating_position, resolve_work_area_for_cursor, target_physical_size,
    FloatingWindowError, Point, Size, DEFAULT_WINDOW_MARGIN,
};
use crate::os::macos_window::{self, physical_size_for_scale};
use crate::os::selection_monitor::SelectionAssistantState;
use crate::word_lookup::{
    WORD_ESCALATION_POPOVER_REQUEST_PREFIX, WORD_FOLLOWUP_POPOVER_REQUEST_PREFIX,
};

pub const WORD_POPOVER_WINDOW_LABEL: &str = "word-popover";
pub const WORD_POPOVER_REQUEST_PREFIX: &str = "wp-req-";
pub const WORD_POPOVER_DISMISSED_EVENT: &str = "word-popover://dismissed";
pub const WORD_POPOVER_MIN_HEIGHT: f64 = 200.0;
pub const WORD_POPOVER_MAX_HEIGHT: f64 = 560.0;
pub const WORD_POPOVER_DEFAULT_LOGICAL_WIDTH: f64 = 400.0;
pub const WORD_POPOVER_DEFAULT_LOGICAL_HEIGHT: f64 = 260.0;

pub fn show_word_popover_near_cursor<R: Runtime>(
    window: &WebviewWindow<R>,
    cursor: Point,
    margin: i32,
) -> Result<Point, FloatingWindowError> {
    let (position, tauri_pos) = if let Some((logical_cursor, work_area, _scale)) =
        macos_window::resolve_macos_logical_work_area()
    {
        let (lw, lh) =
            macos_window::target_logical_size(window).map_err(FloatingWindowError::Tauri)?;
        let logical_size = if lw > 0.0 && lh > 0.0 {
            Size {
                width: lw.round() as i32,
                height: lh.round() as i32,
            }
        } else {
            Size {
                width: WORD_POPOVER_DEFAULT_LOGICAL_WIDTH.round() as i32,
                height: WORD_POPOVER_DEFAULT_LOGICAL_HEIGHT.round() as i32,
            }
        };
        let pos = compute_floating_position(logical_cursor, logical_size, work_area, margin);
        (
            pos,
            Position::Logical(LogicalPosition::new(pos.x as f64, pos.y as f64)),
        )
    } else {
        let (work_area, target_scale) = resolve_work_area_for_cursor(window, cursor)?;
        let measured = target_physical_size(window, target_scale)?;
        let window_size = if measured.width > 0 && measured.height > 0 {
            measured
        } else {
            physical_size_for_scale(
                WORD_POPOVER_DEFAULT_LOGICAL_WIDTH,
                WORD_POPOVER_DEFAULT_LOGICAL_HEIGHT,
                target_scale,
            )
        };
        let pos = compute_floating_position(cursor, window_size, work_area, margin);
        (pos, Position::Physical(PhysicalPosition::new(pos.x, pos.y)))
    };

    window
        .set_position(tauri_pos)
        .map_err(|e| FloatingWindowError::Tauri(e.to_string()))?;
    window
        .set_always_on_top(true)
        .map_err(|e| FloatingWindowError::Tauri(e.to_string()))?;
    window
        .show()
        .map_err(|e| FloatingWindowError::Tauri(e.to_string()))?;
    macos_window::configure_floating_window(window, macos_window::NS_STATUS_WINDOW_LEVEL);
    macos_window::order_front_regardless(window);
    macos_window::invalidate_shadow(window);

    Ok(position)
}

pub fn focus_word_popover_window<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    if let Some(win) = app.get_webview_window(WORD_POPOVER_WINDOW_LABEL) {
        win.set_focus().map_err(|e| e.to_string())?;
        macos_window::make_key_and_order_front(&win);
    }
    Ok(())
}

pub fn clamp_popover_height(
    requested: f64,
    monitor_logical_height: Option<f64>,
    margin: f64,
) -> f64 {
    if !requested.is_finite() {
        return WORD_POPOVER_MIN_HEIGHT;
    }
    let safe_margin = if margin.is_finite() {
        margin.max(0.0)
    } else {
        0.0
    };
    let max_allowed = match monitor_logical_height {
        Some(h) if h.is_finite() && h > 0.0 => {
            WORD_POPOVER_MAX_HEIGHT.min((h - 2.0 * safe_margin).max(WORD_POPOVER_MIN_HEIGHT))
        }
        _ => WORD_POPOVER_MAX_HEIGHT,
    };
    requested.clamp(WORD_POPOVER_MIN_HEIGHT, max_allowed)
}

pub fn resize_word_popover_height<R: Runtime>(
    app: &AppHandle<R>,
    requested_height: f64,
) -> Result<(), String> {
    let Some(win) = app.get_webview_window(WORD_POPOVER_WINDOW_LABEL) else {
        return Ok(());
    };
    let raw_scale = win.scale_factor().unwrap_or(1.0);
    let scale = if raw_scale.is_finite() && raw_scale > 0.0 {
        raw_scale
    } else {
        1.0
    };
    let outer = win.outer_size().map_err(|e| e.to_string())?;
    let current_logical_w = outer.width as f64 / scale;
    let pos = win.outer_position().map_err(|e| e.to_string())?;
    let logical_anchor = Point {
        x: (pos.x as f64 / scale).round() as i32,
        y: (pos.y as f64 / scale).round() as i32,
    };
    let macos_logical_work = macos_window::visible_frame_for_logical_point(logical_anchor);
    let monitor_logical_height = if let Some((rect, _)) = macos_logical_work {
        Some(rect.height as f64)
    } else {
        let anchor = Point { x: pos.x, y: pos.y };
        resolve_work_area_for_cursor(&win, anchor)
            .ok()
            .map(|(rect, m_scale)| {
                let effective_scale = if m_scale.is_finite() && m_scale > 0.0 {
                    m_scale
                } else {
                    scale
                };
                rect.height as f64 / effective_scale
            })
    };
    let clamped_h = clamp_popover_height(
        requested_height,
        monitor_logical_height,
        DEFAULT_WINDOW_MARGIN as f64,
    );

    win.set_size(tauri::Size::Logical(LogicalSize::new(
        current_logical_w,
        clamped_h,
    )))
    .map_err(|e| e.to_string())?;

    if let Some((bounds, _)) = macos_logical_work {
        let mon_top = bounds.y;
        let mon_bottom = mon_top.saturating_add(bounds.height);
        let new_logical_h = clamped_h.round() as i32;
        let max_bottom = mon_bottom.saturating_sub(DEFAULT_WINDOW_MARGIN);
        if logical_anchor.y.saturating_add(new_logical_h) > max_bottom {
            let min_y = mon_top.saturating_add(DEFAULT_WINDOW_MARGIN);
            let shifted_y = max_bottom.saturating_sub(new_logical_h).max(min_y);
            if shifted_y != logical_anchor.y {
                win.set_position(Position::Logical(LogicalPosition::new(
                    logical_anchor.x as f64,
                    shifted_y as f64,
                )))
                .map_err(|e| e.to_string())?;
            }
        }
    } else if let Some((bounds, m_scale)) =
        resolve_work_area_for_cursor(&win, Point { x: pos.x, y: pos.y }).ok()
    {
        let effective_scale = if m_scale.is_finite() && m_scale > 0.0 {
            m_scale
        } else {
            scale
        };
        let mon_top = bounds.y;
        let mon_bottom = mon_top.saturating_add(bounds.height);
        let margin_phys = (DEFAULT_WINDOW_MARGIN as f64 * effective_scale).round() as i32;
        let new_phys_h = (clamped_h * effective_scale).round() as i32;
        let max_bottom = mon_bottom.saturating_sub(margin_phys);
        if pos.y.saturating_add(new_phys_h) > max_bottom {
            let min_y = mon_top.saturating_add(margin_phys);
            let shifted_y = max_bottom.saturating_sub(new_phys_h).max(min_y);
            if shifted_y != pos.y {
                win.set_position(Position::Physical(PhysicalPosition::new(pos.x, shifted_y)))
                    .map_err(|e| e.to_string())?;
            }
        }
    }

    macos_window::invalidate_shadow(&win);

    Ok(())
}

pub fn hide_word_popover<R: Runtime>(app: &AppHandle<R>) {
    if let Some(assistant) = app.try_state::<Arc<SelectionAssistantState>>() {
        assistant.reset_word_popover_guards();
    }
    if let Some(state) = app.try_state::<AppState>() {
        state.cancel_word_in_flight_prefix(WORD_POPOVER_REQUEST_PREFIX);
        state.cancel_word_in_flight_prefix(WORD_FOLLOWUP_POPOVER_REQUEST_PREFIX);
        state.cancel_word_in_flight_prefix(WORD_ESCALATION_POPOVER_REQUEST_PREFIX);
    }
    let _ = app.emit_to(WORD_POPOVER_WINDOW_LABEL, WORD_POPOVER_DISMISSED_EVENT, ());
    if let Some(win) = app.get_webview_window(WORD_POPOVER_WINDOW_LABEL) {
        let _ = win.hide();
    }
}

#[cfg(test)]
mod tests {
    use super::{clamp_popover_height, WORD_POPOVER_MAX_HEIGHT, WORD_POPOVER_MIN_HEIGHT};

    #[test]
    fn clamp_popover_height_respects_bounds_and_monitor_height() {
        assert_eq!(clamp_popover_height(120.0, Some(900.0), 12.0), WORD_POPOVER_MIN_HEIGHT);
        assert_eq!(clamp_popover_height(320.0, Some(900.0), 12.0), 320.0);
        assert_eq!(clamp_popover_height(720.0, Some(900.0), 12.0), WORD_POPOVER_MAX_HEIGHT);
        assert_eq!(clamp_popover_height(500.0, Some(420.0), 12.0), 396.0);
        assert_eq!(clamp_popover_height(500.0, Some(180.0), 12.0), WORD_POPOVER_MIN_HEIGHT);
        assert_eq!(clamp_popover_height(640.0, None, 12.0), WORD_POPOVER_MAX_HEIGHT);
    }

    #[test]
    fn clamp_popover_height_handles_non_finite_values() {
        assert_eq!(clamp_popover_height(f64::NAN, Some(900.0), 12.0), WORD_POPOVER_MIN_HEIGHT);
        assert_eq!(clamp_popover_height(f64::INFINITY, Some(900.0), 12.0), WORD_POPOVER_MIN_HEIGHT);
        assert_eq!(clamp_popover_height(f64::NEG_INFINITY, Some(900.0), 12.0), WORD_POPOVER_MIN_HEIGHT);
        assert_eq!(clamp_popover_height(400.0, Some(f64::NAN), 12.0), 400.0);
    }
}
