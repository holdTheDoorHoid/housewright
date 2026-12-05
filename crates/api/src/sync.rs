//! Sync commands (Phase 6). The platform gives the [`Api`] a transport
//! ([`Api::set_transport`]); without one, sync shows as unavailable and
//! the app stays local-only, which is also the default (D-11).

use housewright_core::model::Role;
use housewright_core::store::{DeviceKey, DeviceKeyBytes};
use housewright_sync::{
    DeviceInfo, DeviceKeyOutcome, InviteOut, Invitee, PairState, SyncClient, SyncError, SyncReport,
    Transport,
};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::*;

impl From<SyncError> for ApiError {
    fn from(e: SyncError) -> Self {
        ApiError {
            code: e.code().to_string(),
            message: e.plain(),
        }
    }
}

/// Commands under `sync_`.
pub const SYNC_COMMANDS: &[&str] = &[
    "sync_status",
    "sync_check_server",
    "sync_setup",
    "sync_confirm_recovery",
    "sync_now",
    "sync_step",
    "sync_devices",
    "sync_invite",
    "sync_invite_poll",
    "sync_invite_confirm",
    "sync_invite_cancel",
    "sync_join",
    "sync_join_poll",
    "sync_join_confirm",
    "sync_restore",
    "sync_remove_device",
    "sync_set_bridge",
    "sync_new_recovery_key",
    "sync_stop",
    "sync_dismiss_notices",
    "sync_move_server",
];

/// These work before a household exists on this device.
const BEFORE_INIT: &[&str] = &[
    "sync_status",
    "sync_check_server",
    "sync_join",
    "sync_join_poll",
    "sync_join_confirm",
    "sync_restore",
];

#[derive(Serialize)]
pub struct SyncStatusOut {
    /// This build can sync (it has a network transport).
    pub available: bool,
    pub enabled: bool,
    pub server: Option<String>,
    pub role: Option<String>,
    pub last_sync: Option<String>,
    pub last_error: Option<String>,
    pub last_error_code: Option<String>,
    /// Plain words when this device's clock looks wrong.
    pub clock_warning: Option<String>,
    pub clock_ahead: bool,
    pub removed: bool,
    pub pending_changes: u64,
    pub recovery_confirmed: bool,
    pub refused: u64,
    /// Changes to the household's devices made elsewhere (M3).
    pub notices: Vec<NoticeOut>,
    /// Plain words when something needs attention (a hidden or forked
    /// device list, changes too big to send, batches too big to fetch).
    pub warnings: Vec<String>,
    /// Sync is set up, but this device's sealed keys wait for its own key
    /// storage (the phone was not unlocked since it started; SH-1).
    pub key_waiting: bool,
    /// This database came from a backup or another phone, so sync was
    /// turned off here (SH-1). Shown until the person says OK.
    pub moved_copy: Option<MovedCopyOut>,
}

#[derive(Serialize)]
pub struct MovedCopyOut {
    pub text: String,
    /// The server the other device synced with, when known.
    pub server: Option<String>,
    pub at: Option<String>,
}

#[derive(Serialize)]
pub struct NoticeOut {
    pub at: Option<String>,
    pub text: String,
}

/// `sync_step`'s optional arguments (D-316).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SyncStepArgs {
    /// A step while the app is closed: time-limited, no work after a sync.
    #[serde(default)]
    background: bool,
    /// The time the whole background step may take, in milliseconds
    /// (`housewright_sync::BACKGROUND_ALLOWANCE_MIN_MS` to `_MAX_MS`).
    allowance_ms: Option<u64>,
}

#[derive(Deserialize)]
struct ServerArgs {
    server: String,
}

#[derive(Deserialize)]
struct SetupArgs {
    server: String,
    device_name: String,
    #[serde(default)]
    registration_token: Option<String>,
}

#[derive(Serialize)]
struct KeyOut {
    /// Shown once. Not stored anywhere on the device.
    recovery_key: String,
    status: SyncStatusOut,
}

