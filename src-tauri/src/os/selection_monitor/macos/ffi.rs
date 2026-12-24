use std::ffi::{c_char, c_void, CStr};

pub(super) type CFTypeRef = *const c_void;
pub(super) type CFStringRef = *const c_void;
pub(super) type CFArrayRef = *const c_void;
pub(super) type CFDictionaryRef = *const c_void;
pub(super) type CFNumberRef = *const c_void;
pub(super) type CFAllocatorRef = *const c_void;
pub(super) type CFMachPortRef = *mut c_void;
pub(super) type CFRunLoopSourceRef = *mut c_void;
pub(super) type CFRunLoopRef = *mut c_void;
pub(super) type CFRunLoopMode = CFStringRef;
pub(super) type CFIndex = isize;
pub(super) type CFTypeID = usize;
pub(super) type CFStringEncoding = u32;
pub(super) type CFNumberType = CFIndex;

pub(super) type AXUIElementRef = CFTypeRef;
pub(super) type AXValueRef = CFTypeRef;
pub(super) type AXError = i32;
pub(super) type AXValueType = u32;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct CFRange {
    pub(super) location: CFIndex,
    pub(super) length: CFIndex,
}

pub(super) type CGEventRef = *mut c_void;
pub(super) type CGEventTapProxy = *mut c_void;
pub(super) type CGEventMask = u64;
pub(super) type CGEventType = u32;
pub(super) type CGEventField = u32;
pub(super) type CGEventTapLocation = u32;
pub(super) type CGEventTapPlacement = u32;
pub(super) type CGEventTapOptions = u32;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(super) struct CGPoint {
    pub(super) x: f64,
    pub(super) y: f64,
}

pub(super) type CGEventTapCallBack = unsafe extern "C" fn(
    proxy: CGEventTapProxy,
    event_type: CGEventType,
    event: CGEventRef,
    user_info: *mut c_void,
) -> CGEventRef;

pub(super) const K_CF_STRING_ENCODING_UTF8: CFStringEncoding = 0x0800_0100;
pub(super) const K_CF_NUMBER_SINT32_TYPE: CFNumberType = 3;
pub(super) const K_CF_NUMBER_SINT64_TYPE: CFNumberType = 4;
pub(super) const K_AX_ERROR_SUCCESS: AXError = 0;
pub(super) const K_AX_VALUE_CF_RANGE_TYPE: AXValueType = 4;

pub(super) const K_CG_WINDOW_LIST_OPTION_ON_SCREEN_ONLY: u32 = 1 << 0;
pub(super) const K_CG_WINDOW_LIST_EXCLUDE_DESKTOP_ELEMENTS: u32 = 1 << 4;

pub(super) const K_CG_SESSION_EVENT_TAP: CGEventTapLocation = 1;
pub(super) const K_CG_HEAD_INSERT_EVENT_TAP: CGEventTapPlacement = 0;
pub(super) const K_CG_EVENT_TAP_OPTION_DEFAULT: CGEventTapOptions = 0x0000_0000;

pub(super) const K_CG_EVENT_LEFT_MOUSE_DOWN: CGEventType = 1;
pub(super) const K_CG_EVENT_LEFT_MOUSE_UP: CGEventType = 2;
pub(super) const K_CG_EVENT_RIGHT_MOUSE_DOWN: CGEventType = 3;
pub(super) const K_CG_EVENT_MOUSE_MOVED: CGEventType = 5;
pub(super) const K_CG_EVENT_LEFT_MOUSE_DRAGGED: CGEventType = 6;
pub(super) const K_CG_EVENT_KEY_DOWN: CGEventType = 10;
pub(super) const K_CG_EVENT_SCROLL_WHEEL: CGEventType = 22;
pub(super) const K_CG_KEYBOARD_EVENT_KEYCODE: u32 = 9;
pub(super) const MACOS_KEYCODE_ESCAPE: i64 = 53;
pub(super) const K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT: CGEventType = 0xFFFF_FFFE;
pub(super) const K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT: CGEventType = 0xFFFF_FFFF;

