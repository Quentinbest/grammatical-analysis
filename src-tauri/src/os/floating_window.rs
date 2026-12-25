use std::fmt;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, PhysicalPosition, Position, Runtime,
    WebviewWindow,
};

use crate::commands::AppState;
use crate::os::macos_window::{self, physical_size_for_scale};

pub const FLOATING_WINDOW_LABEL: &str = "floating-card";
pub const SELECTION_PILL_WINDOW_LABEL: &str = "selection-pill";
pub const SELECTION_PILL_LOGICAL_WIDTH: f64 = 164.0;
pub const SELECTION_PILL_LOGICAL_HEIGHT: f64 = 38.0;
pub const DEFAULT_WINDOW_MARGIN: i32 = 12;
pub const DEFAULT_CURSOR_OFFSET_X: i32 = 14;
pub const DEFAULT_CURSOR_OFFSET_Y: i32 = 18;
pub const DEFAULT_PILL_OFFSET_X: i32 = 10;
pub const DEFAULT_PILL_GAP_Y: i32 = 6;
pub const MAIN_WINDOW_MIN_WIDTH: f64 = 420.0;
pub const MAIN_WINDOW_MIN_HEIGHT: f64 = 340.0;
pub const MAIN_WINDOW_MONITOR_MARGIN: f64 = 48.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainWindowSizePreset {
    Single,
    Dual,
    Max,
}

impl MainWindowSizePreset {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Dual => "dual",
            Self::Max => "max",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "dual" => Self::Dual,
            "max" => Self::Max,
            _ => Self::Single,
        }
    }

    pub fn logical_size(self) -> (f64, f64) {
        match self {
            Self::Single => (680.0, 540.0),
            Self::Dual => (860.0, 620.0),
            Self::Max => (1040.0, 740.0),
        }
    }
}

pub fn clamp_logical_size_to_monitor(
    target: (f64, f64),
    monitor_logical: (f64, f64),
    margin: f64,
) -> (f64, f64) {
    let safe_margin = margin.max(0.0);
    let clamp_dim = |desired: f64, monitor_len: f64, min_len: f64| -> f64 {
        if !monitor_len.is_finite() || monitor_len <= 0.0 {
            return desired;
        }
        let max_padded = (monitor_len - 2.0 * safe_margin).max(0.0);
        let effective_min = min_len.min(monitor_len);
        let effective_max = max_padded.max(effective_min).min(monitor_len);
        desired.clamp(effective_min, effective_max)
    };
    (
        clamp_dim(target.0, monitor_logical.0, MAIN_WINDOW_MIN_WIDTH),
        clamp_dim(target.1, monitor_logical.1, MAIN_WINDOW_MIN_HEIGHT),
    )
}

pub fn clamp_window_position_to_monitor(
    pos: Point,
    size: Size,
    monitor: Rect,
    margin: i32,
) -> Point {
    let safe_margin = margin.max(0);
    let win_w = size.width.max(0);
    let win_h = size.height.max(0);
    let mon_w = monitor.width.max(0);
    let mon_h = monitor.height.max(0);

    let clamp_coord = |coord: i32, win_len: i32, mon_origin: i32, mon_len: i32| -> i32 {
        let mon_end = mon_origin.saturating_add(mon_len);
        let min_padded = mon_origin.saturating_add(safe_margin);
        let max_padded = mon_end
            .saturating_sub(safe_margin)
            .saturating_sub(win_len);
        if min_padded <= max_padded {
            coord.clamp(min_padded, max_padded)
        } else if win_len <= mon_len {
            coord.clamp(mon_origin, mon_end.saturating_sub(win_len))
        } else {
            mon_origin
        }
    };

    Point {
        x: clamp_coord(pos.x, win_w, monitor.x, mon_w),
        y: clamp_coord(pos.y, win_h, monitor.y, mon_h),
    }
}

pub fn apply_main_window_default_size<R: Runtime>(app: &AppHandle<R>, window: &WebviewWindow<R>) {
    apply_main_window_default_size_for_monitor(app, window, None, true);
}

