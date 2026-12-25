use crate::os::floating_window::{Point, Rect, Size};
use tauri::{Runtime, WebviewWindow};

pub const NS_FLOATING_WINDOW_LEVEL: i64 = 3;
pub const NS_STATUS_WINDOW_LEVEL: i64 = 25;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GaScreenVisibleFrame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub scale_factor: f64,
}

impl GaScreenVisibleFrame {
    pub fn to_rect_and_scale(self) -> Option<(Rect, f64)> {
        if !self.x.is_finite()
            || !self.y.is_finite()
            || !self.width.is_finite()
            || !self.height.is_finite()
            || !self.scale_factor.is_finite()
            || self.width <= 0.0
            || self.height <= 0.0
            || self.scale_factor <= 0.0
        {
            return None;
        }
        Some((
            Rect {
                x: self.x.round() as i32,
                y: self.y.round() as i32,
                width: self.width.round() as i32,
                height: self.height.round() as i32,
            },
            self.scale_factor,
        ))
    }
}

#[cfg(target_os = "macos")]
mod ffi {
    use super::GaScreenVisibleFrame;
    use std::ffi::c_void;

    extern "C" {
        pub fn ga_configure_floating_window(ns_window_ptr: *mut c_void, window_level: i64);
        pub fn ga_order_front_regardless(ns_window_ptr: *mut c_void);
        pub fn ga_invalidate_shadow(ns_window_ptr: *mut c_void);
        pub fn ga_make_key_and_order_front(ns_window_ptr: *mut c_void);
        pub fn ga_current_cursor_logical(out_x: *mut f64, out_y: *mut f64) -> bool;
        pub fn ga_visible_frame_for_point(
            logical_x: f64,
            logical_y: f64,
            out_frame: *mut GaScreenVisibleFrame,
        ) -> bool;
    }
}

