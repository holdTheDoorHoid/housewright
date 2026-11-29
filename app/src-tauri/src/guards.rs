//! The shell's own safety rules (security review 2026-11-29), kept as pure
//! functions so they can be unit tested without a window:
//!
//! - [`shared_name`]: the name a file gets in the cache's `shared` folder,
//!   the only folder the phone's viewer and share sheet are ever given
//!   (SH-2, SH-5). The Kotlin and Swift halves join this name onto that
//!   folder themselves and refuse anything else.
//! - [`navigation_allowed`]: the WebView stays on the app's own pages
//!   (SH-6). Links that leave the app go through `open_link`.
//! - [`public_address`] and [`PublicOnly`]: the manual downloader only
//!   talks to public internet addresses (SH-7), checked on the address it
//!   actually connects to, so a hostile library entry or a DNS answer that
//!   changes between check and use cannot point it into the home network.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use tauri::Url;

/// The extension a file of an openable type must carry, so the phone's
/// viewer (which on iOS goes by the name, not the type) shows it as that
/// type. The same types `view_file` accepts: photos and PDFs, and a
/// calendar file the app wrote itself (never an attachment's type).
fn view_extensions(mime: &str) -> Option<&'static [&'static str]> {
    Some(match mime {
        "application/pdf" => &["pdf"],
        "image/jpeg" => &["jpg", "jpeg"],
        "image/png" => &["png"],
        "image/webp" => &["webp"],
        "text/calendar" => &["ics"],
        _ => return None,
    })
}

/// The name a file is saved under in the shared folder: ASCII letters,
/// digits, `.`, `-` and `_` only, never starting with a dot (so never `.`
/// or `..` or hidden), at most 120 characters. For an openable type the
/// name ends with that type's extension, adding it when the given name has
/// another (a synced attachment called `receipt.html` with the type
/// `image/png` becomes `receipt.html.png`).
pub fn shared_name(filename: &str, mime: Option<&str>) -> String {
    let cleaned: String = filename
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || ".-_".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut name: String = cleaned.trim_start_matches('.').chars().take(120).collect();
    if name.is_empty() {
        name = "file".into();
    }
    if let Some(exts) = mime.and_then(view_extensions) {
        let lower = name.to_ascii_lowercase();
        if !exts.iter().any(|e| lower.ends_with(&format!(".{e}"))) {
            name.push('.');
            name.push_str(exts[0]);
        }
    }
    name
}

/// True when the WebView may go to `url`: the app's own pages only. Tauri
/// serves them from `tauri://localhost` (Linux, macOS, iOS) or
/// `http(s)://tauri.localhost` (Android, Windows). `dev` is the dev
/// server's address, passed only in debug builds. `about:blank` is
/// harmless and some WebViews pass through it.
pub fn navigation_allowed(url: &Url, dev: Option<&Url>) -> bool {
    if url.as_str() == "about:blank" {
        return true;
    }
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let own = match url.scheme() {
        "tauri" => url.host_str() == Some("localhost"),
        "http" | "https" => url.host_str() == Some("tauri.localhost"),
        _ => false,
    };
    if own {
        return url.port().is_none();
    }
    dev.is_some_and(|d| {
        matches!(d.scheme(), "http" | "https")
            && d.scheme() == url.scheme()
            && d.host_str() == url.host_str()
            && d.port_or_known_default() == url.port_or_known_default()
    })
}

/// True for an address on the public internet. Everything a phone could
/// reach only inside a home or a carrier is refused: loopback, private
/// (10/8, 172.16/12, 192.168/16), link-local, carrier-grade NAT (100.64/10),
/// unique-local (fc00::/7), multicast, documentation and reserved ranges.
/// An IPv6 address that only carries an IPv4 one (mapped, NAT64's
/// 64:ff9b::/96, 6to4) is judged by the IPv4 address inside it, so
/// downloads still work on IPv6-only mobile networks.
pub fn public_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => public_v4(v4),
        IpAddr::V6(v6) => public_v6(v6),
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(a == 0 // "this network"
        || a == 10
        || a == 127
        || (a == 100 && (64..128).contains(&b)) // carrier-grade NAT
        || (a == 169 && b == 254) // link-local
        || (a == 172 && (16..32).contains(&b))
        || (a == 192 && b == 168)
        || (a == 192 && b == 0 && c == 0) // IETF protocol assignments
        || (a == 192 && b == 0 && c == 2) // documentation
        || (a == 198 && (b == 18 || b == 19)) // benchmarking
        || (a == 198 && b == 51 && c == 100) // documentation
        || (a == 203 && b == 0 && c == 113) // documentation
        || a >= 224) // multicast, reserved, broadcast
}

