use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

use crate::os::floating_window::{
    show_pill_window_near_cursor, Point, Rect, DEFAULT_WINDOW_MARGIN, SELECTION_PILL_WINDOW_LABEL,
};
use crate::os::lookup_popover::{hide_word_popover, WORD_POPOVER_WINDOW_LABEL};

use super::super::gesture::{
    is_analyzable_selection, recommend_selection_mode, GestureOutcome, MouseGestureEvent,
    SelectionGestureDetector,
};
use super::super::state::{
    AxSelectionRead, PendingSelection, SelectionAssistantState, SelectionCandidatePayload,
    PILL_AUTO_DISMISS_DURATION, SELECTION_CANDIDATE_EVENT, SELECTION_SETTLE_DELAY,
};
use super::ax::{
    is_non_text_window_owner, read_ax_selected_text_with_hint, read_ax_text_window_at_position,
};
use super::ffi::{
    bundle_id_for_pid, inspect_topmost_window_owner, CFMachPortCreateRunLoopSource,
    CFRunLoopAddSource, CFRunLoopGetCurrent, CFRunLoopRun, CGEventGetIntegerValueField,
    CGEventGetLocation, CGEventMask, CGEventRef, CGEventTapCreate, CGEventTapEnable,
    CGEventTapProxy, CGEventType, CfGuard, K_CF_RUN_LOOP_COMMON_MODES, K_CG_EVENT_KEY_DOWN,
    K_CG_EVENT_LEFT_MOUSE_DOWN, K_CG_EVENT_LEFT_MOUSE_DRAGGED, K_CG_EVENT_LEFT_MOUSE_UP,
    K_CG_EVENT_RIGHT_MOUSE_DOWN, K_CG_EVENT_SCROLL_WHEEL, K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT,
    K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT, K_CG_EVENT_TAP_OPTION_LISTEN_ONLY,
    K_CG_HEAD_INSERT_EVENT_TAP, K_CG_KEYBOARD_EVENT_KEYCODE, K_CG_MOUSE_EVENT_CLICK_STATE,
    K_CG_SESSION_EVENT_TAP, MACOS_KEYCODE_ESCAPE,
};

const TAP_RETRY_INTERVAL: Duration = Duration::from_secs(5);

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
                    if let Some(pill) = app_main.get_webview_window(SELECTION_PILL_WINDOW_LABEL) {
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
                let Some(pill) = app_main.get_webview_window(SELECTION_PILL_WINDOW_LABEL) else {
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