#[derive(Deserialize)]
struct InviteArgs {
    /// `device` (another device of mine), `person`, or `home_assistant`.
    who: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    role: Option<Role>,
}

#[derive(Serialize)]
struct InviteResult {
    #[serde(flatten)]
    invite: InviteOut,
    qr_svg: String,
    expires: String,
}

#[derive(Deserialize)]
struct ConfirmArgs {
    matches: bool,
}

#[derive(Deserialize)]
struct JoinArgs {
    /// The server address and code typed separately, or `code` may hold
    /// the whole QR text (then `server` may be empty).
    #[serde(default)]
    server: String,
    code: String,
    device_name: String,
}

#[derive(Deserialize)]
struct RemoveArgs {
    id: String,
    #[serde(default)]
    recovery_key: Option<String>,
}

#[derive(Deserialize)]
struct KeyArgs {
    #[serde(default)]
    recovery_key: String,
}

#[derive(Deserialize)]
struct RestoreArgs {
    server: String,
    recovery_key: String,
    device_name: String,
}

#[derive(Serialize)]
struct SyncNowOut {
    report: SyncReport,
    status: SyncStatusOut,
}

#[derive(Serialize)]
struct SyncStepOut {
    /// Nothing is left to do: stop calling `sync_step`.
    done: bool,
    report: SyncReport,
    status: SyncStatusOut,
    /// Problem reports and job updates this step brought in from links:
    /// the app then re-plans reminders, so the alert (D-327) goes out.
    new_reports: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetBridgeArgs {
    id: String,
    bridge: bool,
}

#[derive(Serialize)]
struct DeviceOut {
    #[serde(flatten)]
    d: DeviceInfo,
    added: Option<String>,
    last_seen: Option<String>,
    /// The device is the Home Assistant bridge (D-117).
    home_assistant: bool,
}

fn unavailable() -> ApiError {
    ApiError {
        code: "unavailable".into(),
        message: "This version of the app cannot sync.".into(),
    }
}

fn ts(ms: Option<u64>) -> Option<String> {
    ms.and_then(|m| Timestamp::from_millisecond(m as i64).ok())
        .map(|t| t.to_string())
}

impl Api {
    /// Give the API a way to reach a sync server (native HTTP on Android
    /// and desktop; synchronous XHR in the web worker).
    pub fn set_transport(&mut self, t: Box<dyn Transport>) {
        self.sync = Some(SyncClient::new(t));
    }

    /// The sync client, when the platform gave a transport.
    pub fn sync_client(&self) -> Option<&SyncClient> {
        self.sync.as_ref()
    }

    /// The platform's device-local key (SH-1), handed over when the store
    /// is opened and again whenever the platform gets it. With a key: seal
    /// what an earlier build left plain, or notice a copy from another
    /// device. A "not now" never replaces a key already given.
    pub fn set_device_key(&mut self, key: DeviceKey) -> Result<DeviceKeyOutcome, ApiError> {
        if matches!(key, DeviceKey::NotNow) && self.store.device_key().key().is_some() {
            return Ok(DeviceKeyOutcome::Nothing);
        }
        self.store.set_device_key(key);
        Ok(SyncClient::settle_device_key(&self.store)?)
    }