fn apply_main_window_default_size_for_monitor<R: Runtime>(
    app: &AppHandle<R>,
    window: &WebviewWindow<R>,
    target_monitor: Option<(Rect, f64)>,
    clamp_position: bool,
) -> (f64, f64) {
    let preset = app
        .try_state::<AppState>()
        .and_then(|state| state.storage.get_main_window_size_preset().ok())
        .map(|raw| MainWindowSizePreset::parse(&raw))
        .unwrap_or(MainWindowSizePreset::Single);

    #[cfg(not(target_os = "macos"))]
    if window.is_maximized().unwrap_or(false) {
        let _ = window.unmaximize();
    }

    let resolved_monitor = target_monitor.or_else(|| {
        window
            .current_monitor()
            .ok()
            .flatten()
            .or_else(|| window.primary_monitor().ok().flatten())
            .map(|m| {
                (
                    Rect {
                        x: m.position().x,
                        y: m.position().y,
                        width: m.size().width as i32,
                        height: m.size().height as i32,
                    },
                    m.scale_factor(),
                )
            })
    });

    let target = preset.logical_size();
    let (width, height) = if let Some((monitor_rect, scale_factor)) = resolved_monitor {
        let scale = scale_factor.max(1.0);
        let monitor_logical = (
            monitor_rect.width as f64 / scale,
            monitor_rect.height as f64 / scale,
        );
        clamp_logical_size_to_monitor(target, monitor_logical, MAIN_WINDOW_MONITOR_MARGIN)
    } else {
        target
    };

    let _ = window.set_size(tauri::Size::Logical(LogicalSize::new(width, height)));

    if clamp_position {
        if let (Some((monitor_rect, scale_factor)), Ok(outer_pos)) =
            (resolved_monitor, window.outer_position())
        {
            let current = Point {
                x: outer_pos.x,
                y: outer_pos.y,
            };
            let size = physical_size_for_scale(width, height, scale_factor);
            let clamped = clamp_window_position_to_monitor(
                current,
                size,
                monitor_rect,
                DEFAULT_WINDOW_MARGIN,
            );
            if clamped != current {
                let _ = window.set_position(Position::Physical(PhysicalPosition::new(
                    clamped.x, clamped.y,
                )));
            }
        }
    }

    (width, height)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size {
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub fn contains(&self, point: Point) -> bool {
        let right = self.x.saturating_add(self.width.max(0));
        let bottom = self.y.saturating_add(self.height.max(0));
        point.x >= self.x && point.x < right && point.y >= self.y && point.y < bottom
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FloatingWindowError {
    Tauri(String),
    MonitorUnavailable,
}

impl fmt::Display for FloatingWindowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tauri(msg) => write!(f, "floating window error: {msg}"),
            Self::MonitorUnavailable => write!(f, "no active monitor available for floating window"),
        }
    }
}

impl std::error::Error for FloatingWindowError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FloatingWindowMetrics {
    pub position: Point,
    pub show_latency_ms: u64,
}

/// Computes the top-left position for a floating window near `cursor`, clamped
/// cleanly inside `monitor` with `margin` padding.
///
/// Handles negative coordinates on secondary monitors positioned left or above
/// the primary display, flips to the opposite side of the cursor when placing
/// below/right would overflow, and degrades gracefully if the window is wider
/// or taller than the padded monitor bounds.
pub fn compute_floating_position(
    cursor: Point,
    window_size: Size,
    monitor: Rect,
    margin: i32,
) -> Point {
    let safe_margin = margin.max(0);
    let win_w = window_size.width.max(0);
    let win_h = window_size.height.max(0);
    let mon_w = monitor.width.max(0);
    let mon_h = monitor.height.max(0);

    let x = clamp_axis(
        cursor.x,
        DEFAULT_CURSOR_OFFSET_X,
        win_w,
        monitor.x,
        mon_w,
        safe_margin,
    );
    let y = clamp_axis(
        cursor.y,
        DEFAULT_CURSOR_OFFSET_Y,
        win_h,
        monitor.y,
        mon_h,
        safe_margin,
    );

    Point { x, y }
}