pub(super) const K_CG_MOUSE_EVENT_CLICK_STATE: CGEventField = 1;

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    #[link_name = "kCFRunLoopCommonModes"]
    pub(super) static K_CF_RUN_LOOP_COMMON_MODES: CFRunLoopMode;
    #[link_name = "kCFBooleanTrue"]
    pub(super) static K_CF_BOOLEAN_TRUE: CFTypeRef;
    #[link_name = "kCFTypeDictionaryKeyCallBacks"]
    static K_CF_TYPE_DICTIONARY_KEY_CALL_BACKS: c_void;
    #[link_name = "kCFTypeDictionaryValueCallBacks"]
    static K_CF_TYPE_DICTIONARY_VALUE_CALL_BACKS: c_void;

    pub(super) fn CFDictionaryCreate(
        allocator: CFAllocatorRef,
        keys: *const CFTypeRef,
        values: *const CFTypeRef,
        num_values: CFIndex,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> CFDictionaryRef;

    pub(super) fn CFRelease(cf: CFTypeRef);
    pub(super) fn CFGetTypeID(cf: CFTypeRef) -> CFTypeID;
    pub(super) fn CFStringGetTypeID() -> CFTypeID;
    pub(super) fn CFNumberGetTypeID() -> CFTypeID;
    pub(super) fn CFArrayGetTypeID() -> CFTypeID;
    pub(super) fn CFNumberGetValue(
        number: CFNumberRef,
        the_type: CFNumberType,
        value_ptr: *mut c_void,
    ) -> u8;
    pub(super) fn CFArrayGetCount(the_array: CFArrayRef) -> CFIndex;
    pub(super) fn CFArrayGetValueAtIndex(the_array: CFArrayRef, idx: CFIndex) -> CFTypeRef;
    pub(super) fn CFDictionaryGetValue(the_dict: CFDictionaryRef, key: CFTypeRef) -> CFTypeRef;
    pub(super) fn CFStringCreateWithBytes(
        alloc: CFAllocatorRef,
        bytes: *const u8,
        num_bytes: CFIndex,
        encoding: CFStringEncoding,
        is_external_representation: u8,
    ) -> CFStringRef;
    pub(super) fn CFStringGetLength(the_string: CFStringRef) -> CFIndex;
    pub(super) fn CFStringGetMaximumSizeForEncoding(
        length: CFIndex,
        encoding: CFStringEncoding,
    ) -> CFIndex;
    pub(super) fn CFStringGetCString(
        the_string: CFStringRef,
        buffer: *mut c_char,
        buffer_size: CFIndex,
        encoding: CFStringEncoding,
    ) -> u8;
    pub(super) fn CFMachPortCreateRunLoopSource(
        allocator: CFAllocatorRef,
        port: CFMachPortRef,
        order: CFIndex,
    ) -> CFRunLoopSourceRef;
    pub(super) fn CFMachPortInvalidate(port: CFMachPortRef);
    pub(super) fn CFRunLoopGetCurrent() -> CFRunLoopRef;
    pub(super) fn CFRunLoopAddSource(
        rl: CFRunLoopRef,
        source: CFRunLoopSourceRef,
        mode: CFRunLoopMode,
    );
    pub(super) fn CFRunLoopRemoveSource(
        rl: CFRunLoopRef,
        source: CFRunLoopSourceRef,
        mode: CFRunLoopMode,
    );
    pub(super) fn CFRunLoopRun();
    pub(super) fn CFRunLoopStop(rl: CFRunLoopRef);
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    #[link_name = "kAXTrustedCheckOptionPrompt"]
    static K_AX_TRUSTED_CHECK_OPTION_PROMPT: CFStringRef;
    pub(super) fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> u8;
    pub(super) fn AXUIElementCreateSystemWide() -> AXUIElementRef;
    pub(super) fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
    pub(super) fn AXUIElementSetMessagingTimeout(
        element: AXUIElementRef,
        timeout_in_seconds: f32,
    ) -> AXError;
    pub(super) fn AXUIElementCopyAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: *mut CFTypeRef,
    ) -> AXError;
    pub(super) fn AXUIElementSetAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: CFTypeRef,
    ) -> AXError;
    pub(super) fn AXUIElementCopyParameterizedAttributeValue(
        element: AXUIElementRef,
        parameterized_attribute: CFStringRef,
        parameter: CFTypeRef,
        result: *mut CFTypeRef,
    ) -> AXError;
    pub(super) fn AXUIElementCopyElementAtPosition(
        application: AXUIElementRef,
        x: f32,
        y: f32,
        element: *mut AXUIElementRef,
    ) -> AXError;
    pub(super) fn AXTextMarkerRangeGetTypeID() -> CFTypeID;
    pub(super) fn AXTextMarkerRangeCopyStartMarker(text_marker_range: CFTypeRef) -> CFTypeRef;
    pub(super) fn AXValueCreate(the_type: AXValueType, value_ptr: *const c_void) -> AXValueRef;
    pub(super) fn AXValueGetValue(
        value: AXValueRef,
        the_type: AXValueType,
        value_ptr: *mut c_void,
    ) -> u8;
    pub(super) fn AXValueGetTypeID() -> CFTypeID;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    pub(super) fn CGWindowListCopyWindowInfo(option: u32, relative_to_window: u32) -> CFArrayRef;
    pub(super) fn CGEventTapCreate(
        tap: CGEventTapLocation,
        place: CGEventTapPlacement,
        options: CGEventTapOptions,
        events_of_interest: CGEventMask,
        callback: CGEventTapCallBack,
        user_info: *mut c_void,
    ) -> CFMachPortRef;
    pub(super) fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
    pub(super) fn CGEventGetLocation(event: CGEventRef) -> CGPoint;
    pub(super) fn CGEventGetIntegerValueField(event: CGEventRef, field: CGEventField) -> i64;
}

