//! Local reminders for Housewright (D-18, D-62, D-234).
//!
//! All the work happens in the native halves of this plugin. On Android
//! (`android/`, Kotlin): AlarmManager alarms post notifications with Done
//! and Reschedule buttons, a broadcast receiver records Done through the
//! core over JNI without opening the app, and a boot receiver reschedules
//! everything after a restart or an app update. On iOS (`ios/`, Swift):
//! UNUserNotificationCenter holds the nearest reminders (iOS keeps at most
//! 64), the notification delegate records Done through the core over a C
//! bridge, and the plan is refilled whenever the app runs. The commands
//! (`sync`, `test`, `pending`, and the standard permission commands) go
//! straight from JavaScript to the native code; this crate only registers
//! it. On desktop the plugin does nothing.

use tauri::{
    Runtime,
    plugin::{Builder, TauriPlugin},
};

#[cfg(target_os = "ios")]
mod ios;
#[cfg(target_os = "ios")]
pub use ios::{CoreBridge, set_core_bridge};

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_reminders);

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("reminders")
        .setup(|_app, _api| {
            #[cfg(target_os = "android")]
            _api.register_android_plugin("app.housewright.reminders", "RemindersPlugin")?;
            #[cfg(target_os = "ios")]
            {
                use tauri::Manager;
                let handle = _api.register_ios_plugin(init_plugin_reminders)?;
                _app.manage(ios::Handle(handle));
            }
            Ok(())
        })
        .on_event(|_app, _event| {
            // A sticker's link (housewright://item/<id>) reaches the app as
            // an "opened" event on iOS; the Swift side checks it and keeps
            // it for `pending`, as the Android side does with its intent.
            #[cfg(target_os = "ios")]
            ios::on_event(_app, _event);
        })
        .build()
}
