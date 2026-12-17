use std::sync::Arc;

use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, Position, Runtime, WebviewWindow,
};

use crate::commands::AppState;
use crate::os::floating_window::{
    compute_floating_position, FloatingWindowError, Point, Rect, Size, DEFAULT_WINDOW_MARGIN,
};
use crate::os::selection_monitor::SelectionAssistantState;
use crate::word_lookup::{
    WORD_ESCALATION_POPOVER_REQUEST_PREFIX, WORD_FOLLOWUP_POPOVER_REQUEST_PREFIX,
};

pub const WORD_POPOVER_WINDOW_LABEL: &str = "word-popover";
pub const WORD_POPOVER_REQUEST_PREFIX: &str = "wp-req-";
pub const WORD_POPOVER_DISMISSED_EVENT: &str = "word-popover://dismissed";
pub const WORD_POPOVER_MIN_HEIGHT: f64 = 200.0;
pub const WORD_POPOVER_MAX_HEIGHT: f64 = 560.0;

#[cfg(target_os = "macos")]
mod macos_objc {
    use std::ffi::{c_char, c_void, CStr};
    use tauri::{Runtime, WebviewWindow};

    extern "C" {
        fn sel_registerName(name: *const c_char) -> *const c_void;
        fn objc_msgSend();
    }

    pub fn with_ns_window<R: Runtime>(
        window: &WebviewWindow<R>,
        action: unsafe fn(*mut c_void),
    ) {
        let Ok(ns_win) = window.ns_window() else {
            return;
        };
        if ns_win.is_null() {
            return;
        }
        unsafe { action(ns_win) };
    }

    pub unsafe fn send_void(ns_win: *mut c_void, selector: &CStr) {
        let sel = sel_registerName(selector.as_ptr());
        let func: unsafe extern "C" fn(*mut c_void, *const c_void) =
            std::mem::transmute(objc_msgSend as *const ());
        func(ns_win, sel);
    }

    pub unsafe fn send_usize(ns_win: *mut c_void, selector: &CStr, arg: usize) {
        let sel = sel_registerName(selector.as_ptr());
        let func: unsafe extern "C" fn(*mut c_void, *const c_void, usize) =
            std::mem::transmute(objc_msgSend as *const ());
        func(ns_win, sel, arg);
    }

    pub unsafe fn send_bool(ns_win: *mut c_void, selector: &CStr, arg: bool) {
        let sel = sel_registerName(selector.as_ptr());
        let func: unsafe extern "C" fn(*mut c_void, *const c_void, bool) =
            std::mem::transmute(objc_msgSend as *const ());
        func(ns_win, sel, arg);
    }

    pub unsafe fn send_ptr(ns_win: *mut c_void, selector: &CStr, arg: *const c_void) {
        let sel = sel_registerName(selector.as_ptr());
        let func: unsafe extern "C" fn(*mut c_void, *const c_void, *const c_void) =
            std::mem::transmute(objc_msgSend as *const ());
        func(ns_win, sel, arg);
    }
}

#[cfg(target_os = "macos")]
fn configure_macos_popover_window<R: Runtime>(window: &WebviewWindow<R>) {
    const NS_WINDOW_COLLECTION_BEHAVIOR_CAN_JOIN_ALL_SPACES: usize = 1 << 0;
    const NS_WINDOW_COLLECTION_BEHAVIOR_IGNORES_CYCLE: usize = 1 << 6;
    const NS_WINDOW_COLLECTION_BEHAVIOR_FULL_SCREEN_AUXILIARY: usize = 1 << 8;
    const COLLECTION_BEHAVIOR: usize = NS_WINDOW_COLLECTION_BEHAVIOR_CAN_JOIN_ALL_SPACES
        | NS_WINDOW_COLLECTION_BEHAVIOR_IGNORES_CYCLE
        | NS_WINDOW_COLLECTION_BEHAVIOR_FULL_SCREEN_AUXILIARY;

    macos_objc::with_ns_window(window, |ns_win| unsafe {
        macos_objc::send_usize(ns_win, c"setCollectionBehavior:", COLLECTION_BEHAVIOR);
        macos_objc::send_bool(ns_win, c"setHidesOnDeactivate:", false);
        macos_objc::send_void(ns_win, c"orderFrontRegardless");
    });
}