pub fn compute_pill_position(
    cursor: Point,
    window_size: Size,
    monitor: Rect,
    margin: i32,
) -> Point {
    let safe_margin = margin.max(0);
    let win_w = window_size.width.max(0);
    let win_h = window_size.height.max(0);
    let mon_w = monitor.width.max(0);
    let mon_h = monitor.height.max(0);

    let x = clamp_axis(
        cursor.x,
        DEFAULT_PILL_OFFSET_X,
        win_w,
        monitor.x,
        mon_w,
        safe_margin,
    );

    let monitor_end = monitor.y.saturating_add(mon_h);
    let min_padded = monitor.y.saturating_add(safe_margin);
    let max_padded = monitor_end
        .saturating_sub(safe_margin)
        .saturating_sub(win_h);

    let mut candidate_y = cursor
        .y
        .saturating_sub(DEFAULT_PILL_GAP_Y)
        .saturating_sub(win_h);
    if min_padded <= max_padded && candidate_y < min_padded {
        candidate_y = cursor.y.saturating_add(DEFAULT_CURSOR_OFFSET_Y);
    }

    let y = if min_padded <= max_padded {
        candidate_y.clamp(min_padded, max_padded)
    } else if win_h <= mon_h {
        candidate_y.clamp(monitor.y, monitor_end.saturating_sub(win_h))
    } else {
        monitor.y
    };

    Point { x, y }
}

fn clamp_axis(
    cursor_coord: i32,
    offset: i32,
    window_len: i32,
    monitor_origin: i32,
    monitor_len: i32,
    margin: i32,
) -> i32 {
    let monitor_end = monitor_origin.saturating_add(monitor_len);
    let min_padded = monitor_origin.saturating_add(margin);
    let max_padded = monitor_end
        .saturating_sub(margin)
        .saturating_sub(window_len);
    let fits_with_margin = min_padded <= max_padded;
    let fits_unpadded = window_len <= monitor_len;

    let mut candidate = cursor_coord.saturating_add(offset);
    if fits_with_margin && candidate > max_padded {
        candidate = cursor_coord
            .saturating_sub(offset)
            .saturating_sub(window_len);
    }

    if fits_with_margin {
        candidate.clamp(min_padded, max_padded)
    } else if fits_unpadded {
        let max_unpadded = monitor_end.saturating_sub(window_len);
        candidate.clamp(monitor_origin, max_unpadded)
    } else {
        monitor_origin
    }
}

/// Configures a pre-warmed Tauri window as a frameless, always-on-top floating card.
pub fn configure_floating_window<R: Runtime>(
    window: &WebviewWindow<R>,
) -> Result<(), FloatingWindowError> {
    window
        .set_decorations(false)
        .map_err(|e| FloatingWindowError::Tauri(e.to_string()))?;
    window
        .set_always_on_top(true)
        .map_err(|e| FloatingWindowError::Tauri(e.to_string()))?;
    window
        .set_skip_taskbar(true)
        .map_err(|e| FloatingWindowError::Tauri(e.to_string()))?;
    Ok(())
}

/// Positions and shows a pre-warmed floating window at the clamped cursor-near
/// location, returning the placed position and hotkey-to-visible latency.
pub fn show_floating_window_at<R: Runtime>(
    window: &WebviewWindow<R>,
    cursor: Point,
    window_size: Size,
    monitor: Rect,
    margin: i32,
    trigger_started: Instant,
) -> Result<FloatingWindowMetrics, FloatingWindowError> {
    if window.label() == "main" {
        let _ = window.unminimize();
    } else {
        configure_floating_window(window)?;
    }
    let position = compute_floating_position(cursor, window_size, monitor, margin);

    window
        .set_position(Position::Physical(PhysicalPosition::new(
            position.x, position.y,
        )))
        .map_err(|e| FloatingWindowError::Tauri(e.to_string()))?;
    window
        .show()
        .map_err(|e| FloatingWindowError::Tauri(e.to_string()))?;
    window
        .set_focus()
        .map_err(|e| FloatingWindowError::Tauri(e.to_string()))?;

    let show_latency_ms = trigger_started.elapsed().as_millis() as u64;
    Ok(FloatingWindowMetrics {
        position,
        show_latency_ms,
    })
}

