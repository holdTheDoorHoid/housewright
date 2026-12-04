//! Reminders to other apps (D-341 to D-352): one module per service
//! behind one trait, [`Channel`].
//!
//! This crate only checks a channel's settings and builds the HTTP
//! request for a message; it decides nothing about *when* to send (that is
//! the reminder plan, `housewright_core::reminders`, through
//! `housewright_api::notify`). With the `native` feature it can also send
//! a request ([`send`]): https only (plain http only to a self-hosted
//! server on a private address), ten seconds at most, no redirects.
//!
//! Secrets (tokens, webhook links, topics) are never logged: [`Request`]'s
//! debug form shows the service only, and a failure is described in plain
//! words that never repeat the address or a header.
//!
//! Licensed AGPL-3.0-only.

use serde::{Deserialize, Serialize};

pub mod discord;
pub mod gotify;
pub mod matrix;
pub mod ntfy;
pub mod pushover;
pub mod slack;
pub mod telegram;
pub mod webhook;

#[cfg(feature = "native")]
mod native;
#[cfg(feature = "native")]
pub use native::{Lookup, SystemLookup, send, send_with};

/// How long one request may take in all (connecting, sending, the answer).
pub const TIMEOUT_SECS: u64 = 10;
/// The longest title sent (characters).
pub const TITLE_MAX: usize = 200;
/// The longest body sent (characters). Discord allows 2,000 in all.
pub const BODY_MAX: usize = 1500;
/// The longest answer read from a service; the rest is not read.
pub const ANSWER_MAX: usize = 16 * 1024;

/// The services.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Service {
    Ntfy,
    Gotify,
    Telegram,
    Discord,
    Slack,
    Matrix,
    Pushover,
    Webhook,
}

impl Service {
    pub const ALL: [Service; 8] = [
        Service::Ntfy,
        Service::Gotify,
        Service::Telegram,
        Service::Discord,
        Service::Slack,
        Service::Matrix,
        Service::Pushover,
        Service::Webhook,
    ];

    /// The name people know it by.
    pub fn name(self) -> &'static str {
        match self {
            Service::Ntfy => "ntfy",
            Service::Gotify => "Gotify",
            Service::Telegram => "Telegram",
            Service::Discord => "Discord",
            Service::Slack => "Slack",
            Service::Matrix => "Matrix",
            Service::Pushover => "Pushover",
            Service::Webhook => "Webhook",
        }
    }

    /// What the service is told and who runs it, for the setup warning.
    pub fn who_reads(self) -> &'static str {
        match self {
            Service::Ntfy => {
                "the ntfy server (ntfy.sh, or your own) and anyone who knows the topic name"
            }
            Service::Gotify => "your Gotify server",
            Service::Telegram => "Telegram",
            Service::Discord => "Discord, and everyone in that channel",
            Service::Slack => "Slack, and everyone in that channel",
            Service::Matrix => "the Matrix homeserver(s), and everyone in that room",
            Service::Pushover => "Pushover",
            Service::Webhook => "whatever runs at that address",
        }
    }

    /// The secret a refusal is most likely about.
    fn secret_name(self) -> &'static str {
        match self {
            Service::Ntfy => "access token (or the topic is reserved by someone else)",
            Service::Gotify => "app token",
            Service::Telegram => "bot token, or the bot is not in that chat",
            Service::Discord => "webhook link (it may have been deleted)",
            Service::Slack => "webhook link (it may have been removed)",
            Service::Matrix => "access token, or that account is not in the room",
            Service::Pushover => "user key or app token",
            Service::Webhook => "token",
        }
    }
}

/// Why a message is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
    Due,
    FollowUp,
    Rescheduled,
    Notice,
    Test,
}

/// One message, already worded (and, for "no details", already plain).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub kind: MessageKind,
    pub title: String,
    pub body: String,
    /// When it was planned for (RFC 3339).
    pub at: String,
    /// Stable for this message: a receiver can drop a repeat by it.
    pub key: String,
}

impl Message {
    /// Title and body cut to [`TITLE_MAX`] and [`BODY_MAX`] characters.
    pub fn clipped(&self) -> (String, String) {
        (clip(&self.title, TITLE_MAX), clip(&self.body, BODY_MAX))
    }

    /// Title and body as one plain text (chat services with no title).
    pub fn text(&self) -> String {
        let (t, b) = self.clipped();
        if b.is_empty() { t } else { format!("{t}\n{b}") }
    }
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max - 1).collect();
        out.push('…');
        out
    }
}