#[cfg(target_os = "macos")]
pub fn invalidate_macos_window_shadow<R: Runtime>(window: &WebviewWindow<R>) {
    macos_objc::with_ns_window(window, |ns_win| unsafe {
        macos_objc::send_void(ns_win, c"invalidateShadow");
    });
}

#[cfg(target_os = "macos")]
fn make_macos_window_key<R: Runtime>(window: &WebviewWindow<R>) {
    macos_objc::with_ns_window(window, |ns_win| unsafe {
        macos_objc::send_ptr(ns_win, c"makeKeyAndOrderFront:", std::ptr::null());
    });
}

pub fn show_word_popover_near_cursor<R: Runtime>(
    window: &WebviewWindow<R>,
    cursor: Point,
    margin: i32,
) -> Result<Point, FloatingWindowError> {
    let outer = window
        .outer_size()
        .map_err(|e| FloatingWindowError::Tauri(e.to_string()))?;
    let window_size = Size {
        width: outer.width as i32,
        height: outer.height as i32,
    };
    let monitor_rect = resolve_monitor(window, cursor)?;
    let position = compute_floating_position(cursor, window_size, monitor_rect, margin);

    window
        .set_position(Position::Physical(PhysicalPosition::new(
            position.x, position.y,
        )))
        .map_err(|e| FloatingWindowError::Tauri(e.to_string()))?;
    window
        .set_always_on_top(true)
        .map_err(|e| FloatingWindowError::Tauri(e.to_string()))?;
    window
        .show()
        .map_err(|e| FloatingWindowError::Tauri(e.to_string()))?;
    #[cfg(target_os = "macos")]
    {
        configure_macos_popover_window(window);
        invalidate_macos_window_shadow(window);
    }

    Ok(position)
}

pub fn focus_word_popover_window<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    if let Some(win) = app.get_webview_window(WORD_POPOVER_WINDOW_LABEL) {
        win.set_focus().map_err(|e| e.to_string())?;
        #[cfg(target_os = "macos")]
        make_macos_window_key(&win);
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
    let monitor_opt = win.current_monitor().map_err(|e| e.to_string())?;
    let monitor_logical_height = monitor_opt.as_ref().map(|m| {
        let m_scale = m.scale_factor();
        let effective_scale = if m_scale.is_finite() && m_scale > 0.0 {
            m_scale
        } else {
            scale
        };
        m.size().height as f64 / effective_scale
    });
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

    if let Some(monitor) = monitor_opt {
        let mon_top = monitor.position().y;
        let mon_bottom = mon_top.saturating_add(monitor.size().height as i32);
        let margin_phys = (DEFAULT_WINDOW_MARGIN as f64 * scale).round() as i32;
        let new_phys_h = (clamped_h * scale).round() as i32;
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

    #[cfg(target_os = "macos")]
    invalidate_macos_window_shadow(&win);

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

fn resolve_monitor<R: Runtime>(
    window: &WebviewWindow<R>,
    cursor: Point,
) -> Result<Rect, FloatingWindowError> {
    let monitors = window
        .available_monitors()
        .map_err(|e| FloatingWindowError::Tauri(e.to_string()))?;
    for m in &monitors {
        let rect = Rect {
            x: m.position().x,
            y: m.position().y,
            width: m.size().width as i32,
            height: m.size().height as i32,
        };
        if rect.contains(cursor) {
            return Ok(rect);
        }
    }
    if let Some(m) = window
        .current_monitor()
        .map_err(|e| FloatingWindowError::Tauri(e.to_string()))?
    {
        return Ok(Rect {
            x: m.position().x,
            y: m.position().y,
            width: m.size().width as i32,
            height: m.size().height as i32,
        });
    }
    Err(FloatingWindowError::MonitorUnavailable)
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