fn public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    // IPv4-mapped (::ffff:a.b.c.d) and NAT64 (64:ff9b::a.b.c.d).
    if let Some(v4) = ip.to_ipv4_mapped() {
        return public_v4(v4);
    }
    if s[0..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return public_v4(Ipv4Addr::new(
            (s[6] >> 8) as u8,
            s[6] as u8,
            (s[7] >> 8) as u8,
            s[7] as u8,
        ));
    }
    // 6to4 (2002:a.b.c.d::/48).
    if s[0] == 0x2002 {
        return public_v4(Ipv4Addr::new(
            (s[1] >> 8) as u8,
            s[1] as u8,
            (s[2] >> 8) as u8,
            s[2] as u8,
        ));
    }
    // Global unicast is 2000::/3; within it, refuse Teredo (2001::/32),
    // documentation (2001:db8::/32) and benchmarking (2001:2::/48).
    (s[0] & 0xe000) == 0x2000
        && !(s[0] == 0x2001 && (s[1] == 0 || s[1] == 0xdb8))
        && !(s[0] == 0x2001 && s[1] == 2 && s[2] == 0)
}

/// What the manual downloader says when a link points somewhere private.
const NOT_PUBLIC: &str = "that link points to a private or local network address, \
     and manuals are only saved from public websites";

/// A ureq resolver for the manual downloader: refuses a link whose host is
/// written as an IP address, looks the name up, and keeps only public
/// addresses. ureq connects to exactly the addresses returned here, so the
/// check cannot be dodged by a second, different DNS answer.
#[derive(Debug, Default)]
pub struct PublicOnly(ureq::unversioned::resolver::DefaultResolver);

/// The host of a URI as written, without IPv6 brackets.
fn literal_host(uri: &ureq::http::Uri) -> Option<IpAddr> {
    let host = uri.host()?;
    let host = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host);
    host.parse().ok()
}