/// An HTTP request ready to send. Its URL and headers can hold secrets
/// (Telegram's bot token is part of its address), so its debug form shows
/// neither.
#[derive(Clone, PartialEq, Eq)]
pub struct Request {
    pub service: Service,
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Request({} {}, hidden)",
            self.method,
            self.service.name()
        )
    }
}

impl Request {
    fn json(service: Service, method: &'static str, url: String, body: serde_json::Value) -> Self {
        Self {
            service,
            method,
            url,
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: serde_json::to_vec(&body).expect("JSON values serialise"),
        }
    }

    fn header(mut self, k: &str, v: String) -> Self {
        self.headers.push((k.into(), v));
        self
    }
}

/// Why a message did not go, in words that never repeat an address, a
/// token or an answer's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The address is not one Housewright sends to.
    NotAllowed,
    Timeout,
    Unreachable,
    /// The service answered with a redirect, which is never followed.
    Redirect,
    /// The service answered with this status.
    Refused(u16),
}

impl Failure {
    /// Worth trying again in a minute (at most a few times).
    pub fn passing(&self) -> bool {
        match self {
            Failure::Timeout | Failure::Unreachable => true,
            Failure::Refused(s) => *s == 429 || *s >= 500,
            Failure::NotAllowed | Failure::Redirect => false,
        }
    }

    /// Plain words for the channel's status: the class of failure only.
    pub fn words(&self, service: Service) -> String {
        let s = service.name();
        match self {
            Failure::NotAllowed => format!(
                "Housewright does not send to this {s} address (it must start with https://). Enter the details again."
            ),
            // Only classes of answer, never a status code or how a
            // connection failed: the bridge must not become a way to
            // probe what answers on its network (D-347).
            Failure::Timeout | Failure::Unreachable => format!(
                "{s} did not answer. Check that the sending device is online and the address is right."
            ),
            Failure::Redirect => format!(
                "{s} answered with a move to another address, which Housewright does not follow. Check the address."
            ),
            Failure::Refused(c) if *c == 429 || *c >= 500 => {
                format!("{s} could not take the message just then.")
            }
            Failure::Refused(_) => format!(
                "{s} refused the message: check the {}, then enter the details again.",
                service.secret_name()
            ),
        }
    }
}

/// What every service does.
pub trait Channel {
    fn service(&self) -> Service;
    /// Check the settings. Returns warnings to show (plain http, a
    /// guessable public topic), or why they cannot be used.
    fn check(&self) -> Result<Vec<String>, String>;
    /// The request for one message, from settings that passed
    /// [`Channel::check`]. Use [`Channel::request`].
    fn build(&self, m: &Message) -> Request;
    /// Check the settings, then build the request: settings that do not
    /// check out never become a request.
    fn request(&self, m: &Message) -> Result<Request, String> {
        self.check()?;
        Ok(self.build(m))
    }
}

/// A channel's settings, as entered and as sealed to the sending device.
/// The JSON form is `{"service": "telegram", ...the service's fields}`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "service", rename_all = "snake_case")]
pub enum Settings {
    Ntfy(ntfy::Ntfy),
    Gotify(gotify::Gotify),
    Telegram(telegram::Telegram),
    Discord(discord::Discord),
    Slack(slack::Slack),
    Matrix(matrix::Matrix),
    Pushover(pushover::Pushover),
    Webhook(webhook::Webhook),
}

/// Never shows a value.
impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Settings({}, hidden)", self.channel().service().name())
    }
}

impl Settings {
    pub fn channel(&self) -> &dyn Channel {
        match self {
            Settings::Ntfy(c) => c,
            Settings::Gotify(c) => c,
            Settings::Telegram(c) => c,
            Settings::Discord(c) => c,
            Settings::Slack(c) => c,
            Settings::Matrix(c) => c,
            Settings::Pushover(c) => c,
            Settings::Webhook(c) => c,
        }
    }

    pub fn service(&self) -> Service {
        self.channel().service()
    }

    /// Settings from what the app sent, with surrounding spaces trimmed
    /// and unknown fields refused.
    pub fn parse(v: serde_json::Value) -> Result<Self, String> {
        let v = trim_strings(v);
        serde_json::from_value(v).map_err(|e| {
            let e = e.to_string();
            // Serde names the field, never a value.
            format!("Some details are missing or not understood ({e}).")
        })
    }
}

