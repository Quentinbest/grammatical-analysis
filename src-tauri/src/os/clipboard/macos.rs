use std::ffi::{c_char, c_void, CStr};
use std::thread;
use std::time::Duration;

use super::{
    ClipboardError, ClipboardSnapshot, PasteboardRepresentation, MAX_SNAPSHOT_BYTES,
    PASTEBOARD_TYPE_AUTO_GENERATED, PASTEBOARD_TYPE_CONCEALED, PASTEBOARD_TYPE_RESTORE_MARKER,
    PASTEBOARD_TYPE_TRANSIENT, PASTEBOARD_TYPE_UTF8_PLAIN_TEXT,
};

const LIGHTWEIGHT_TYPES: &[&str] = &[
    PASTEBOARD_TYPE_UTF8_PLAIN_TEXT,
    "public.rtf",
    "public.url",
];

const NS_UTF8_STRING_ENCODING: usize = 4;
const NS_APPLICATION_ACTIVATE_IGNORING_OTHER_APPS: usize = 1 << 1;
const ACTIVATE_SETTLE_DELAY: Duration = Duration::from_millis(40);

const K_CG_EVENT_SOURCE_STATE_PRIVATE: i32 = -1;
const K_CG_HID_EVENT_TAP: u32 = 0;
const K_CG_EVENT_FLAG_MASK_COMMAND: u64 = 0x0010_0000;
const MACOS_KEYCODE_C: u16 = 0x08;

#[link(name = "objc")]
extern "C" {
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
    fn objc_getClass(name: *const c_char) -> *const c_void;
    fn sel_registerName(name: *const c_char) -> *const c_void;
    fn objc_msgSend();
}

#[link(name = "AppKit", kind = "framework")]
extern "C" {}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(cf: *const c_void);
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceCreate(state_id: i32) -> *mut c_void;
    fn CGEventCreateKeyboardEvent(
        source: *mut c_void,
        virtual_key: u16,
        key_down: bool,
    ) -> *mut c_void;
    fn CGEventSetFlags(event: *mut c_void, flags: u64);
    fn CGEventPost(tap: u32, event: *mut c_void);
}

struct AutoreleasePool(*mut c_void);

impl AutoreleasePool {
    fn new() -> Self {
        Self(unsafe { objc_autoreleasePoolPush() })
    }
}

impl Drop for AutoreleasePool {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { objc_autoreleasePoolPop(self.0) };
        }
    }
}

struct CfGuard(*mut c_void);

impl Drop for CfGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0.cast_const()) };
        }
    }
}

unsafe fn msg_send_ptr_0(receiver: *mut c_void, sel: &CStr) -> *mut c_void {
    let selector = sel_registerName(sel.as_ptr());
    let f: unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void =
        std::mem::transmute(objc_msgSend as *const ());
    f(receiver, selector)
}

unsafe fn msg_send_isize_0(receiver: *mut c_void, sel: &CStr) -> isize {
    let selector = sel_registerName(sel.as_ptr());
    let f: unsafe extern "C" fn(*mut c_void, *const c_void) -> isize =
        std::mem::transmute(objc_msgSend as *const ());
    f(receiver, selector)
}

unsafe fn msg_send_usize_0(receiver: *mut c_void, sel: &CStr) -> usize {
    let selector = sel_registerName(sel.as_ptr());
    let f: unsafe extern "C" fn(*mut c_void, *const c_void) -> usize =
        std::mem::transmute(objc_msgSend as *const ());
    f(receiver, selector)
}

unsafe fn msg_send_ptr_usize(receiver: *mut c_void, sel: &CStr, arg: usize) -> *mut c_void {
    let selector = sel_registerName(sel.as_ptr());
    let f: unsafe extern "C" fn(*mut c_void, *const c_void, usize) -> *mut c_void =
        std::mem::transmute(objc_msgSend as *const ());
    f(receiver, selector, arg)
}

unsafe fn msg_send_ptr_i32(receiver: *mut c_void, sel: &CStr, arg: i32) -> *mut c_void {
    let selector = sel_registerName(sel.as_ptr());
    let f: unsafe extern "C" fn(*mut c_void, *const c_void, i32) -> *mut c_void =
        std::mem::transmute(objc_msgSend as *const ());
    f(receiver, selector, arg)
}

