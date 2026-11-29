//! The C bridge for the reminders plugin's Swift code (D-234). It lets the
//! notification delegate record "Done", and the plugin plan reminders, with
//! no WebView, through the same command surface as the interface: the iOS
//! twin of `android.rs`.

use std::ffi::{CStr, CString, c_char};
use std::path::PathBuf;

use serde_json::{Value, json};

fn text(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: the Swift side passes NUL-terminated UTF-8 C strings that
    // stay alive for the duration of the call.
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

extern "C" fn set_db_path(path: *const c_char) {
    let p = text(path);
    if !p.is_empty() {
        crate::core::set_db_path(PathBuf::from(p));
    }
}

/// `call(dbPath, cmd, argsJson)`: JSON `{"ok": ...}` or `{"error": ...}`.
extern "C" fn call(path: *const c_char, cmd: *const c_char, args: *const c_char) -> *mut c_char {
    let path = PathBuf::from(text(path));
    crate::core::set_db_path(path.clone());
    let cmd = text(cmd);
    let args = text(args);
    let out = match serde_json::from_str::<Value>(if args.is_empty() { "null" } else { &args }) {
        Ok(a) => match crate::core::native_call(&path, &cmd, a) {
            Ok(v) => json!({ "ok": v }),
            Err(e) => json!({ "error": e }),
        },
        Err(e) => json!({ "error": { "code": "invalid", "message": e.to_string() } }),
    };
    log::info!(
        "native {cmd}: {}",
        if out.get("ok").is_some() {
            "ok"
        } else {
            "error"
        }
    );
    // JSON text never contains a NUL byte.
    CString::new(out.to_string())
        .map(CString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}

extern "C" fn free(s: *mut c_char) {
    if !s.is_null() {
        // SAFETY: `s` came from `CString::into_raw` in `call` above, and
        // the Swift side frees each result exactly once.
        drop(unsafe { CString::from_raw(s) });
    }
}

/// Hand the core to the plugin before Tauri starts (see the plugin's
/// `ios.rs`).
pub fn connect() {
    tauri_plugin_reminders::set_core_bridge(tauri_plugin_reminders::CoreBridge {
        set_db_path,
        call,
        free,
    });
}
