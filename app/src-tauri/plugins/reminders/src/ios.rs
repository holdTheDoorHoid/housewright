//! The iOS half's link to the Rust core and to opened links.
//!
//! The Swift code records Done from a notification, and plans reminders,
//! through the same command surface the interface uses. It reaches the core
//! through three C functions the app hands over before Tauri starts
//! ([`set_core_bridge`]), so the plugin's Swift package never links against
//! the app's symbols (and its unit tests build on their own).

use std::ffi::c_char;

use tauri::{Manager, Runtime, plugin::PluginHandle};

/// The app's core, as C functions (see `app/src-tauri/src/ios.rs`).
#[derive(Clone, Copy)]
pub struct CoreBridge {
    /// Where the database is; the Swift side passes the app's folder.
    pub set_db_path: extern "C" fn(*const c_char),
    /// `call(db_path, cmd, args_json)`: `{"ok": ...}` or `{"error": ...}`,
    /// as a string the caller frees with `free`.
    pub call: extern "C" fn(*const c_char, *const c_char, *const c_char) -> *mut c_char,
    pub free: extern "C" fn(*mut c_char),
}

unsafe extern "C" {
    // In the Swift package (`ios/Sources/RemindersPlugin.swift`).
    fn housewright_reminders_set_core(
        set_db_path: extern "C" fn(*const c_char),
        call: extern "C" fn(*const c_char, *const c_char, *const c_char) -> *mut c_char,
        free: extern "C" fn(*mut c_char),
    );
}

/// Give the Swift side the core. Call it before building the Tauri app, so
/// the plugin can plan reminders (and record a Done the system woke the app
/// for) as soon as it starts.
pub fn set_core_bridge(bridge: CoreBridge) {
    // SAFETY: the Swift function only stores the three pointers, which are
    // plain `extern "C"` functions that live for the whole process.
    unsafe { housewright_reminders_set_core(bridge.set_db_path, bridge.call, bridge.free) };
}

pub(crate) struct Handle<R: Runtime>(pub PluginHandle<R>);

pub(crate) fn on_event<R: Runtime>(app: &tauri::AppHandle<R>, event: &tauri::RunEvent) {
    let tauri::RunEvent::Opened { urls } = event else {
        return;
    };
    let Some(h) = app.try_state::<Handle<R>>() else {
        return;
    };
    for url in urls {
        let args = serde_json::json!({ "url": url.as_str() });
        if let Err(e) =
            h.0.run_mobile_plugin::<serde_json::Value>("captureLink", args)
        {
            log::warn!("could not pass on an opened link: {e}");
        }
    }
}