unsafe fn msg_send_ptr_ptr(receiver: *mut c_void, sel: &CStr, arg: *mut c_void) -> *mut c_void {
    let selector = sel_registerName(sel.as_ptr());
    let f: unsafe extern "C" fn(*mut c_void, *const c_void, *mut c_void) -> *mut c_void =
        std::mem::transmute(objc_msgSend as *const ());
    f(receiver, selector, arg)
}

unsafe fn msg_send_void_ptr(receiver: *mut c_void, sel: &CStr, arg: *mut c_void) {
    let selector = sel_registerName(sel.as_ptr());
    let f: unsafe extern "C" fn(*mut c_void, *const c_void, *mut c_void) =
        std::mem::transmute(objc_msgSend as *const ());
    f(receiver, selector, arg);
}

unsafe fn msg_send_bool_ptr(receiver: *mut c_void, sel: &CStr, arg: *mut c_void) -> bool {
    let selector = sel_registerName(sel.as_ptr());
    let f: unsafe extern "C" fn(*mut c_void, *const c_void, *mut c_void) -> i8 =
        std::mem::transmute(objc_msgSend as *const ());
    f(receiver, selector, arg) != 0
}

unsafe fn msg_send_bool_usize(receiver: *mut c_void, sel: &CStr, arg: usize) -> bool {
    let selector = sel_registerName(sel.as_ptr());
    let f: unsafe extern "C" fn(*mut c_void, *const c_void, usize) -> i8 =
        std::mem::transmute(objc_msgSend as *const ());
    f(receiver, selector, arg) != 0
}

unsafe fn msg_send_bool_ptr_ptr(
    receiver: *mut c_void,
    sel: &CStr,
    arg1: *mut c_void,
    arg2: *mut c_void,
) -> bool {
    let selector = sel_registerName(sel.as_ptr());
    let f: unsafe extern "C" fn(*mut c_void, *const c_void, *mut c_void, *mut c_void) -> i8 =
        std::mem::transmute(objc_msgSend as *const ());
    f(receiver, selector, arg1, arg2) != 0
}

unsafe fn general_pasteboard() -> Result<*mut c_void, ClipboardError> {
    let cls = objc_getClass(c"NSPasteboard".as_ptr()).cast_mut();
    if cls.is_null() {
        return Err(ClipboardError::ReadFailed(
            "NSPasteboard class unavailable".to_string(),
        ));
    }
    let pb = msg_send_ptr_0(cls, c"generalPasteboard");
    if pb.is_null() {
        return Err(ClipboardError::ReadFailed(
            "NSPasteboard generalPasteboard returned null".to_string(),
        ));
    }
    Ok(pb)
}

unsafe fn nsstring_from_str(text: &str) -> *mut c_void {
    let cls = objc_getClass(c"NSString".as_ptr()).cast_mut();
    if cls.is_null() {
        return std::ptr::null_mut();
    }
    let alloc = msg_send_ptr_0(cls, c"alloc");
    if alloc.is_null() {
        return std::ptr::null_mut();
    }
    let sel = sel_registerName(c"initWithBytes:length:encoding:".as_ptr());
    let f: unsafe extern "C" fn(
        *mut c_void,
        *const c_void,
        *const c_void,
        usize,
        usize,
    ) -> *mut c_void = std::mem::transmute(objc_msgSend as *const ());
    let initialized = f(
        alloc,
        sel,
        text.as_ptr().cast::<c_void>(),
        text.len(),
        NS_UTF8_STRING_ENCODING,
    );
    if initialized.is_null() {
        return std::ptr::null_mut();
    }
    msg_send_ptr_0(initialized, c"autorelease")
}

unsafe fn nsstring_to_string(ns_str: *mut c_void) -> Option<String> {
    if ns_str.is_null() {
        return None;
    }
    let sel = sel_registerName(c"UTF8String".as_ptr());
    let f: unsafe extern "C" fn(*mut c_void, *const c_void) -> *const c_char =
        std::mem::transmute(objc_msgSend as *const ());
    let c_ptr = f(ns_str, sel);
    if c_ptr.is_null() {
        return None;
    }
    Some(CStr::from_ptr(c_ptr).to_string_lossy().into_owned())
}

