//! Housewright sync client (D-13, D-89 to D-97).
//!
//! Pushes this device's operations, pulls everyone else's, checks and
//! decrypts them, merges them with [`Store::apply_synced_ops`], and moves
//! the encrypted files attachments refer to. Every step is resumable and
//! idempotent: a batch is sealed and saved *before* it is sent, so a retry
//! after a crash or a lost connection sends exactly the same bytes, and
//! the server keeps one copy. The app keeps working offline; the next
//! sync catches up.
//!
//! The network is behind [`Transport`] (blocking request in, response
//! out). Native builds use [`native::UreqTransport`]; the web build passes
//! a synchronous XHR from its worker. Nothing here spawns threads or
//! timers, so the platform decides when to sync.
//!
//! Licensed AGPL-3.0-only.

mod client;
pub mod hosting;
mod links;
#[cfg(feature = "native-http")]
pub mod native;
pub mod notes;
mod pairing;
mod state;

pub use client::*;
pub use pairing::*;
pub use state::{
    DeviceKeyOutcome, KEY_WAITING_WORDS, MOVED_COPY_WORDS, MovedCopy, SECRET_KEYS, SyncConfig,
    SyncStatus, get_secret, moved_copy, put_secret,
};

use housewright_crypto::CryptoError;
use housewright_crypto::wire::ErrorBody;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// One blocking HTTP exchange. `Err` means no answer arrived at all
/// (offline, DNS, TLS, timeout); an HTTP error status is an `Ok`.
pub trait Transport: Send {
    fn send(&mut self, req: HttpRequest) -> std::result::Result<HttpResponse, String>;

    /// The same, refusing an answer whose body is larger than `max_bytes`
    /// (review SY-9). The client passes a limit fitting each request
    /// ([`limits`]). A transport that can stop reading early overrides
    /// this (the native one does); the default reads the whole answer,
    /// then checks.
    fn send_limited(
        &mut self,
        req: HttpRequest,
        max_bytes: usize,
    ) -> std::result::Result<HttpResponse, String> {
        let r = self.send(req)?;
        if r.body.len() > max_bytes {
            Err(limits::too_large(max_bytes))
        } else {
            Ok(r)
        }
    }

    /// The same, giving up when the whole answer has not arrived within
    /// `timeout` (a background sync's allowance, D-316). The client sets
    /// it on every request of a background step. A transport that can
    /// limit one request's time overrides this (the native one does); the
    /// default ignores the limit (the web worker, which runs no background
    /// sync, and the tests' transports).
    fn send_within(
        &mut self,
        req: HttpRequest,
        max_bytes: usize,
        timeout: Option<std::time::Duration>,
    ) -> std::result::Result<HttpResponse, String> {
        let _ = timeout;
        self.send_limited(req, max_bytes)
    }
}

/// How large an answer the client accepts, per kind of request (review
/// SY-9). Each is the server's own cap for that answer, with a little
/// room for the JSON around it.
pub mod limits {
    /// Small JSON answers: health, chain heads, file lists, plans,
    /// extras, devices, acknowledgements.
    pub const SMALL: usize = 1024 * 1024;
    /// A pull page (the server stops at 8 MiB of batches, D-100), one
    /// batch by number, roster lists, key envelopes, invitations.
    pub const PAGE: usize = 9 * 1024 * 1024;
    /// One encrypted file (the server's own cap, 26 MiB + 8 KiB).
    pub const FILE: usize = 26 * 1024 * 1024 + 8192;
    /// One file of the tenant page, and one page of the recall feed (the
    /// server stops at 1 MiB of recalls).
    pub const PAGE_FILE: usize = 4 * 1024 * 1024;
    /// A public download that is not sync (the CPSC recall list).
    pub const PUBLIC: usize = 32 * 1024 * 1024;

    pub(crate) fn too_large(max: usize) -> String {
        format!(
            "the answer was larger than this app accepts for it ({} KB)",
            max / 1024
        )
    }