    pub(crate) fn sync_status(&self) -> Result<SyncStatusOut, ApiError> {
        let cfg = SyncClient::config(&self.store)?;
        let moved = if cfg.is_none() {
            housewright_sync::moved_copy(&self.store).ok().flatten()
        } else {
            None
        };
        let st = match &self.sync {
            Some(c) => c.status(&self.store)?,
            None => Default::default(),
        };
        let clock_warning = st.clock_offset_ms.filter(|o| o.unsigned_abs() > 5 * 60_000).map(|o| {
            format!(
                "This device's clock looks wrong: it is {} minutes {} the sync server's. Set the date and time automatically in this device's settings.",
                o.unsigned_abs() / 60_000,
                if o > 0 { "behind" } else { "ahead of" }
            )
        });
        Ok(SyncStatusOut {
            available: self.sync.is_some(),
            enabled: cfg.is_some(),
            server: cfg.as_ref().map(|c| c.server.clone()),
            role: cfg.as_ref().map(|c| c.role.as_str().to_string()),
            last_sync: ts(st.last_sync_ms),
            last_error: st.last_error,
            last_error_code: st.last_error_code,
            clock_warning,
            clock_ahead: st.clock_ahead,
            removed: st.removed,
            pending_changes: if cfg.is_some() {
                SyncClient::pending_count(&self.store)?
            } else {
                0
            },
            recovery_confirmed: st.recovery_confirmed,
            refused: st.rejected_batches + st.refused_future_ops,
            notices: st
                .notices
                .iter()
                .map(|n| NoticeOut {
                    at: ts(Some(n.at_ms)),
                    text: n.text.clone(),
                })
                .collect(),
            warnings: {
                let mut w = Vec::new();
                if st.fork {
                    w.push("The sync server showed this device a different history of the household's devices than another device saw. Changes made here are kept on this device until you press OK below. Check who runs the server.".to_string());
                }
                if st.unsent_too_large > 0 {
                    w.push(format!(
                        "{} change(s) were too large to send and stay on this device only.",
                        st.unsent_too_large
                    ));
                }
                if !st.missing_from.is_empty() {
                    w.push(format!(
                        "Some changes from {} are missing on the sync server. Later changes from that device wait here until they arrive. Open Housewright on that device so it syncs and sends them again. If this does not clear within a day, the server may be hiding changes (for example a device removal): check who runs it, and look at the device list on an owner's device.",
                        st.missing_from.join(", ")
                    ));
                }
                if st.waiting_for_repair {
                    w.push("The sync server was restored from an older copy. Changes made here are kept on this device until an owner's device syncs and repairs it: open Housewright on an owner's device.".to_string());
                }
                if st.bad_claims > 0 {
                    w.push(format!(
                        "{} change batch(es) from another device named a household device list that could not be checked. They were applied as usual; if this keeps happening, a device may be misbehaving.",
                        st.bad_claims
                    ));
                }
                if st.skipped_too_large > 0 {
                    w.push(format!(
                        "{} batch(es) on the server were too large to fetch and were skipped.",
                        st.skipped_too_large
                    ));
                }
                w
            },
            key_waiting: SyncClient::waiting_for_key(&self.store)?,
            moved_copy: moved.map(|m| MovedCopyOut {
                text: housewright_sync::MOVED_COPY_WORDS.to_string(),
                server: m.server,
                at: ts(Some(m.at_ms)),
            }),
        })
    }

    /// Sync now if sync is on; errors are recorded in the status, not
    /// returned (the app works the same either way).
    pub fn sync_quietly(&mut self) {
        if let Some(c) = self.sync.as_mut()
            && SyncClient::is_set_up(&self.store).unwrap_or(false)
        {
            let synced = c.sync(&mut self.store, self.blobs.as_mut());
            self.links_caught_up = synced.as_ref().is_ok_and(caught_up);
            // Report and job links (Phase 12): what arrived, replies to send.
            let _ = self.links_check();
            // Hosting (Phase 11): the plan, shared reminders, the page check.
            self.hosting_after_sync();
            // A bridge paired before the roster could say so (D-364).
            if synced.is_ok() {
                self.confirm_bridges_logged();
            }
        }
    }

    /// A file not on this device yet: ask the sync server for it.
    pub(crate) fn fetch_missing_file(&mut self, hash: &str) -> Option<Vec<u8>> {
        let c = self.sync.as_mut()?;
        c.fetch_file(&self.store, self.blobs.as_mut(), hash)
            .ok()
            .flatten()
    }