fn trim_strings(v: serde_json::Value) -> serde_json::Value {
    match v {
        serde_json::Value::Object(m) => serde_json::Value::Object(
            m.into_iter()
                .filter_map(|(k, v)| match v {
                    serde_json::Value::String(s) if s.trim().is_empty() => None,
                    serde_json::Value::String(s) => {
                        Some((k, serde_json::Value::String(s.trim().to_string())))
                    }
                    serde_json::Value::Null => None,
                    other => Some((k, other)),
                })
                .collect(),
        ),
        other => other,
    }
}

// -- addresses -------------------------------------------------------------

/// The words shown when a self-hosted server is reached over plain http.
pub const PLAIN_HTTP_WARNING: &str = "This address starts with http://, so the token and every reminder cross your home network unprotected. Use https:// if your server offers it.";

/// Whether a host is on this computer or a private network: an address in
/// a private, loopback or link-local range, or a name that only a home
/// network answers (`localhost`, `.local`, `.lan`, `.home.arpa`,
/// `.internal`).
pub fn private_host(host: &url::Host<&str>) -> bool {
    match host {
        // Not link-local (169.254/16, fe80::/10): cloud metadata services
        // live there, and no self-hosted ntfy does.
        url::Host::Ipv4(a) => address_private(std::net::IpAddr::V4(*a)),
        url::Host::Ipv6(a) => address_private(std::net::IpAddr::V6(*a)),
        url::Host::Domain(d) => {
            let d = d.trim_end_matches('.').to_ascii_lowercase();
            d == "localhost"
                || [".localhost", ".local", ".lan", ".home.arpa", ".internal"]
                    .iter()
                    .any(|s| d.ends_with(s))
        }
    }
}

/// The IPv4 address an IPv6 one only carries: IPv4-mapped (::ffff:a.b.c.d),
/// IPv4-compatible (::a.b.c.d, not :: or ::1), NAT64 (64:ff9b::/96) and
/// 6to4 (2002:a.b.c.d::/48). Such an address is judged by it.
fn embedded_v4(a: std::net::Ipv6Addr) -> Option<std::net::Ipv4Addr> {
    let s = a.segments();
    let v4 = |hi: u16, lo: u16| {
        std::net::Ipv4Addr::new((hi >> 8) as u8, hi as u8, (lo >> 8) as u8, lo as u8)
    };
    if let Some(v) = a.to_ipv4_mapped() {
        return Some(v);
    }
    if s[0..6] == [0; 6] && !(s[6] == 0 && s[7] <= 1) {
        return Some(v4(s[6], s[7]));
    }
    if s[0..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return Some(v4(s[6], s[7]));
    }
    if s[0] == 0x2002 {
        return Some(v4(s[1], s[2]));
    }
    None
}

/// An address no server people run uses, refused whatever the scheme:
/// link-local (169.254/16, fe80::/10; cloud metadata services live there),
/// "this network" (0/8) and unspecified, multicast, reserved (240/4) and
/// broadcast, also when carried inside an IPv6 address ([`embedded_v4`]).
pub fn address_never(ip: std::net::IpAddr) -> bool {
    use std::net::IpAddr;
    match ip {
        IpAddr::V4(a) => {
            let [x, y, ..] = a.octets();
            x == 0 || (x == 169 && y == 254) || x >= 224
        }
        IpAddr::V6(a) => match embedded_v4(a) {
            Some(v) => address_never(IpAddr::V4(v)),
            None => (a.segments()[0] & 0xffc0) == 0xfe80 || a.is_unspecified() || a.is_multicast(),
        },
    }
}

/// A private address, the only kind plain http may go to: 10/8,
/// 172.16/12, 192.168/16, loopback, IPv6 unique-local (fc00::/7). Not
/// carrier-grade NAT (100.64/10: the carrier's network, not the home's),
/// not link-local; an IPv6 address carrying an IPv4 one is judged by it.
pub fn address_private(ip: std::net::IpAddr) -> bool {
    use std::net::IpAddr;
    match ip {
        IpAddr::V4(a) => a.is_private() || a.is_loopback(),
        IpAddr::V6(a) => match embedded_v4(a) {
            Some(v) => address_private(IpAddr::V4(v)),
            None => a.is_loopback() || (a.segments()[0] & 0xfe00) == 0xfc00,
        },
    }
}

/// Whether an address may be reached: never one of [`address_never`],
/// and for plain http only a private one ([`address_private`]). A name
/// reached over https may be at a private address (a home server with a
/// real domain name, D-363), as an address typed as one may.
pub fn address_allowed(ip: std::net::IpAddr, plain: bool) -> bool {
    !address_never(ip) && (!plain || address_private(ip))
}