pub(super) struct CfGuard(pub(super) CFTypeRef);

impl Drop for CfGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CFRelease(self.0);
            }
        }
    }
}

pub(super) fn create_cfstring(text: &str) -> CfGuard {
    let ptr = unsafe {
        CFStringCreateWithBytes(
            std::ptr::null(),
            text.as_ptr(),
            text.len() as CFIndex,
            K_CF_STRING_ENCODING_UTF8,
            0,
        )
    };
    CfGuard(ptr)
}

pub(super) fn cfstring_to_string(cf_str: CFStringRef) -> Option<String> {
    if cf_str.is_null() {
        return None;
    }
    let utf16_len = unsafe { CFStringGetLength(cf_str) };
    if utf16_len <= 0 {
        return Some(String::new());
    }
    let max_size =
        unsafe { CFStringGetMaximumSizeForEncoding(utf16_len, K_CF_STRING_ENCODING_UTF8) }
            .saturating_add(1);
    if max_size <= 0 {
        return None;
    }
    let mut buf = vec![0u8; max_size as usize];
    let ok = unsafe {
        CFStringGetCString(
            cf_str,
            buf.as_mut_ptr().cast::<c_char>(),
            max_size,
            K_CF_STRING_ENCODING_UTF8,
        )
    };
    if ok == 0 {
        return None;
    }
    CStr::from_bytes_until_nul(&buf)
        .ok()
        .and_then(|cstr| cstr.to_str().ok())
        .map(str::to_owned)
}

pub fn is_accessibility_trusted() -> bool {
    unsafe { AXIsProcessTrusted() != 0 }
}

pub fn request_accessibility_permission_prompt() -> bool {
    unsafe {
        let keys = [K_AX_TRUSTED_CHECK_OPTION_PROMPT];
        let values = [K_CF_BOOLEAN_TRUE];
        let options = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            &K_CF_TYPE_DICTIONARY_KEY_CALL_BACKS as *const c_void,
            &K_CF_TYPE_DICTIONARY_VALUE_CALL_BACKS as *const c_void,
        );
        if options.is_null() {
            return AXIsProcessTrusted() != 0;
        }
        let _guard = CfGuard(options);
        AXIsProcessTrustedWithOptions(options) != 0
    }
}

pub(super) struct FrontmostWindowOwner {
    pub(super) pid: Option<i32>,
    pub(super) owner_name: Option<String>,
}