    pub(crate) fn sync_call(&mut self, cmd: &str, a: Value) -> Result<Value, ApiError> {
        if !BEFORE_INIT.contains(&cmd) && self.store.meta("household_id")?.is_none() {
            return Err(ApiError {
                code: "not_initialized".into(),
                message: "set up a household first".into(),
            });
        }
        match cmd {
            "sync_status" => ok(self.sync_status()?),
            "sync_check_server" => {
                let a: ServerArgs = args(a)?;
                let store = &self.store;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                ok(c.health(store, &a.server)?)
            }
            "sync_setup" => {
                let a: SetupArgs = args(a)?;
                let me = self.me()?;
                if me.role != Role::Owner {
                    return Err(ApiError::invalid(
                        "Only the household's owner can set up sync.",
                    ));
                }
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                let key = c.setup(
                    &mut self.store,
                    &a.server,
                    a.device_name.trim(),
                    a.registration_token.as_deref(),
                )?;
                self.sync_quietly();
                ok(KeyOut {
                    recovery_key: key.to_string(),
                    status: self.sync_status()?,
                })
            }
            "sync_confirm_recovery" => {
                SyncClient::confirm_recovery_saved(&self.store)?;
                ok(self.sync_status()?)
            }
            "sync_now" => {
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                let report = c.sync(&mut self.store, self.blobs.as_mut());
                if report.is_ok() {
                    self.links_caught_up = report.as_ref().is_ok_and(caught_up);
                    let _ = self.links_check();
                    self.hosting_after_sync();
                    self.confirm_bridges_logged();
                }
                let status = self.sync_status()?;
                match report {
                    Ok(report) => ok(SyncNowOut { report, status }),
                    // Offline and similar: say so, keep the status.
                    Err(e) => Err(e.into()),
                }
            }
            "sync_step" => {
                // One short step (review SY-1, part 2): the platform calls
                // this again while `done` is false, and can release its
                // lock between calls so other commands get through. The
                // work after a sync (links, hosting) runs with the last step.
                //
                // `{"background": true, "allowance_ms": n}` is the phone's
                // background sync while the app is closed (D-316, review
                // B1): the whole step ends within n milliseconds, and the
                // work after a sync never runs then (fetching tenants'
                // reports and their photos, the hosting plan and reminders,
                // the tenant page check have no time limit of their own):
                // it waits for the next time the app is open. Nothing
                // passed is an ordinary step.
                let a: SyncStepArgs = args(a)?;
                let background = match (a.background, a.allowance_ms) {
                    (false, None) => None,
                    (true, Some(ms)) => Some(ms),
                    _ => {
                        return Err(ApiError::invalid(
                            "A background sync step needs `allowance_ms`, and only a background step takes it.",
                        ));
                    }
                };
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                let report = match background {
                    Some(ms) => c.sync_step_background(&mut self.store, self.blobs.as_mut(), ms),
                    None => c.sync_step(&mut self.store, self.blobs.as_mut()),
                };
                let done = matches!(&report, Ok(r) if !r.unfinished);
                let mut new_reports = 0;
                if done && background.is_none() {
                    self.links_caught_up = report.as_ref().is_ok_and(caught_up);
                    new_reports = self.links_check().new_reports;
                    self.hosting_after_sync();
                }
                let status = self.sync_status()?;
                match report {
                    Ok(report) => ok(SyncStepOut {
                        done,
                        report,
                        status,
                        new_reports,
                    }),
                    Err(e) => Err(e.into()),
                }
            }
            "sync_devices" => {
                let store = &self.store;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                let list = c.devices(store)?;
                ok(list
                    .into_iter()
                    .map(|d| DeviceOut {
                        added: ts(d.added_ms),
                        last_seen: ts(d.last_seen_ms),
                        home_assistant: store
                            .get::<housewright_core::model::Member>(&d.member)
                            .ok()
                            .flatten()
                            .is_some_and(|m| {
                                m.kind == housewright_core::model::MemberKind::HomeAssistant
                            }),
                        d,
                    })
                    .collect::<Vec<_>>())
            }
            "sync_invite" => {
                let a: InviteArgs = args(a)?;
                let who = match a.who.as_str() {
                    "device" => Invitee::MyDevice,
                    "person" => Invitee::NewPerson {
                        name: a.name.unwrap_or_default(),
                        role: a.role.unwrap_or(Role::Member),
                    },
                    // The Home Assistant bridge (D-117): a member device.
                    "home_assistant" => Invitee::HomeAssistant {
                        name: a.name.unwrap_or_default(),
                    },
                    w => return Err(ApiError::invalid(format!("unknown invitee '{w}'"))),
                };
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                let out = c.invite_start(&mut self.store, who)?;
                let qr_svg = housewright_media::qr::svg(&out.qr_text)
                    .map_err(|e| ApiError::internal(e.to_string()))?;
                ok(InviteResult {
                    expires: ts(Some(out.expires_ms)).unwrap_or_default(),
                    invite: out,
                    qr_svg,
                })
            }
            "sync_invite_poll" => {
                let store = &self.store;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                ok(c.invite_poll(store)?)
            }
            "sync_invite_confirm" => {
                let a: ConfirmArgs = args(a)?;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                ok(c.invite_confirm(&mut self.store, self.blobs.as_mut(), a.matches)?)
            }
            "sync_invite_cancel" => {
                let store = &self.store;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                c.invite_cancel(store)?;
                ok(())
            }
            "sync_join" => {
                let a: JoinArgs = args(a)?;
                let (server, code) = match housewright_sync::parse_qr(&a.code) {
                    Some((s, c)) => (s, c),
                    None => (a.server, a.code),
                };
                let store = &self.store;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                ok(c.join_start(store, &server, &code, a.device_name.trim())?)
            }
            "sync_join_poll" => {
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                let s = c.join_poll(&mut self.store, self.blobs.as_mut())?;
                self.after_join(&s)?;
                ok(s)
            }
            "sync_join_confirm" => {
                let a: ConfirmArgs = args(a)?;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                let s = c.join_confirm(&mut self.store, self.blobs.as_mut(), a.matches)?;
                self.after_join(&s)?;
                ok(s)
            }
            "sync_restore" => {
                let a: RestoreArgs = args(a)?;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                c.restore(
                    &mut self.store,
                    self.blobs.as_mut(),
                    &a.server,
                    &a.recovery_key,
                    a.device_name.trim(),
                )?;
                self.store
                    .set_meta("last_seen", &self.store.now().to_string())?;
                ok(self.status()?)
            }
            "sync_remove_device" => {
                let a: RemoveArgs = args(a)?;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                c.remove_device(
                    &mut self.store,
                    self.blobs.as_mut(),
                    &a.id,
                    a.recovery_key.as_deref(),
                )?;
                self.sync_call("sync_devices", Value::Null)
            }
            "sync_set_bridge" => {
                let a: SetBridgeArgs = args(a)?;
                let id =
                    a.id.parse()
                        .map_err(|_| ApiError::invalid("bad device id".to_string()))?;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                c.set_bridge(&mut self.store, id, a.bridge)?;
                self.sync_call("sync_devices", Value::Null)
            }
            "sync_new_recovery_key" => {
                let a: KeyArgs = args(a)?;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                let key = c.new_recovery_key(&mut self.store, &a.recovery_key)?;
                ok(KeyOut {
                    recovery_key: key.to_string(),
                    status: self.sync_status()?,
                })
            }
            "sync_move_server" => {
                let a: ServerArgs = args(a)?;
                let store = &self.store;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                c.move_server(store, &a.server)?;
                ok(self.sync_status()?)
            }
            "sync_dismiss_notices" => {
                SyncClient::dismiss_notices(&self.store)?;
                ok(self.sync_status()?)
            }
            "sync_stop" => {
                // The hosting sign-in stays, so the payer can still cancel
                // or delete the account from this device (D-218).
                let session = self.hosting_session_raw();
                let store = &self.store;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                c.forget(store)?;
                self.restore_hosting_session(session);
                ok(self.sync_status()?)
            }
            other => Err(ApiError::invalid(format!("unknown command '{other}'"))),
        }
    }

