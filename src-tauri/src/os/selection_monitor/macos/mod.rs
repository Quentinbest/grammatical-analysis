mod ax;
mod ffi;
mod tap;

pub use ax::read_ax_selected_text;
pub(super) use ffi::frontmost_app_identity_macos;
pub use ffi::{is_accessibility_trusted, request_accessibility_permission_prompt};
pub use tap::start_selection_monitor;