unsafe fn nsdata_from_bytes(bytes: &[u8]) -> *mut c_void {
    let cls = objc_getClass(c"NSData".as_ptr()).cast_mut();
    if cls.is_null() {
        return std::ptr::null_mut();
    }
    let sel = sel_registerName(c"dataWithBytes:length:".as_ptr());
    let f: unsafe extern "C" fn(*mut c_void, *const c_void, *const c_void, usize) -> *mut c_void =
        std::mem::transmute(objc_msgSend as *const ());
    let ptr = if bytes.is_empty() {
        std::ptr::null()
    } else {
        bytes.as_ptr().cast::<c_void>()
    };
    f(cls, sel, ptr, bytes.len())
}

unsafe fn nsdata_to_vec(ns_data: *mut c_void, len: usize) -> Vec<u8> {
    if ns_data.is_null() || len == 0 {
        return Vec::new();
    }
    let sel = sel_registerName(c"bytes".as_ptr());
    let f: unsafe extern "C" fn(*mut c_void, *const c_void) -> *const u8 =
        std::mem::transmute(objc_msgSend as *const ());
    let ptr = f(ns_data, sel);
    if ptr.is_null() {
        return Vec::new();
    }
    std::slice::from_raw_parts(ptr, len).to_vec()
}

fn is_lightweight_type(uti: &str) -> bool {
    LIGHTWEIGHT_TYPES.contains(&uti)
}

fn prune_to_lightweight(
    items: &mut Vec<Vec<PasteboardRepresentation>>,
    current: &mut Vec<PasteboardRepresentation>,
) -> usize {
    let mut total = 0usize;
    for item in items.iter_mut() {
        item.retain(|rep| is_lightweight_type(&rep.uti));
        for rep in item.iter() {
            total = total.saturating_add(rep.data.len());
        }
    }
    current.retain(|rep| is_lightweight_type(&rep.uti));
    for rep in current.iter() {
        total = total.saturating_add(rep.data.len());
    }
    total
}

pub(super) fn change_count() -> Result<isize, ClipboardError> {
    let _pool = AutoreleasePool::new();
    unsafe {
        let pb = general_pasteboard()?;
        Ok(msg_send_isize_0(pb, c"changeCount"))
    }
}

pub(super) fn snapshot() -> Result<ClipboardSnapshot, ClipboardError> {
    let _pool = AutoreleasePool::new();
    unsafe {
        let pb = general_pasteboard()?;
        let pb_items = msg_send_ptr_0(pb, c"pasteboardItems");
        if pb_items.is_null() {
            return Ok(ClipboardSnapshot::Empty);
        }
        let item_count = msg_send_usize_0(pb_items, c"count");
        if item_count == 0 {
            return Ok(ClipboardSnapshot::Empty);
        }

        for idx in 0..item_count {
            let item = msg_send_ptr_usize(pb_items, c"objectAtIndex:", idx);
            if item.is_null() {
                continue;
            }
            let types = msg_send_ptr_0(item, c"types");
            if types.is_null() {
                continue;
            }
            let type_count = msg_send_usize_0(types, c"count");
            let mut has_transient = false;
            let mut has_own_restore_marker = false;
            for t_idx in 0..type_count {
                let uti_ns = msg_send_ptr_usize(types, c"objectAtIndex:", t_idx);
                if let Some(uti) = nsstring_to_string(uti_ns) {
                    if uti == PASTEBOARD_TYPE_CONCEALED {
                        return Ok(ClipboardSnapshot::SensitiveSkipped);
                    }
                    if uti == PASTEBOARD_TYPE_TRANSIENT {
                        has_transient = true;
                    }
                    if uti == PASTEBOARD_TYPE_RESTORE_MARKER {
                        has_own_restore_marker = true;
                    }
                }
            }
            if has_transient && !has_own_restore_marker {
                return Ok(ClipboardSnapshot::SensitiveSkipped);
            }
        }

        let mut snapshot_items: Vec<Vec<PasteboardRepresentation>> =
            Vec::with_capacity(item_count);
        let mut total_bytes: usize = 0;
        let mut over_cap = false;

        for idx in 0..item_count {
            let item = msg_send_ptr_usize(pb_items, c"objectAtIndex:", idx);
            if item.is_null() {
                continue;
            }
            let types = msg_send_ptr_0(item, c"types");
            if types.is_null() {
                continue;
            }
            let type_count = msg_send_usize_0(types, c"count");
            let mut item_reps: Vec<PasteboardRepresentation> = Vec::new();

            for t_idx in 0..type_count {
                let uti_ns = msg_send_ptr_usize(types, c"objectAtIndex:", t_idx);
                let Some(uti) = nsstring_to_string(uti_ns) else {
                    continue;
                };
                if uti == PASTEBOARD_TYPE_AUTO_GENERATED
                    || uti == PASTEBOARD_TYPE_TRANSIENT
                    || uti == PASTEBOARD_TYPE_RESTORE_MARKER
                {
                    continue;
                }
                if over_cap && !is_lightweight_type(&uti) {
                    continue;
                }

                let ns_data = msg_send_ptr_ptr(item, c"dataForType:", uti_ns);
                if ns_data.is_null() {
                    continue;
                }
                let len = msg_send_usize_0(ns_data, c"length");

                if !over_cap && total_bytes.saturating_add(len) > MAX_SNAPSHOT_BYTES {
                    over_cap = true;
                    total_bytes = prune_to_lightweight(&mut snapshot_items, &mut item_reps);
                    if !is_lightweight_type(&uti)
                        || total_bytes.saturating_add(len) > MAX_SNAPSHOT_BYTES
                    {
                        continue;
                    }
                } else if over_cap && total_bytes.saturating_add(len) > MAX_SNAPSHOT_BYTES {
                    continue;
                }

                let data = nsdata_to_vec(ns_data, len);
                total_bytes = total_bytes.saturating_add(data.len());
                item_reps.push(PasteboardRepresentation { uti, data });
            }

            if !item_reps.is_empty() {
                snapshot_items.push(item_reps);
            }
        }

        snapshot_items.retain(|reps| !reps.is_empty());
        if snapshot_items.is_empty() {
            if over_cap {
                Ok(ClipboardSnapshot::OversizedSkipped)
            } else {
                Ok(ClipboardSnapshot::Empty)
            }
        } else {
            Ok(ClipboardSnapshot::Items(snapshot_items))
        }
    }
}

