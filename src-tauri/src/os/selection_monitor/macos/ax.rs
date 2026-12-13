use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use super::super::gesture::extract_context_sentence;
use super::super::state::{AxCapturedSelection, AxSelectionRead};
use super::ffi::{
    cfstring_to_string, create_cfstring, is_accessibility_trusted, AXTextMarkerRangeCopyStartMarker,
    AXTextMarkerRangeGetTypeID, AXUIElementCopyAttributeValue, AXUIElementCopyElementAtPosition,
    AXUIElementCopyParameterizedAttributeValue, AXUIElementCreateApplication,
    AXUIElementCreateSystemWide, AXUIElementRef, AXUIElementSetAttributeValue,
    AXUIElementSetMessagingTimeout, AXValueCreate, AXValueGetTypeID, AXValueGetValue,
    CFArrayGetCount, CFArrayGetTypeID, CFArrayGetValueAtIndex, CFGetTypeID, CFIndex,
    CFNumberGetTypeID, CFNumberGetValue, CFRange, CFStringGetTypeID, CFTypeRef, CfGuard,
    K_AX_ERROR_SUCCESS, K_AX_VALUE_CF_RANGE_TYPE, K_CF_BOOLEAN_TRUE, K_CF_NUMBER_SINT64_TYPE,
};

const AX_CONTEXT_WINDOW_RADIUS: CFIndex = 240;
const AX_MAX_SAFE_FULL_VALUE_CHARS: i64 = 8_192;
const AX_IPC_TIMEOUT_SECS: f32 = 0.15;
const MANUAL_AX_SETTLE_DELAY: Duration = Duration::from_millis(35);
const AX_PARAGRAPH_NODE_BUDGET: usize = 48;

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

pub(super) fn is_non_text_window_owner(owner_name: &str) -> bool {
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
    let err =
        unsafe { AXUIElementCopyParameterizedAttributeValue(el, attr.0, param, &mut raw) };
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

pub(super) fn read_ax_text_window_at_position(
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
    let line_range = copy_ax_param_raw(el, "AXLineTextMarkerRangeForTextMarker", start_marker.0)?;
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

pub(super) fn read_ax_selected_text_with_hint(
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