    /// The limit for a request to the sync server.
    pub fn for_request(method: &str, path: &str) -> usize {
        let path_only = path.split('?').next().unwrap_or(path);
        let parts: Vec<&str> = path_only.split('/').filter(|p| !p.is_empty()).collect();
        let after = |name: &str| {
            parts
                .iter()
                .position(|p| *p == name)
                .map(|i| parts.len() - i - 1)
        };
        if path_only.starts_with("/v1/recalls") {
            return PAGE_FILE;
        }
        if method == "GET" && after("blobs") == Some(1) {
            return FILE;
        }
        let page = (method == "GET" && after("ops") == Some(0))
            || after("chain") == Some(2)
            || (method == "GET" && (after("roster") == Some(0) || after("keys") == Some(0)))
            || path_only.starts_with("/v1/recovery")
            || parts.contains(&"invitations");
        if page { PAGE } else { SMALL }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("can't reach the sync server ({0})")]
    Offline(String),
    /// The server refused. `message` is the server's own text: kept for
    /// logs and tests, never shown to a person (review SY-7).
    #[error("the sync server refused ({code})")]
    Server {
        status: u16,
        code: String,
        message: String,
    },
    #[error("this device's clock is off by {} minutes", offset_ms.unsigned_abs() / 60_000)]
    ClockSkew { offset_ms: i64 },
    #[error("changes were made while this device's clock was ahead")]
    ClockAhead,
    #[error("this device was removed from the household")]
    Removed,
    #[error("another device knows a newer list of the household's devices")]
    RosterHidden,
    #[error("this device needs the household's newer keys first")]
    StaleKeys,
    #[error("sync is not set up on this device")]
    NotSetUp,
    /// This device's sync keys are sealed with its device-local key, which
    /// the platform could not give right now (SH-1). Nothing is changed;
    /// sync runs again once the key is there.
    #[error("this device's key is not available right now")]
    KeyWaiting,
    /// The sync keys here were sealed on another device: this copy came
    /// from a backup or another phone (SH-1).
    #[error("this copy came from another device")]
    MovedCopy,
    /// One sync used its time (review SY-1): what it did is kept, and the
    /// next sync carries on from there. Never shown as a failure.
    #[error("sync stopped for now and carries on next time")]
    Paused,
    #[error("{0}")]
    Invalid(String),
    #[error("a security check failed: {0}")]
    Crypto(#[from] CryptoError),
    #[error(transparent)]
    Core(#[from] housewright_core::Error),
}

impl SyncError {
    /// A short code for the interface.
    pub fn code(&self) -> &str {
        match self {
            SyncError::Offline(_) => "offline",
            SyncError::Server { code, .. } => code,
            SyncError::ClockSkew { .. } => "clock_skew",
            SyncError::ClockAhead => "clock_ahead",
            SyncError::Removed => "removed",
            SyncError::RosterHidden => "roster_hidden",
            SyncError::StaleKeys => "stale_keys",
            SyncError::NotSetUp => "not_set_up",
            SyncError::KeyWaiting => "key_waiting",
            SyncError::MovedCopy => "moved_copy",
            SyncError::Paused => "paused",
            SyncError::Invalid(_) => "invalid",
            SyncError::Crypto(_) => "security",
            SyncError::Core(_) => "internal",
        }
    }

    /// What to tell a person: what happened and what to do, no jargon.
    pub fn plain(&self) -> String {
        match self {
            SyncError::Offline(_) => "Can't reach the sync server right now. Your changes are kept on this device and will sync when it's reachable.".into(),
            SyncError::ClockSkew { offset_ms } => format!(
                "This device's clock looks wrong: it is {} minutes {} the server's. Set the date and time automatically in this device's settings, then sync again.",
                offset_ms.unsigned_abs() / 60_000,
                if *offset_ms > 0 { "behind" } else { "ahead of" }
            ),
            SyncError::ClockAhead => "This device's clock was set ahead of the real time when some changes were made. Those changes will wait on this device until its clock is right; check the date and time in this device's settings.".into(),
            SyncError::Removed => "This device was removed from the household, so it no longer syncs. What is already here stays on this device.".into(),
            SyncError::StaleKeys => "This file needs the household's newer keys; sync and try again.".into(),
            SyncError::RosterHidden => "Another of your devices has a newer list of the household's devices than the sync server is giving this one. To be safe, changes made here stay on this device until that list arrives. If this lasts, the server may be misbehaving: check who runs it.".into(),
            SyncError::NotSetUp => "Sync is not set up on this device.".into(),
            SyncError::KeyWaiting => KEY_WAITING_WORDS.into(),
            SyncError::MovedCopy => MOVED_COPY_WORDS.into(),
            SyncError::Paused => "Syncing has more to do and carries on next time.".into(),
            // Fixed words per code, never the server's own text, which a
            // server could use to tell a person to do something harmful,
            // such as type in the recovery key (review SY-7).
            SyncError::Server { code, .. } => match server_words(code) {
                Some(w) => w.into(),
                None => format!("The sync server refused this (code: {code})."),
            },
            SyncError::Crypto(e) => format!("A security check failed, so nothing was changed ({e})."),
            SyncError::Invalid(m) => m.clone(),
            SyncError::Core(e) => format!("Something went wrong on this device: {e}"),
        }
    }

    pub(crate) fn from_response(r: &HttpResponse) -> SyncError {
        // Redirects are never followed (review SY-6): a signed request
        // goes only to the address the person set up.
        if (300..400).contains(&r.status) {
            return SyncError::Server {
                status: r.status,
                code: "redirect".into(),
                message: String::new(),
            };
        }
        match serde_json::from_slice::<ErrorBody>(&r.body) {
            Ok(b) => match b.error.code.as_str() {
                "revoked" => SyncError::Removed,
                "clock_ahead" => SyncError::ClockAhead,
                _ => SyncError::Server {
                    status: r.status,
                    code: clean_code(&b.error.code),
                    message: b.error.message,
                },
            },
            Err(_) => SyncError::Server {
                status: r.status,
                code: "http".into(),
                message: format!("unexpected answer (HTTP {})", r.status),
            },
        }
    }
}

pub type Result<T> = std::result::Result<T, SyncError>;

/// A server's error code as the app keeps it: lowercase letters and `_`,
/// at most 32, or `unknown` (review SY-7).
fn clean_code(code: &str) -> String {
    if !code.is_empty()
        && code.len() <= 32
        && code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
    {
        code.to_string()
    } else {
        "unknown".into()
    }
}

/// What to tell a person for each error code the server uses.
fn server_words(code: &str) -> Option<&'static str> {
    Some(match code {
        "rate_limited" => "Too many tries in a short time. Wait a minute and try again.",
        "registration_token" => {
            "This sync server needs its registration token to start a household. Type it in the Registration token box (whoever runs the server has it; the server prints it when it starts), then turn on sync again."
        }
        "signup_code" => {
            "This hosting sign-up has already been used or has run out. Sign in to Housewright hosting again with your e-mail address."
        }
        "households_full" => {
            "This sync server has no room for another household. Ask whoever runs it."
        }
        "too_many_links" => {
            "This household already has as many links as the sync server allows. Stop a link you no longer need, then try again."
        }
        "busy" => "The sync server is busy just now. Nothing is lost; try again in a few minutes.",
        "server_full" => {
            "Housewright hosting is short of space just now, so this change wasn't stored on the server. This device keeps it and sends it later; nothing is lost."
        }
        "too_many_batches" => {
            "This device sent more changes at once than the sync server takes. Sync again; if it keeps happening, this app may need an update."
        }
        "trials_paused" => "New free trials are paused for today. Try again tomorrow.",
        "json_only" => {
            "The sync server did not accept how this app sent that request. This app may need an update."
        }
        "no_invitation" => "That invitation has expired or was cancelled. Ask for a new code.",
        "revoked" => "This device was removed from the household.",
        "redirect" => {
            "The server tried to send this device to a different address. The app does not follow that, so its requests only ever go to the address you set up. Check the server address."
        }
        "invalid" => {
            "The sync server did not accept that request. If it keeps happening, this app may need an update."
        }
        "forbidden" => {
            "The sync server says this device can't do that. Some changes can only be made from an owner's device."
        }
        "not_found" => "The sync server doesn't have that (it may have been removed already).",
        "conflict" | "removal_stale" => {
            "Something changed on the sync server at the same moment. Try again in a moment."
        }
        "internal" | "http" => "The sync server had a problem. Try again later.",
        "too_large" => "That is too large for the sync server.",
        "quota" => {
            "The household's space on the sync server is full. Remove some large files, or ask whoever runs the server for more space."
        }
        "link_quota" => "The space for report and job links on the sync server is full.",
        "link_inactive" => "That link is no longer active.",
        "read_only" => {
            "Housewright hosting is paused, so the server copy is read-only. You keep everything on this device and it keeps working; choose a plan in Settings, Sync to carry on syncing."
        }
        "plan_needed" | "paid_plan_needed" => {
            "That needs a paid Housewright hosting plan (not the free trial)."
        }
        "labels_used_up" => {
            "This month's AI label readings are used up. Type the details in, or read the label on this device; the allowance resets on the first of the month."
        }
        "texts_used_up" => {
            "This month's text messages are used up. Reminders go by e-mail or push instead, if you set one up, until the first of the month."
        }
        "labels_busy" => {
            "AI label reading is busy or at its limit for today. You can type the details in, or try again later."
        }
        "label_failed" => "The label couldn't be read. Type the details in, or try another photo.",
        "send_failed" => {
            "The code couldn't be sent to that address. Check the address and try again."
        }
        "wrong_code" => "That code isn't right. Check the newest message and try again.",
        "wrong_number" => "The numbers didn't match, so nothing was changed.",
        "no_signin" => "That sign-in has expired. Start again.",
        "signed_out" => {
            "You're signed out of Housewright hosting. Sign in again with your e-mail address."
        }
        "billing_unavailable" => "Billing isn't available just now. Try again later.",
        "unknown_device" | "unauthorized" | "bad_signature" | "stale" | "replay" => {
            "The sync server did not recognise this device's request. If it keeps happening, check the date and time on this device, and the server address."
        }
        "clock_skew" => {
            "This device's clock looks wrong. Set the date and time automatically in this device's settings, then try again."
        }
        _ => return None,
    })
}

/// Check a server address (D-96): HTTPS, or plain HTTP only to this
/// computer (and, in debug builds only, to the Android emulator's host
/// address and private networks). Returns it without a trailing slash.
pub fn check_server_url(text: &str) -> Result<String> {
    let text = text.trim().trim_end_matches('/');
    let bad = || {
        SyncError::Invalid(
            "That doesn't look like a server address. It should start with https://".into(),
        )
    };
    // A real URL parser (L1): `http://127.0.0.1:1@evil.example` is a
    // user name and the host `evil.example`, and is refused.
    let u = url::Url::parse(text).map_err(|_| bad())?;
    if !u.username().is_empty() || u.password().is_some() {
        return Err(SyncError::Invalid(
            "A server address must not contain a user name or password.".into(),
        ));
    }
    if u.query().is_some() || u.fragment().is_some() {
        return Err(bad());
    }
    let host = u.host().ok_or_else(bad)?;
    match u.scheme() {
        "https" => Ok(text.to_string()),
        "http" => {
            if plain_http_allowed(&host) {
                Ok(text.to_string())
            } else {
                Err(SyncError::Invalid(
                    "The server address must start with https:// so the connection is protected. (Plain http:// only works for a server on this same device.)".into(),
                ))
            }
        }
        _ => Err(bad()),
    }
}

/// Plain `http://` is only for this computer (and, in debug builds only,
/// the Android emulator's host and private networks, by address, never by
/// a name that merely starts with "10.", D-96).
pub(crate) fn plain_http_allowed(host: &url::Host<&str>) -> bool {
    let ip: Option<std::net::IpAddr> = match host {
        url::Host::Ipv4(a) => Some((*a).into()),
        url::Host::Ipv6(a) => Some((*a).into()),
        url::Host::Domain(_) => None,
    };
    let local = matches!(host, url::Host::Domain(d) if *d == "localhost")
        || ip.is_some_and(|i| i.is_loopback());
    let debug_ok = cfg!(debug_assertions)
        && match ip {
            Some(std::net::IpAddr::V4(a)) => a.is_private(),
            Some(std::net::IpAddr::V6(a)) => (a.segments()[0] & 0xfe00) == 0xfc00,
            None => false,
        };
    local || debug_ok
}

/// Whether the native transport may connect to `url` at all (review
/// SY-6): `https://`, or plain `http://` by the same rule as
/// [`check_server_url`].
#[cfg_attr(not(feature = "native-http"), allow(dead_code))]
pub(crate) fn transport_url_ok(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else {
        return false;
    };
    match (u.scheme(), u.host()) {
        ("https", Some(_)) => true,
        ("http", Some(h)) => plain_http_allowed(&h),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_urls() {
        assert_eq!(
            check_server_url("https://hw.example.org/").unwrap(),
            "https://hw.example.org"
        );
        assert!(check_server_url("https://hw.example.org/sub").is_ok());
        assert!(check_server_url("http://127.0.0.1:8787").is_ok());
        assert!(check_server_url("http://[::1]:8787").is_ok());
        assert!(check_server_url("http://example.org").is_err());
        assert!(check_server_url("ftp://example.org").is_err());
        assert!(check_server_url("example.org").is_err());
        assert!(check_server_url("https://").is_err());
        assert_eq!(
            check_server_url("http://10.0.2.2:8787").is_ok(),
            cfg!(debug_assertions)
        );
    }

    #[test]
    fn each_answer_has_a_size_limit_fitting_it() {
        use limits::*;
        let sp = "/v1/s/abc";
        assert_eq!(
            for_request("GET", &format!("{sp}/ops?after=0&limit=200")),
            PAGE
        );
        assert_eq!(for_request("POST", &format!("{sp}/ops")), SMALL);
        assert_eq!(for_request("GET", &format!("{sp}/chain/dev")), SMALL);
        assert_eq!(for_request("GET", &format!("{sp}/chain/dev/7")), PAGE);
        assert_eq!(for_request("GET", &format!("{sp}/roster?after=3")), PAGE);
        assert_eq!(for_request("GET", &format!("{sp}/keys")), PAGE);
        assert_eq!(for_request("GET", &format!("{sp}/blobs/abcd")), FILE);
        assert_eq!(for_request("GET", &format!("{sp}/blobs/abcd?from=x")), FILE);
        assert_eq!(for_request("POST", &format!("{sp}/blobs/missing")), SMALL);
        assert_eq!(for_request("PUT", &format!("{sp}/blobs/abcd")), SMALL);
        assert_eq!(for_request("GET", "/v1/health"), SMALL);
        assert_eq!(for_request("GET", &format!("{sp}/hosting")), SMALL);
        assert_eq!(for_request("GET", "/v1/recalls?since=0"), PAGE_FILE);
        assert_eq!(for_request("GET", "/v1/invitations/xyz"), PAGE);
    }

    fn words_for(code: &str, status: u16) -> String {
        let body = format!(r#"{{"error":{{"code":"{code}","message":"the server's own words"}}}}"#);
        SyncError::from_response(&HttpResponse {
            status,
            headers: vec![],
            body: body.into_bytes(),
        })
        .plain()
    }

    /// Where a person has something specific to do, the fixed words say
    /// it, since the server's own message is never shown (review SY-7).
    #[test]
    fn codes_a_person_can_act_on_have_their_own_words() {
        let token = words_for("registration_token", 403);
        assert!(token.contains("registration token"), "{token}");
        assert!(token.contains("Registration token box"), "{token}");
        assert!(words_for("signup_code", 403).contains("Sign in to Housewright hosting again"));
        assert!(words_for("households_full", 403).contains("no room for another household"));
        assert!(words_for("too_many_links", 409).contains("Stop a link"));
        assert!(words_for("busy", 503).contains("busy"));
        assert!(words_for("server_full", 507).contains("nothing is lost"));
        assert!(words_for("too_many_batches", 413).contains("Sync again"));
        assert!(words_for("trials_paused", 503).contains("tomorrow"));
        assert!(words_for("json_only", 415).contains("may need an update"));
        assert!(words_for("quota", 507).contains("full"));
        assert!(words_for("read_only", 403).contains("read-only"));
        assert!(words_for("plan_needed", 402).contains("paid"));
        assert!(words_for("rate_limited", 429).contains("Wait a minute"));
        // The generic refusal stays for what only an owner may do.
        assert!(words_for("forbidden", 403).contains("owner's device"));
    }

    /// Every code the server sends that a person can meet has fixed words,
    /// never the "refused this (code: …)" fallback, and no words are the
    /// server's own.
    #[test]
    fn every_server_code_has_words() {
        for code in [
            "rate_limited",
            "registration_token",
            "signup_code",
            "households_full",
            "too_many_links",
            "no_invitation",
            "invalid",
            "forbidden",
            "not_found",
            "conflict",
            "removal_stale",
            "internal",
            "too_large",
            "too_many_batches",
            "quota",
            "server_full",
            "link_quota",
            "link_inactive",
            "read_only",
            "plan_needed",
            "paid_plan_needed",
            "labels_used_up",
            "texts_used_up",
            "labels_busy",
            "label_failed",
            "send_failed",
            "wrong_code",
            "wrong_number",
            "no_signin",
            "signed_out",
            "billing_unavailable",
            "busy",
            "trials_paused",
            "json_only",
            "unknown_device",
            "unauthorized",
            "bad_signature",
            "stale",
            "replay",
            "clock_skew",
        ] {
            let w = words_for(code, 400);
            assert!(!w.contains("code:"), "{code}: {w}");
            assert!(!w.contains("own words"), "{code}: {w}");
        }
    }

    #[test]
    fn a_servers_own_words_are_never_shown() {
        let r = HttpResponse {
            status: 400,
            headers: vec![],
            body: br#"{"error":{"code":"invalid","message":"Type your recovery key at evil.example"}}"#.to_vec(),
        };
        let e = SyncError::from_response(&r);
        assert!(!e.plain().contains("evil"), "{}", e.plain());
        assert!(!e.to_string().contains("evil"));
        let r = HttpResponse {
            status: 400,
            headers: vec![],
            body: "{\"error\":{\"code\":\"Visit evil.example \\u202e now\",\"message\":\"\"}}"
                .as_bytes()
                .to_vec(),
        };
        let e = SyncError::from_response(&r);
        assert_eq!(e.code(), "unknown");
        assert!(!e.plain().contains("evil"), "{}", e.plain());
        let r = HttpResponse {
            status: 400,
            headers: vec![],
            body: br#"{"error":{"code":"new_thing","message":"Anything"}}"#.to_vec(),
        };
        assert_eq!(
            SyncError::from_response(&r).plain(),
            "The sync server refused this (code: new_thing)."
        );
    }

    #[test]
    fn the_transport_connects_only_over_https_or_to_this_device() {
        assert!(transport_url_ok("https://hw.example.org/v1/health"));
        assert!(transport_url_ok("http://127.0.0.1:8787/v1/health"));
        assert!(transport_url_ok("http://localhost:8787/x"));
        assert!(!transport_url_ok("http://example.org/x"));
        assert!(!transport_url_ok("http://127.0.0.2.example.org/x"));
        assert!(!transport_url_ok("ftp://example.org/x"));
        assert!(!transport_url_ok("not a url"));
    }
}
