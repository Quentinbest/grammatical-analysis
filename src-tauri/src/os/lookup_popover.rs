use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, Position, Runtime, WebviewWindow};

use crate::commands::AppState;
use crate::os::floating_window::{
    compute_floating_position, FloatingWindowError, Point, Rect, Size,
};
use crate::word_lookup::{
    WORD_ESCALATION_POPOVER_REQUEST_PREFIX, WORD_FOLLOWUP_POPOVER_REQUEST_PREFIX,
};

pub const WORD_POPOVER_WINDOW_LABEL: &str = "word-popover";
pub const WORD_POPOVER_REQUEST_PREFIX: &str = "wp-req-";
pub const WORD_POPOVER_DISMISSED_EVENT: &str = "word-popover://dismissed";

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

pub fn hide_word_popover<R: Runtime>(app: &AppHandle<R>) {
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