impl ureq::unversioned::resolver::Resolver for PublicOnly {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: ureq::unversioned::transport::NextTimeout,
    ) -> Result<ureq::unversioned::resolver::ResolvedSocketAddrs, ureq::Error> {
        let refuse = || {
            ureq::Error::Io(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                NOT_PUBLIC,
            ))
        };
        if literal_host(uri).is_some() {
            return Err(refuse());
        }
        let found = self.0.resolve(uri, config, timeout)?;
        let mut kept = self.empty();
        for a in found.iter().filter(|a| public_address(a.ip())) {
            kept.push(*a);
        }
        if kept.is_empty() {
            return Err(refuse());
        }
        Ok(kept)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn shared_names_cannot_leave_the_folder() {
        assert_eq!(
            shared_name("house-binder.pdf", Some("application/pdf")),
            "house-binder.pdf"
        );
        assert_eq!(shared_name("../housewright.db", None), "_housewright.db");
        assert_eq!(shared_name("..", None), "file");
        assert_eq!(shared_name(".hidden", None), "hidden");
        assert_eq!(shared_name("", None), "file");
        assert_eq!(shared_name("a/b\\c", None), "a_b_c");
        assert_eq!(
            shared_name("Rechnung für Öl.pdf", None),
            "Rechnung_f_r__l.pdf"
        );
        assert_eq!(shared_name(&"x".repeat(500), None).len(), 120);
    }

    #[test]
    fn an_openable_type_gets_its_own_extension() {
        assert_eq!(
            shared_name("receipt.html", Some("image/png")),
            "receipt.html.png"
        );
        assert_eq!(shared_name("photo", Some("image/jpeg")), "photo.jpg");
        assert_eq!(shared_name("PHOTO.JPEG", Some("image/jpeg")), "PHOTO.JPEG");
        assert_eq!(shared_name("scan.webp", Some("image/webp")), "scan.webp");
        assert_eq!(shared_name("manual", Some("application/pdf")), "manual.pdf");
        assert_eq!(
            shared_name("Flush-heater.ics", Some("text/calendar")),
            "Flush-heater.ics"
        );
        assert_eq!(
            shared_name("page.html", Some("text/calendar")),
            "page.html.ics"
        );
        // Saved or shared files keep their name: the type is not opened.
        assert_eq!(
            shared_name("backup.zip", Some("application/zip")),
            "backup.zip"
        );
        assert_eq!(
            shared_name("odd.html", Some("application/octet-stream")),
            "odd.html"
        );
    }

    #[test]
    fn the_webview_stays_on_the_apps_own_pages() {
        let ok = [
            "tauri://localhost",
            "tauri://localhost/",
            "tauri://localhost/index.html#/task/1",
            "http://tauri.localhost/",
            "https://tauri.localhost/#/sync",
            "about:blank",
        ];
        for u in ok {
            assert!(navigation_allowed(&Url::parse(u).unwrap(), None), "{u}");
        }
        let bad = [
            "https://evil.example/?d=secret",
            "http://evil.example/",
            "http://localhost:5173/",
            "tauri://evil/",
            "https://tauri.localhost.evil.example/",
            "http://tauri.localhost:8080/",
            "https://user@tauri.localhost/",
            "file:///data/data/app.housewright/files/housewright.db",
            "data:text/html,hi",
            "javascript:alert(1)",
            "blob:tauri://localhost/123",
            "intent://x#Intent;scheme=https;end",
        ];
        for u in bad {
            assert!(!navigation_allowed(&Url::parse(u).unwrap(), None), "{u}");
        }
    }

    #[test]
    fn the_dev_server_only_when_given() {
        let dev = Url::parse("http://localhost:5173").unwrap();
        let page = Url::parse("http://localhost:5173/src/main.ts").unwrap();
        assert!(navigation_allowed(&page, Some(&dev)));
        assert!(!navigation_allowed(
            &Url::parse("http://localhost:5174/").unwrap(),
            Some(&dev)
        ));
        assert!(!navigation_allowed(
            &Url::parse("https://localhost:5173/").unwrap(),
            Some(&dev)
        ));
        assert!(!navigation_allowed(&page, None));
    }

    #[test]
    fn only_public_addresses() {
        for a in [
            "0.0.0.0",
            "10.1.2.3",
            "127.0.0.1",
            "100.64.0.1",
            "100.127.255.255",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "192.0.0.8",
            "192.0.2.1",
            "198.18.0.1",
            "198.51.100.7",
            "203.0.113.9",
            "224.0.0.251",
            "239.255.255.250",
            "255.255.255.255",
            "::",
            "::1",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "fec0::1",
            "ff02::fb",
            "::ffff:192.168.1.1",
            "::ffff:127.0.0.1",
            "64:ff9b::a00:1",
            "64:ff9b:1::1",
            "2002:c0a8:101::1",
            "2001:db8::1",
            "2001:0:4136:e378::1",
            "100::1",
        ] {
            assert!(!public_address(ip(a)), "{a} must be refused");
        }
        for a in [
            "1.1.1.1",
            "8.8.8.8",
            "100.63.255.255",
            "100.128.0.1",
            "172.15.0.1",
            "172.32.0.1",
            "192.169.0.1",
            "23.45.67.89",
            "2606:4700:4700::1111",
            "2a00:1450:4001::200e",
            "::ffff:8.8.8.8",
            "64:ff9b::808:808",
            "2002:808:808::1",
        ] {
            assert!(public_address(ip(a)), "{a} must be allowed");
        }
    }

    #[test]
    fn a_host_written_as_an_address_is_noticed() {
        let u = |s: &str| s.parse::<ureq::http::Uri>().unwrap();
        assert!(literal_host(&u("https://192.168.1.1/manual.pdf")).is_some());
        assert!(literal_host(&u("https://8.8.8.8/manual.pdf")).is_some());
        assert!(literal_host(&u("https://[::1]:8443/manual.pdf")).is_some());
        assert!(literal_host(&u("https://[2606:4700::1]/m.pdf")).is_some());
        assert!(literal_host(&u("https://www.example.com/manual.pdf")).is_none());
    }

    #[test]
    fn the_resolver_refuses_addresses_and_local_names() {
        use ureq::unversioned::resolver::Resolver;
        use ureq::unversioned::transport::NextTimeout;
        let r = PublicOnly::default();
        let cfg = ureq::config::Config::default();
        for u in [
            "https://192.168.1.1/a.pdf",
            "https://[::1]/a.pdf",
            "https://8.8.8.8/a.pdf",
            "http://localhost:9/a.pdf",
        ] {
            let uri: ureq::http::Uri = u.parse().unwrap();
            let e = r.resolve(&uri, &cfg, NextTimeout::default()).unwrap_err();
            assert!(e.to_string().contains("public websites"), "{u}: {e}");
        }
    }
}