pub(super) fn restore(snapshot: ClipboardSnapshot) -> Result<(), ClipboardError> {
    match snapshot {
        ClipboardSnapshot::SensitiveSkipped | ClipboardSnapshot::OversizedSkipped => Ok(()),
        ClipboardSnapshot::Empty => {
            let _pool = AutoreleasePool::new();
            unsafe {
                let pb = general_pasteboard()
                    .map_err(|e| ClipboardError::WriteFailed(e.to_string()))?;
                let _ = msg_send_isize_0(pb, c"clearContents");
            }
            Ok(())
        }
        ClipboardSnapshot::Items(items) => {
            let _pool = AutoreleasePool::new();
            unsafe {
                let pb = general_pasteboard()
                    .map_err(|e| ClipboardError::WriteFailed(e.to_string()))?;
                let _ = msg_send_isize_0(pb, c"clearContents");
                if items.is_empty() {
                    return Ok(());
                }

                let array_cls = objc_getClass(c"NSMutableArray".as_ptr()).cast_mut();
                let item_cls = objc_getClass(c"NSPasteboardItem".as_ptr()).cast_mut();
                if array_cls.is_null() || item_cls.is_null() {
                    return Err(ClipboardError::WriteFailed(
                        "AppKit pasteboard classes unavailable".to_string(),
                    ));
                }

                let objects = msg_send_ptr_usize(array_cls, c"arrayWithCapacity:", items.len());
                if objects.is_null() {
                    return Err(ClipboardError::WriteFailed(
                        "NSMutableArray allocation failed".to_string(),
                    ));
                }

                let transient_uti = nsstring_from_str(PASTEBOARD_TYPE_TRANSIENT);
                let autogen_uti = nsstring_from_str(PASTEBOARD_TYPE_AUTO_GENERATED);
                let restore_marker_uti = nsstring_from_str(PASTEBOARD_TYPE_RESTORE_MARKER);
                let empty_data = nsdata_from_bytes(&[]);

                for item_reps in items {
                    let alloc = msg_send_ptr_0(item_cls, c"alloc");
                    if alloc.is_null() {
                        continue;
                    }
                    let pb_item = msg_send_ptr_0(alloc, c"init");
                    if pb_item.is_null() {
                        continue;
                    }
                    let pb_item = msg_send_ptr_0(pb_item, c"autorelease");

                    for rep in item_reps {
                        let uti_ns = nsstring_from_str(&rep.uti);
                        let data_ns = nsdata_from_bytes(&rep.data);
                        if !uti_ns.is_null() && !data_ns.is_null() {
                            let _ = msg_send_bool_ptr_ptr(
                                pb_item,
                                c"setData:forType:",
                                data_ns,
                                uti_ns,
                            );
                        }
                    }

                    if !empty_data.is_null() {
                        if !transient_uti.is_null() {
                            let _ = msg_send_bool_ptr_ptr(
                                pb_item,
                                c"setData:forType:",
                                empty_data,
                                transient_uti,
                            );
                        }
                        if !autogen_uti.is_null() {
                            let _ = msg_send_bool_ptr_ptr(
                                pb_item,
                                c"setData:forType:",
                                empty_data,
                                autogen_uti,
                            );
                        }
                        if !restore_marker_uti.is_null() {
                            let _ = msg_send_bool_ptr_ptr(
                                pb_item,
                                c"setData:forType:",
                                empty_data,
                                restore_marker_uti,
                            );
                        }
                    }

                    msg_send_void_ptr(objects, c"addObject:", pb_item);
                }

                let ok = msg_send_bool_ptr(pb, c"writeObjects:", objects);
                if !ok {
                    return Err(ClipboardError::WriteFailed(
                        "NSPasteboard writeObjects returned NO".to_string(),
                    ));
                }
                Ok(())
            }
        }
    }
}