/// Resolves the monitor work area containing `cursor` (preferring macOS
/// `NSScreen.visibleFrame` when available) and displays the floating window
/// sized for the target display's scale factor and clamped within its bounds.
pub fn show_floating_window_near_cursor<R: Runtime>(
    window: &WebviewWindow<R>,
    cursor: Point,
    margin: i32,
    trigger_started: Instant,
) -> Result<FloatingWindowMetrics, FloatingWindowError> {
    if let Some((logical_cursor, work_area, scale_factor)) =
        macos_window::resolve_macos_logical_work_area()
    {
        let (lw, lh) = if window.label() == "main" {
            let _ = window.unminimize();
            let phys_work = Rect {
                x: work_area.x,
                y: work_area.y,
                width: (work_area.width as f64 * scale_factor).round() as i32,
                height: (work_area.height as f64 * scale_factor).round() as i32,
            };
            apply_main_window_default_size_for_monitor(window.app_handle(), window, Some((phys_work, scale_factor)), false)
        } else {
            configure_floating_window(window)?;
            macos_window::target_logical_size(window).map_err(FloatingWindowError::Tauri)?
        };
        let logical_size = Size { width: lw.round() as i32, height: lh.round() as i32 };
        let position = compute_floating_position(logical_cursor, logical_size, work_area, margin);
        window.set_position(Position::Logical(LogicalPosition::new(position.x as f64, position.y as f64))).map_err(|e| FloatingWindowError::Tauri(e.to_string()))?;
        window.show().map_err(|e| FloatingWindowError::Tauri(e.to_string()))?;
        window.set_focus().map_err(|e| FloatingWindowError::Tauri(e.to_string()))?;
        return Ok(FloatingWindowMetrics { position, show_latency_ms: trigger_started.elapsed().as_millis() as u64 });
    }

    let (monitor_rect, scale_factor) = resolve_work_area_for_cursor(window, cursor)?;
    let window_size = if window.label() == "main" {
        let _ = window.unminimize();
        let (lw, lh) = apply_main_window_default_size_for_monitor(window.app_handle(), window, Some((monitor_rect, scale_factor)), false);
        physical_size_for_scale(lw, lh, scale_factor)
    } else {
        target_physical_size(window, scale_factor)?
    };
    show_floating_window_at(window, cursor, window_size, monitor_rect, margin, trigger_started)
}

/// Positions and shows the non-activating selection pill near `cursor` without
/// calling `.set_focus()` so the target desktop app retains focus and selection.
pub fn show_pill_window_near_cursor<R: Runtime>(
    window: &WebviewWindow<R>,
    cursor: Point,
    margin: i32,
) -> Result<Point, FloatingWindowError> {
    let (position, tauri_pos) = if let Some((logical_cursor, work_area, _scale)) =
        macos_window::resolve_macos_logical_work_area()
    {
        let logical_size = Size {
            width: SELECTION_PILL_LOGICAL_WIDTH.round() as i32,
            height: SELECTION_PILL_LOGICAL_HEIGHT.round() as i32,
        };
        let pos = compute_pill_position(logical_cursor, logical_size, work_area, margin);
        (pos, Position::Logical(LogicalPosition::new(pos.x as f64, pos.y as f64)))
    } else {
        let (work_area, target_scale) = resolve_work_area_for_cursor(window, cursor)?;
        let window_size = physical_size_for_scale(
            SELECTION_PILL_LOGICAL_WIDTH,
            SELECTION_PILL_LOGICAL_HEIGHT,
            target_scale,
        );
        let pos = compute_pill_position(cursor, window_size, work_area, margin);
        (pos, Position::Physical(PhysicalPosition::new(pos.x, pos.y)))
    };

    window.set_position(tauri_pos).map_err(|e| FloatingWindowError::Tauri(e.to_string()))?;
    window.show().map_err(|e| FloatingWindowError::Tauri(e.to_string()))?;
    macos_window::configure_floating_window(window, macos_window::NS_STATUS_WINDOW_LEVEL);
    macos_window::order_front_regardless(window);
    Ok(position)
}

pub fn target_physical_size<R: Runtime>(
    window: &WebviewWindow<R>,
    target_scale: f64,
) -> Result<Size, FloatingWindowError> {
    let (lw, lh) = macos_window::target_logical_size(window).map_err(FloatingWindowError::Tauri)?;
    Ok(physical_size_for_scale(lw, lh, target_scale))
}