/// A host typed as an address that [`address_never`] refuses.
fn never_host(host: &url::Host<&str>) -> bool {
    match host {
        url::Host::Ipv4(a) => address_never(std::net::IpAddr::V4(*a)),
        url::Host::Ipv6(a) => address_never(std::net::IpAddr::V6(*a)),
        url::Host::Domain(_) => false,
    }
}

/// A checked server address, without a trailing slash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    pub url: url::Url,
    pub warning: Option<String>,
}

/// Check an address someone typed. `https://` always; plain `http://`
/// only when `plain_for_private` and the host is private (a self-hosted
/// ntfy, Gotify, Matrix or webhook receiver), with a warning. No user
/// name or password in it, no `#fragment`.
pub fn check_url(text: &str, plain_for_private: bool) -> Result<Checked, String> {
    let bad = || "That does not look like a web address. It should start with https://".to_string();
    let u = url::Url::parse(text.trim()).map_err(|_| bad())?;
    if !u.username().is_empty() || u.password().is_some() {
        return Err("The address must not contain a user name or password.".into());
    }
    if u.fragment().is_some() {
        return Err(bad());
    }
    let host = u.host().ok_or_else(bad)?;
    if never_host(&host) {
        return Err("That address is not one a server uses. Use your server's own address.".into());
    }
    match u.scheme() {
        "https" => Ok(Checked {
            url: u.clone(),
            warning: None,
        }),
        "http" if plain_for_private && private_host(&host) => Ok(Checked {
            url: u.clone(),
            warning: Some(PLAIN_HTTP_WARNING.into()),
        }),
        "http" if plain_for_private => Err(
            "Plain http:// is only for a server on your own network. Use the https:// address."
                .into(),
        ),
        "http" => Err("The address must start with https://".into()),
        _ => Err(bad()),
    }
}

/// A self-hosted server's address (ntfy, Gotify, Matrix): as
/// [`check_url`] with plain http for a private host, and no `?query`
/// (a server's base address never has one; a token typed there would be
/// logged by every proxy on the way).
pub fn check_server(text: &str) -> Result<Checked, String> {
    let c = check_url(text, true)?;
    if c.url.query().is_some() {
        return Err("A server address has no ? part. Leave out everything from the ?.".into());
    }
    Ok(c)
}

/// The last check before anything is sent (whatever the settings said):
/// https, or plain http to a private host.
pub fn may_send_to(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else {
        return false;
    };
    if !u.username().is_empty() || u.password().is_some() {
        return false;
    }
    if u.host().is_some_and(|h| never_host(&h)) {
        return false;
    }
    match (u.scheme(), u.host()) {
        ("https", Some(_)) => true,
        ("http", Some(h)) => private_host(&h),
        _ => false,
    }
}

/// `base` without a trailing slash, then `path`.
fn join(base: &url::Url, path: &str) -> String {
    format!("{}{path}", base.as_str().trim_end_matches('/'))
}