pub(super) fn read_text() -> Result<Option<String>, ClipboardError> {
    let _pool = AutoreleasePool::new();
    unsafe {
        let pb = general_pasteboard()?;
        let uti = nsstring_from_str(PASTEBOARD_TYPE_UTF8_PLAIN_TEXT);
        if uti.is_null() {
            return Err(ClipboardError::ReadFailed(
                "failed to construct NSString UTI".to_string(),
            ));
        }
        let ns_data = msg_send_ptr_ptr(pb, c"dataForType:", uti);
        if ns_data.is_null() {
            return Ok(None);
        }
        let len = msg_send_usize_0(ns_data, c"length");
        if len == 0 {
            return Ok(None);
        }
        let bytes = nsdata_to_vec(ns_data, len);
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if text.is_empty() {
            Ok(None)
        } else {
            Ok(Some(text))
        }
    }
}

fn activate_target_app(pid: i32) {
    let _pool = AutoreleasePool::new();
    unsafe {
        let cls = objc_getClass(c"NSRunningApplication".as_ptr()).cast_mut();
        if cls.is_null() {
            return;
        }
        let app = msg_send_ptr_i32(cls, c"runningApplicationWithProcessIdentifier:", pid);
        if app.is_null() {
            return;
        }
        let _ = msg_send_bool_usize(
            app,
            c"activateWithOptions:",
            NS_APPLICATION_ACTIVATE_IGNORING_OTHER_APPS,
        );
    }
    thread::sleep(ACTIVATE_SETTLE_DELAY);
}

pub(super) fn simulate_copy(target_pid: Option<i32>) -> Result<(), ClipboardError> {
    if !crate::os::selection_monitor::is_accessibility_trusted() {
        return Err(ClipboardError::AccessibilityDenied);
    }

    let self_pid = std::process::id() as i32;
    if let Some(pid) = target_pid.filter(|&pid| pid > 0 && pid != self_pid) {
        activate_target_app(pid);
    }

    unsafe {
        let source = CfGuard(CGEventSourceCreate(K_CG_EVENT_SOURCE_STATE_PRIVATE));
        if source.0.is_null() {
            return Err(ClipboardError::SimulateCopyFailed(
                "CGEventSourceCreate returned null".to_string(),
            ));
        }

        let key_down = CfGuard(CGEventCreateKeyboardEvent(source.0, MACOS_KEYCODE_C, true));
        let key_up = CfGuard(CGEventCreateKeyboardEvent(source.0, MACOS_KEYCODE_C, false));
        if key_down.0.is_null() || key_up.0.is_null() {
            return Err(ClipboardError::SimulateCopyFailed(
                "CGEventCreateKeyboardEvent returned null".to_string(),
            ));
        }

        CGEventSetFlags(key_down.0, K_CG_EVENT_FLAG_MASK_COMMAND);
        CGEventSetFlags(key_up.0, K_CG_EVENT_FLAG_MASK_COMMAND);

        CGEventPost(K_CG_HID_EVENT_TAP, key_down.0);
        CGEventPost(K_CG_HID_EVENT_TAP, key_up.0);
    }

    Ok(())
}