pub fn resolve_work_area_for_cursor<R: Runtime>(
    window: &WebviewWindow<R>,
    cursor: Point,
) -> Result<(Rect, f64), FloatingWindowError> {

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
            return Ok((rect, m.scale_factor()));
        }
    }

    if let Some(m) = window
        .current_monitor()
        .map_err(|e| FloatingWindowError::Tauri(e.to_string()))?
    {
        return Ok((
            Rect {
                x: m.position().x,
                y: m.position().y,
                width: m.size().width as i32,
                height: m.size().height as i32,
            },
            m.scale_factor(),
        ));
    }

    Err(FloatingWindowError::MonitorUnavailable)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRIMARY: Rect = Rect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };
    const CARD: Size = Size {
        width: 560,
        height: 420,
    };

    #[test]
    fn places_near_cursor_inside_primary_monitor() {
        let pos = compute_floating_position(Point { x: 400, y: 300 }, CARD, PRIMARY, 12);
        assert_eq!(
            pos,
            Point {
                x: 400 + DEFAULT_CURSOR_OFFSET_X,
                y: 300 + DEFAULT_CURSOR_OFFSET_Y,
            }
        );
    }

    #[test]
    fn handles_negative_origin_left_secondary_monitor() {
        let left_monitor = Rect {
            x: -1920,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let pos = compute_floating_position(Point { x: -1000, y: 300 }, CARD, left_monitor, 12);
        assert_eq!(
            pos,
            Point {
                x: -1000 + DEFAULT_CURSOR_OFFSET_X,
                y: 300 + DEFAULT_CURSOR_OFFSET_Y,
            }
        );

        let edge_pos = compute_floating_position(Point { x: -10, y: 300 }, CARD, left_monitor, 12);
        assert!(edge_pos.x >= left_monitor.x + 12);
        assert!(edge_pos.x + CARD.width <= left_monitor.x + left_monitor.width - 12);
    }

    #[test]
    fn handles_negative_origin_top_secondary_monitor() {
        let top_monitor = Rect {
            x: 0,
            y: -1080,
            width: 1920,
            height: 1080,
        };
        let pos = compute_floating_position(Point { x: 500, y: -1090 }, CARD, top_monitor, 12);
        assert_eq!(pos.y, -1080 + 12);
        assert!(pos.y + CARD.height <= 0 - 12);
    }

    #[test]
    fn clamps_bottom_right_overflow() {
        let pos = compute_floating_position(Point { x: 1900, y: 1060 }, CARD, PRIMARY, 12);
        assert!(pos.x >= 12);
        assert!(pos.y >= 12);
        assert!(pos.x + CARD.width <= PRIMARY.width - 12);
        assert!(pos.y + CARD.height <= PRIMARY.height - 12);
    }

    #[test]
    fn clamps_top_left_overflow() {
        let pos = compute_floating_position(Point { x: -40, y: -30 }, CARD, PRIMARY, 12);
        assert_eq!(pos, Point { x: 12, y: 12 });
    }

    #[test]
    fn handles_window_larger_than_padded_margin_or_monitor() {
        let tight_monitor = Rect {
            x: 100,
            y: 50,
            width: 580,
            height: 440,
        };
        let pos = compute_floating_position(Point { x: 300, y: 200 }, CARD, tight_monitor, 20);
        assert!(pos.x >= tight_monitor.x);
        assert!(pos.x + CARD.width <= tight_monitor.x + tight_monitor.width);
        assert!(pos.y >= tight_monitor.y);
        assert!(pos.y + CARD.height <= tight_monitor.y + tight_monitor.height);

        let tiny_monitor = Rect {
            x: -800,
            y: -600,
            width: 400,
            height: 300,
        };
        let pinned = compute_floating_position(Point { x: -500, y: -400 }, CARD, tiny_monitor, 12);
        assert_eq!(pinned, Point { x: -800, y: -600 });
    }

    #[test]
    fn places_pill_above_right_and_flips_below_near_top_edge() {
        let pill = Size {
            width: 148,
            height: 42,
        };
        let above = compute_pill_position(Point { x: 400, y: 300 }, pill, PRIMARY, 12);
        assert_eq!(
            above,
            Point {
                x: 400 + DEFAULT_PILL_OFFSET_X,
                y: 300 - DEFAULT_PILL_GAP_Y - pill.height,
            }
        );

        let flipped_below = compute_pill_position(Point { x: 400, y: 24 }, pill, PRIMARY, 12);
        assert_eq!(
            flipped_below,
            Point {
                x: 400 + DEFAULT_PILL_OFFSET_X,
                y: 24 + DEFAULT_CURSOR_OFFSET_Y,
            }
        );
    }

    #[test]
    fn parses_main_window_size_presets_and_falls_back_to_single() {
        assert_eq!(MainWindowSizePreset::parse("single"), MainWindowSizePreset::Single);
        assert_eq!(MainWindowSizePreset::parse("dual"), MainWindowSizePreset::Dual);
        assert_eq!(MainWindowSizePreset::parse("max"), MainWindowSizePreset::Max);
        assert_eq!(MainWindowSizePreset::parse("  DUAL "), MainWindowSizePreset::Dual);
        assert_eq!(MainWindowSizePreset::parse("unknown"), MainWindowSizePreset::Single);
        assert_eq!(MainWindowSizePreset::parse(""), MainWindowSizePreset::Single);

        assert_eq!(MainWindowSizePreset::Single.as_str(), "single");
        assert_eq!(MainWindowSizePreset::Dual.as_str(), "dual");
        assert_eq!(MainWindowSizePreset::Max.as_str(), "max");

        assert_eq!(MainWindowSizePreset::Single.logical_size(), (680.0, 540.0));
        assert_eq!(MainWindowSizePreset::Dual.logical_size(), (860.0, 620.0));
        assert_eq!(MainWindowSizePreset::Max.logical_size(), (1040.0, 740.0));
    }

    #[test]
    fn clamps_logical_size_to_monitor_bounds_with_margin() {
        assert_eq!(
            clamp_logical_size_to_monitor((680.0, 540.0), (1440.0, 900.0), 48.0),
            (680.0, 540.0)
        );
        assert_eq!(
            clamp_logical_size_to_monitor((860.0, 620.0), (1440.0, 900.0), 48.0),
            (860.0, 620.0)
        );
        assert_eq!(
            clamp_logical_size_to_monitor((1040.0, 740.0), (1440.0, 900.0), 48.0),
            (1040.0, 740.0)
        );

        assert_eq!(
            clamp_logical_size_to_monitor((1040.0, 740.0), (1024.0, 768.0), 48.0),
            (928.0, 672.0)
        );

        assert_eq!(
            clamp_logical_size_to_monitor((680.0, 540.0), (500.0, 400.0), 48.0),
            (420.0, 340.0)
        );

        assert_eq!(
            clamp_logical_size_to_monitor((680.0, 540.0), (360.0, 300.0), 48.0),
            (360.0, 300.0)
        );
    }

    #[test]
    fn clamps_enlarged_window_position_within_monitor_bounds() {
        let max_size = Size {
            width: 1040,
            height: 740,
        };
        let overflowed = clamp_window_position_to_monitor(
            Point { x: 1200, y: 500 },
            max_size,
            PRIMARY,
            DEFAULT_WINDOW_MARGIN,
        );
        assert_eq!(
            overflowed,
            Point {
                x: PRIMARY.width - DEFAULT_WINDOW_MARGIN - max_size.width,
                y: PRIMARY.height - DEFAULT_WINDOW_MARGIN - max_size.height,
            }
        );

        let left_monitor = Rect {
            x: -1440,
            y: 0,
            width: 1440,
            height: 900,
        };
        let secondary = clamp_window_position_to_monitor(
            Point { x: -600, y: 300 },
            max_size,
            left_monitor,
            DEFAULT_WINDOW_MARGIN,
        );
        assert_eq!(
            secondary,
            Point {
                x: left_monitor.x + left_monitor.width - DEFAULT_WINDOW_MARGIN - max_size.width,
                y: left_monitor.y + left_monitor.height - DEFAULT_WINDOW_MARGIN - max_size.height,
            }
        );

        let in_bounds = clamp_window_position_to_monitor(
            Point { x: 120, y: 80 },
            max_size,
            PRIMARY,
            DEFAULT_WINDOW_MARGIN,
        );
        assert_eq!(in_bounds, Point { x: 120, y: 80 });
    }

    #[test]
    fn clamps_max_preset_to_smaller_cursor_monitor_and_keeps_right_edge_inside() {
        let small_cursor_monitor = Rect {
            x: 1920,
            y: 0,
            width: 1024,
            height: 768,
        };
        let (clamped_w, clamped_h) = clamp_logical_size_to_monitor(
            MainWindowSizePreset::Max.logical_size(),
            (
                small_cursor_monitor.width as f64,
                small_cursor_monitor.height as f64,
            ),
            MAIN_WINDOW_MONITOR_MARGIN,
        );
        assert_eq!((clamped_w, clamped_h), (928.0, 672.0));

        let pos = compute_floating_position(
            Point { x: 2900, y: 200 },
            Size {
                width: clamped_w as i32,
                height: clamped_h as i32,
            },
            small_cursor_monitor,
            DEFAULT_WINDOW_MARGIN,
        );
        let monitor_right = small_cursor_monitor.x + small_cursor_monitor.width;
        assert!(pos.x >= small_cursor_monitor.x);
        assert!(pos.x + clamped_w as i32 <= monitor_right);
    }
}