/// Percent-encode one path segment.
fn segment(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn need(v: &str, what: &str) -> Result<(), String> {
    if v.trim().is_empty() {
        Err(format!("Enter the {what}."))
    } else {
        Ok(())
    }
}

fn plain_token(v: &str, what: &str, min: usize, max: usize) -> Result<(), String> {
    need(v, what)?;
    if v.len() < min
        || v.len() > max
        || !v
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:=+/".contains(&b))
    {
        return Err(format!(
            "That does not look like a {what}. Copy it again, without spaces."
        ));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    pub fn msg() -> Message {
        Message {
            kind: MessageKind::Due,
            title: "Test the smoke alarms".into(),
            body: "Hallway. Press the button until it beeps.".into(),
            at: "2026-11-30T14:00:00Z".into(),
            key: "task-1:due:1764511200000".into(),
        }
    }

    pub fn json(r: &Request) -> serde_json::Value {
        serde_json::from_slice(&r.body).unwrap()
    }

    pub fn header<'a>(r: &'a Request, k: &str) -> Option<&'a str> {
        r.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(k))
            .map(|(_, v)| v.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert!(
            check_url("https://ntfy.sh", false)
                .unwrap()
                .warning
                .is_none()
        );
        assert!(check_url("http://ntfy.example.org", true).is_err());
        assert!(check_url("http://ntfy.example.org", false).is_err());
        for ok in [
            "http://192.168.1.10:8080",
            "http://10.0.0.2",
            "http://127.0.0.1:2586",
            "http://[fd00::1]/",
            "http://ntfy.lan",
            "http://nas.local:8080",
            "http://gotify.home.arpa",
        ] {
            let c = check_url(ok, true).unwrap_or_else(|e| panic!("{ok}: {e}"));
            assert_eq!(c.warning.as_deref(), Some(PLAIN_HTTP_WARNING), "{ok}");
            assert!(may_send_to(ok), "{ok}");
        }
        for bad in [
            "https://user:pw@ntfy.sh",
            "ftp://ntfy.sh",
            "ntfy.sh",
            "https://ntfy.sh/#x",
            "http://8.8.8.8",
            "http://10.example.org",
        ] {
            assert!(check_url(bad, true).is_err(), "{bad}");
        }
        // Link-local (cloud metadata) is not "private".
        assert!(check_url("http://169.254.169.254/latest", true).is_err());
        assert!(check_url("http://[fe80::1]/", true).is_err());
        assert!(!may_send_to("http://169.254.169.254/"));
        // Nor over https (D-347, review LOW 2).
        assert!(check_url("https://169.254.169.254/latest", false).is_err());
        assert!(check_url("https://[fe80::1]/", true).is_err());
        assert!(!may_send_to("https://169.254.169.254/"));
        assert!(!may_send_to("https://[::ffff:169.254.169.254]/"));
        for bad in [
            "https://[64:ff9b::a9fe:a9fe]/",
            "https://[2002:a9fe:a9fe::1]/",
            "https://[::a9fe:a9fe]/",
            "https://0.0.0.0/",
            "https://240.1.2.3/",
            "http://100.64.0.1/",
        ] {
            assert!(!may_send_to(bad), "{bad}");
            assert!(check_url(bad, true).is_err(), "{bad}");
        }
        assert!(may_send_to("http://[64:ff9b::c0a8:102]/"));
        // A server address has no query.
        assert!(check_server("https://ntfy.example.org/?auth=x").is_err());
        assert!(check_server("https://ntfy.example.org/sub").is_ok());
        assert!(!may_send_to("http://example.org/x"));
        assert!(!may_send_to("https://a:b@example.org/x"));
        assert!(may_send_to("https://example.org/x"));
    }

    #[test]
    fn settings_parse_trim_and_never_show_a_value() {
        let s = Settings::parse(serde_json::json!({
            "service": "telegram",
            "bot_token": "  123456:ABCDEFGHIJKLMNOPQRSTUVWXYZabcdef0123 ",
            "chat_id": "42",
        }))
        .unwrap();
        assert_eq!(s.service(), Service::Telegram);
        assert!(s.channel().check().is_ok());
        assert!(!format!("{s:?}").contains("ABCDEF"));
        let r = s.channel().request(&testing::msg());
        assert!(!format!("{r:?}").contains("ABCDEF"));
        // Unknown fields and services are refused, naming no value.
        let e = Settings::parse(serde_json::json!({"service": "telegram", "bot_token": "x", "chat_id": "1", "secretish": "VALUE"}))
            .unwrap_err();
        assert!(!e.contains("VALUE"), "{e}");
        assert!(Settings::parse(serde_json::json!({"service": "fax"})).is_err());
    }

    #[test]
    fn long_text_is_clipped() {
        let mut m = testing::msg();
        m.title = "x".repeat(500);
        m.body = "y".repeat(5000);
        let (t, b) = m.clipped();
        assert_eq!(t.chars().count(), TITLE_MAX);
        assert_eq!(b.chars().count(), BODY_MAX);
        assert!(m.text().chars().count() <= 2000);
    }

    #[test]
    fn failures_are_plain_and_bounded() {
        assert!(Failure::Timeout.passing());
        assert!(Failure::Refused(503).passing());
        assert!(Failure::Refused(429).passing());
        assert!(!Failure::Refused(401).passing());
        assert!(!Failure::Redirect.passing());
        assert!(
            Failure::Refused(401)
                .words(Service::Telegram)
                .contains("bot token")
        );
        // Classes only: no status code, no difference between a closed
        // port and silence.
        assert!(
            !Failure::Refused(404)
                .words(Service::Webhook)
                .contains("404")
        );
        assert!(
            !Failure::Refused(503)
                .words(Service::Webhook)
                .contains("503")
        );
        assert_eq!(
            Failure::Timeout.words(Service::Webhook),
            Failure::Unreachable.words(Service::Webhook)
        );
        assert_eq!(segment("!room:example.org"), "%21room%3Aexample.org");
    }
}