    fn after_join(&mut self, s: &PairState) -> Result<(), ApiError> {
        if *s == PairState::Done && self.store.meta("last_seen")?.is_none() {
            self.store
                .set_meta("last_seen", &self.store.now().to_string())?;
        }
        Ok(())
    }
}

/// The key the phone's own code hands over through the native bridge
/// (`{"key": "<standard base64, with padding, of 32 bytes>"}`, as Android's
/// `Base64.NO_WRAP` and Swift's `base64EncodedString()` write it;
/// `{"key": null}` when the key store could not give it now). Anything
/// malformed counts as "not now", which changes nothing (SH-1).
pub fn device_key_from_native(a: &Value) -> DeviceKey {
    use base64::Engine as _;
    let Some(text) = a.get("key").and_then(Value::as_str) else {
        return DeviceKey::NotNow;
    };
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(text) else {
        return DeviceKey::NotNow;
    };
    let bytes = zeroizing_vec(bytes);
    match <[u8; 32]>::try_from(&bytes.0[..]) {
        Ok(k) => DeviceKey::Key(DeviceKeyBytes::new(k)),
        Err(_) => DeviceKey::NotNow,
    }
}

/// A desktop's device-local key: a 0600 file beside the database (one code
/// path with the phones; not a backup defence, since a desktop backup
/// copies the file too). Made on first use. Only a missing file makes a
/// new key: an unreadable or damaged one is "not now", which never drops
/// this device's identity.
pub fn device_key_file(path: &std::path::Path) -> DeviceKey {
    use std::io::{Read, Write};
    match std::fs::File::open(path) {
        Ok(mut f) => {
            let mut b = zeroizing_vec(Vec::with_capacity(33));
            if Read::by_ref(&mut f).take(33).read_to_end(&mut b.0).is_err() {
                return DeviceKey::NotNow;
            }
            match <[u8; 32]>::try_from(&b.0[..]) {
                Ok(k) => DeviceKey::Key(DeviceKeyBytes::new(k)),
                Err(_) => DeviceKey::NotNow,
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let Ok(k) = housewright_crypto::primitives::random_secret::<32>() else {
                return DeviceKey::NotNow;
            };
            let mut o = std::fs::OpenOptions::new();
            o.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
            let written = o.open(path).and_then(|mut f| {
                f.write_all(k.as_ref())?;
                f.sync_all()
            });
            match written {
                Ok(()) => DeviceKey::Key(DeviceKeyBytes::new(*k)),
                // Another process made it first: use that one.
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => device_key_file(path),
                Err(_) => {
                    let _ = std::fs::remove_file(path);
                    DeviceKey::NotNow
                }
            }
        }
        Err(_) => DeviceKey::NotNow,
    }
}

/// A byte buffer wiped when dropped.
struct WipedVec(Vec<u8>);

fn zeroizing_vec(v: Vec<u8>) -> WipedVec {
    WipedVec(v)
}

impl Drop for WipedVec {
    fn drop(&mut self) {
        for b in self.0.iter_mut() {
            // SAFETY: `b` is a valid, exclusive reference into the vector.
            unsafe { std::ptr::write_volatile(b, 0) };
        }
    }
}

/// Whether a finished sync left this device caught up with the household
/// (review N-L3): nothing left unfinished, held back or unreadable.
fn caught_up(r: &housewright_sync::SyncReport) -> bool {
    !r.unfinished && r.held == 0 && r.unreadable == 0
}