#[cfg(target_os = "macos")]
pub fn configure_floating_window<R: Runtime>(window: &WebviewWindow<R>, window_level: i64) {
    let Ok(ns_win) = window.ns_window() else {
        return;
    };
    if ns_win.is_null() {
        return;
    }
    unsafe {
        ffi::ga_configure_floating_window(ns_win, window_level);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn configure_floating_window<R: Runtime>(_window: &WebviewWindow<R>, _window_level: i64) {}

#[cfg(target_os = "macos")]
pub fn order_front_regardless<R: Runtime>(window: &WebviewWindow<R>) {
    let Ok(ns_win) = window.ns_window() else {
        return;
    };
    if ns_win.is_null() {
        return;
    }
    unsafe {
        ffi::ga_order_front_regardless(ns_win);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn order_front_regardless<R: Runtime>(_window: &WebviewWindow<R>) {}

#[cfg(target_os = "macos")]
pub fn invalidate_shadow<R: Runtime>(window: &WebviewWindow<R>) {
    let Ok(ns_win) = window.ns_window() else {
        return;
    };
    if ns_win.is_null() {
        return;
    }
    unsafe {
        ffi::ga_invalidate_shadow(ns_win);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn invalidate_shadow<R: Runtime>(_window: &WebviewWindow<R>) {}

#[cfg(target_os = "macos")]
pub fn make_key_and_order_front<R: Runtime>(window: &WebviewWindow<R>) {
    let Ok(ns_win) = window.ns_window() else {
        return;
    };
    if ns_win.is_null() {
        return;
    }
    unsafe {
        ffi::ga_make_key_and_order_front(ns_win);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn make_key_and_order_front<R: Runtime>(_window: &WebviewWindow<R>) {}

#[cfg(target_os = "macos")]
pub fn current_cursor_logical() -> Option<Point> {
    let mut x = 0.0f64;
    let mut y = 0.0f64;
    let ok = unsafe { ffi::ga_current_cursor_logical(&mut x, &mut y) };
    if !ok || !x.is_finite() || !y.is_finite() {
        return None;
    }
    Some(Point {
        x: x.round() as i32,
        y: y.round() as i32,
    })
}

#[cfg(not(target_os = "macos"))]
pub fn current_cursor_logical() -> Option<Point> {
    None
}

#[cfg(target_os = "macos")]
pub fn visible_frame_for_logical_point(point: Point) -> Option<(Rect, f64)> {
    let mut raw = GaScreenVisibleFrame {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
        scale_factor: 1.0,
    };
    let ok = unsafe { ffi::ga_visible_frame_for_point(point.x as f64, point.y as f64, &mut raw) };
    if !ok {
        return None;
    }
    raw.to_rect_and_scale()
}

#[cfg(not(target_os = "macos"))]
pub fn visible_frame_for_logical_point(_point: Point) -> Option<(Rect, f64)> {
    None
}

/// Converts an AppKit bottom-left `visibleFrame` rectangle into top-left
/// logical coordinates, matching `ga_visible_frame_for_point`.
pub fn appkit_visible_frame_to_top_left_logical(
    appkit_x: f64,
    appkit_y: f64,
    appkit_width: f64,
    appkit_height: f64,
    primary_logical_height: f64,
    scale_factor: f64,
) -> Option<(Rect, f64)> {
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        return None;
    };
    let cg_top = primary_logical_height - (appkit_y + appkit_height);
    GaScreenVisibleFrame {
        x: appkit_x,
        y: cg_top,
        width: appkit_width,
        height: appkit_height,
        scale_factor: scale,
    }
    .to_rect_and_scale()
}

pub fn logical_size_from_physical(physical: Size, current_scale: f64) -> (f64, f64) {
    let scale = if current_scale.is_finite() && current_scale > 0.0 {
        current_scale
    } else {
        1.0
    };
    (
        physical.width.max(0) as f64 / scale,
        physical.height.max(0) as f64 / scale,
    )
}

pub fn physical_size_for_scale(logical_width: f64, logical_height: f64, scale_factor: f64) -> Size {
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let width = if logical_width.is_finite() && logical_width > 0.0 {
        (logical_width * scale).round() as i32
    } else {
        0
    };
    let height = if logical_height.is_finite() && logical_height > 0.0 {
        (logical_height * scale).round() as i32
    } else {
        0
    };
    Size { width, height }
}

pub fn resolve_macos_logical_work_area() -> Option<(Point, Rect, f64)> {
    let logical_cursor = current_cursor_logical()?;
    let (work_area, scale_factor) = visible_frame_for_logical_point(logical_cursor)?;
    Some((logical_cursor, work_area, scale_factor))
}

pub fn target_logical_size<R: Runtime>(
    window: &WebviewWindow<R>,
) -> Result<(f64, f64), String> {
    let outer = window.outer_size().map_err(|e| e.to_string())?;
    let current_scale = window.scale_factor().unwrap_or(1.0);
    Ok(logical_size_from_physical(
        Size {
            width: outer.width as i32,
            height: outer.height as i32,
        },
        current_scale,
    ))
}

pub fn resolve_clamping_bounds(monitor_bounds: Rect, visible_frame: Option<Rect>) -> Rect {
    match visible_frame {
        Some(vf) if vf.width > 0 && vf.height > 0 => vf,
        _ => monitor_bounds,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        appkit_visible_frame_to_top_left_logical, logical_size_from_physical,
        physical_size_for_scale, resolve_clamping_bounds, GaScreenVisibleFrame,
    };
    use crate::os::floating_window::{
        compute_floating_position, compute_pill_position, Point, Rect, Size,
        DEFAULT_WINDOW_MARGIN, SELECTION_PILL_LOGICAL_HEIGHT, SELECTION_PILL_LOGICAL_WIDTH,
    };

    #[test]
    fn converts_retina_2x_primary_visible_frame_excluding_menu_bar_and_dock() {
        let (rect, scale) =
            appkit_visible_frame_to_top_left_logical(0.0, 70.0, 1440.0, 805.0, 900.0, 2.0)
                .expect("valid primary visibleFrame");
        assert_eq!(scale, 2.0);
        assert_eq!(
            rect,
            Rect {
                x: 0,
                y: 25,
                width: 1440,
                height: 805,
            }
        );

        let pill = Size {
            width: SELECTION_PILL_LOGICAL_WIDTH.round() as i32,
            height: SELECTION_PILL_LOGICAL_HEIGHT.round() as i32,
        };
        let top_pos = compute_pill_position(Point { x: 100, y: 10 }, pill, rect, DEFAULT_WINDOW_MARGIN);
        assert!(top_pos.y >= rect.y + DEFAULT_WINDOW_MARGIN);

        let popover = Size { width: 400, height: 260 };
        let bottom_pos =
            compute_floating_position(Point { x: 700, y: 880 }, popover, rect, DEFAULT_WINDOW_MARGIN);
        assert!(bottom_pos.y + popover.height <= rect.y + rect.height - DEFAULT_WINDOW_MARGIN);
    }

    #[test]
    fn adjacent_mixed_dpi_displays_have_zero_overlap_and_zero_gap_in_logical_space() {
        let (primary_2x, s1) =
            appkit_visible_frame_to_top_left_logical(0.0, 70.0, 1440.0, 805.0, 900.0, 2.0)
                .expect("primary 2x");
        let (right_1x, s2) =
            appkit_visible_frame_to_top_left_logical(1440.0, 0.0, 1920.0, 1055.0, 900.0, 1.0)
                .expect("right 1x");
        assert_eq!((s1, s2), (2.0, 1.0));
        assert_eq!(primary_2x.x + primary_2x.width, right_1x.x);
        let right_cursor = Point { x: 1800, y: 400 };
        assert!(!primary_2x.contains(right_cursor));
        assert!(right_1x.contains(right_cursor));

        let (primary_1x, _) =
            appkit_visible_frame_to_top_left_logical(0.0, 0.0, 1440.0, 875.0, 900.0, 1.0)
                .expect("primary 1x");
        let (right_2x, _) =
            appkit_visible_frame_to_top_left_logical(1440.0, 0.0, 1440.0, 875.0, 900.0, 2.0)
                .expect("right 2x");
        assert_eq!(primary_1x.x + primary_1x.width, right_2x.x);
        let gap_cursor = Point { x: 2000, y: 400 };
        assert!(!primary_1x.contains(gap_cursor));
        assert!(right_2x.contains(gap_cursor));
    }

    #[test]
    fn converts_negative_origin_left_1x_secondary_visible_frame_and_clamps_cross_dpi() {
        let (visible_rect, target_scale) =
            appkit_visible_frame_to_top_left_logical(-1860.0, 0.0, 1860.0, 1055.0, 900.0, 1.0)
                .expect("valid secondary visibleFrame");
        assert_eq!(target_scale, 1.0);
        assert_eq!(
            visible_rect,
            Rect {
                x: -1860,
                y: -155,
                width: 1860,
                height: 1055,
            }
        );

        let (logical_w, logical_h) = logical_size_from_physical(Size { width: 800, height: 520 }, 2.0);
        let target_size = Size {
            width: logical_w.round() as i32,
            height: logical_h.round() as i32,
        };
        assert_eq!(target_size, Size { width: 400, height: 260 });

        let raw_monitor = Rect {
            x: -1920,
            y: -180,
            width: 1920,
            height: 1080,
        };
        let bounds = resolve_clamping_bounds(raw_monitor, Some(visible_rect));
        assert_eq!(bounds, visible_rect);

        let pos = compute_floating_position(
            Point { x: -1910, y: -175 },
            target_size,
            bounds,
            DEFAULT_WINDOW_MARGIN,
        );
        assert!(pos.x >= visible_rect.x + DEFAULT_WINDOW_MARGIN);
        assert!(pos.y >= visible_rect.y + DEFAULT_WINDOW_MARGIN);
        assert!(pos.x + target_size.width <= visible_rect.x + visible_rect.width - DEFAULT_WINDOW_MARGIN);
        assert!(pos.y + target_size.height <= visible_rect.y + visible_rect.height - DEFAULT_WINDOW_MARGIN);
    }

    #[test]
    fn scales_up_from_1x_external_to_2x_retina_and_handles_above_primary_negative_y() {
        let (visible_rect, target_scale) =
            appkit_visible_frame_to_top_left_logical(0.0, 900.0, 1440.0, 875.0, 900.0, 2.0)
                .expect("valid top secondary visibleFrame");
        assert_eq!(target_scale, 2.0);
        assert_eq!(
            visible_rect,
            Rect {
                x: 0,
                y: -875,
                width: 1440,
                height: 875,
            }
        );

        let (logical_w, logical_h) = logical_size_from_physical(Size { width: 400, height: 260 }, 1.0);
        assert_eq!(physical_size_for_scale(logical_w, logical_h, target_scale), Size { width: 800, height: 520 });
        let target_size = Size {
            width: logical_w.round() as i32,
            height: logical_h.round() as i32,
        };

        let pos = compute_floating_position(
            Point { x: 1430, y: -850 },
            target_size,
            visible_rect,
            DEFAULT_WINDOW_MARGIN,
        );
        assert!(pos.x >= visible_rect.x + DEFAULT_WINDOW_MARGIN);
        assert!(pos.x + target_size.width <= visible_rect.x + visible_rect.width - DEFAULT_WINDOW_MARGIN);
        assert!(pos.y >= visible_rect.y + DEFAULT_WINDOW_MARGIN);
    }

    #[test]
    fn rejects_invalid_or_empty_visible_frame_and_falls_back_to_monitor_bounds() {
        let invalid = GaScreenVisibleFrame {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 900.0,
            scale_factor: 2.0,
        };
        assert_eq!(invalid.to_rect_and_scale(), None);

        let fallback = Rect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        assert_eq!(resolve_clamping_bounds(fallback, None), fallback);
        assert_eq!(
            resolve_clamping_bounds(
                fallback,
                Some(Rect {
                    x: 0,
                    y: 0,
                    width: 0,
                    height: 100
                })
            ),
            fallback
        );
    }
}