pub(super) fn bundle_id_for_pid(pid: i32) -> Option<String> {
    extern "C" {
        fn objc_getClass(name: *const c_char) -> *const c_void;
        fn sel_registerName(name: *const c_char) -> *const c_void;
        fn objc_msgSend();
    }
    unsafe {
        let cls = objc_getClass(c"NSRunningApplication".as_ptr());
        if cls.is_null() {
            return None;
        }
        let sel_with_pid = sel_registerName(c"runningApplicationWithProcessIdentifier:".as_ptr());
        let fn_with_pid: unsafe extern "C" fn(*const c_void, *const c_void, i32) -> *const c_void =
            std::mem::transmute(objc_msgSend as *const ());
        let app = fn_with_pid(cls, sel_with_pid, pid);
        if app.is_null() {
            return None;
        }
        let sel_bundle = sel_registerName(c"bundleIdentifier".as_ptr());
        let fn_bundle: unsafe extern "C" fn(*const c_void, *const c_void) -> *const c_void =
            std::mem::transmute(objc_msgSend as *const ());
        let ns_str = fn_bundle(app, sel_bundle);
        if ns_str.is_null() {
            return None;
        }
        let sel_utf8 = sel_registerName(c"UTF8String".as_ptr());
        let fn_utf8: unsafe extern "C" fn(*const c_void, *const c_void) -> *const c_char =
            std::mem::transmute(objc_msgSend as *const ());
        let c_ptr = fn_utf8(ns_str, sel_utf8);
        if c_ptr.is_null() {
            return None;
        }
        Some(CStr::from_ptr(c_ptr).to_string_lossy().into_owned())
    }
}

pub(in super::super) fn frontmost_app_identity_macos() -> (Option<String>, Option<String>) {
    let owner = inspect_topmost_window_owner();
    let bundle_id = owner.pid.and_then(bundle_id_for_pid);
    (owner.owner_name, bundle_id)
}

pub(super) fn inspect_topmost_window_owner() -> FrontmostWindowOwner {
    let options = K_CG_WINDOW_LIST_OPTION_ON_SCREEN_ONLY
        | K_CG_WINDOW_LIST_EXCLUDE_DESKTOP_ELEMENTS;
    let list_raw = unsafe { CGWindowListCopyWindowInfo(options, 0) };
    if list_raw.is_null() {
        return FrontmostWindowOwner {
            pid: None,
            owner_name: None,
        };
    }
    let list_guard = CfGuard(list_raw);
    let count = unsafe { CFArrayGetCount(list_guard.0) };

    let key_layer = create_cfstring("kCGWindowLayer");
    let key_pid = create_cfstring("kCGWindowOwnerPID");
    let key_owner = create_cfstring("kCGWindowOwnerName");
    if key_layer.0.is_null() || key_pid.0.is_null() || key_owner.0.is_null() {
        return FrontmostWindowOwner {
            pid: None,
            owner_name: None,
        };
    }

    for idx in 0..count {
        let dict = unsafe { CFArrayGetValueAtIndex(list_guard.0, idx) };
        if dict.is_null() {
            continue;
        }
        let layer_ref = unsafe { CFDictionaryGetValue(dict, key_layer.0) };
        if layer_ref.is_null() || unsafe { CFGetTypeID(layer_ref) != CFNumberGetTypeID() } {
            continue;
        }
        let mut layer: i32 = -1;
        let layer_ok = unsafe {
            CFNumberGetValue(
                layer_ref,
                K_CF_NUMBER_SINT32_TYPE,
                (&mut layer as *mut i32).cast::<c_void>(),
            )
        };
        if layer_ok == 0 || layer != 0 {
            continue;
        }

        let mut pid: Option<i32> = None;
        let pid_ref = unsafe { CFDictionaryGetValue(dict, key_pid.0) };
        if !pid_ref.is_null() && unsafe { CFGetTypeID(pid_ref) == CFNumberGetTypeID() } {
            let mut raw_pid: i32 = 0;
            let pid_ok = unsafe {
                CFNumberGetValue(
                    pid_ref,
                    K_CF_NUMBER_SINT32_TYPE,
                    (&mut raw_pid as *mut i32).cast::<c_void>(),
                )
            };
            if pid_ok != 0 && raw_pid > 0 {
                pid = Some(raw_pid);
            }
        }

        let mut owner_name: Option<String> = None;
        let owner_ref = unsafe { CFDictionaryGetValue(dict, key_owner.0) };
        if !owner_ref.is_null() && unsafe { CFGetTypeID(owner_ref) == CFStringGetTypeID() } {
            owner_name = cfstring_to_string(owner_ref);
        }

        return FrontmostWindowOwner { pid, owner_name };
    }

    FrontmostWindowOwner {
        pid: None,
        owner_name: None,
    }
}
