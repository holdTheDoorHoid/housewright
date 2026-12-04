//! Sending, on native builds (the bridge). The same client as sync
//! (`ureq` with rustls), set up for this: ten seconds in all, no
//! redirects, statuses as answers, at most [`ANSWER_MAX`] read back.
//!
//! The host is looked up once, by [`CheckedResolver`], and every address
//! it gives is checked before anything connects (D-347, review LOW 2):
//! plain http only to private addresses, never a link-local one. ureq
//! then connects to exactly those addresses (it does not look the name up
//! again), while TLS and the `Host` header still use the name typed, so a
//! name cannot be checked as one address and reached as another.

use std::io::Read;
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

use crate::{ANSWER_MAX, Failure, Request, TIMEOUT_SECS, may_send_to};

/// Looks a host up. The system resolver in use; a fixed answer in tests.
pub trait Lookup: std::fmt::Debug + Send + Sync + 'static {
    fn lookup(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error>;
}

/// The system's own lookup (what ureq does by default).
#[derive(Debug, Default)]
pub struct SystemLookup;

impl Lookup for SystemLookup {
    fn lookup(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        DefaultResolver::default().resolve(uri, config, timeout)
    }
}

/// Whether one looked-up address may be reached. Never link-local
/// (169.254/16, fe80::/10: cloud metadata services live there), and never
/// an unspecified, multicast or broadcast address. Plain http only to a
/// private address (10/8, 172.16/12, 192.168/16, loopback, IPv6 ULA): the
/// same rule [`crate::check_url`] applies to an address typed as one. A
/// name reached over https may be at a private address (a home server
/// with a real domain name, D-347), as an address typed as one may.
pub fn address_allowed(ip: IpAddr, plain: bool) -> bool {
    let ip = ip.to_canonical();
    let never = match ip {
        IpAddr::V4(a) => {
            a.is_link_local() || a.is_unspecified() || a.is_multicast() || a.is_broadcast()
        }
        IpAddr::V6(a) => {
            (a.segments()[0] & 0xffc0) == 0xfe80 || a.is_unspecified() || a.is_multicast()
        }
    };
    if never {
        return false;
    }
    !plain || crate::private_host(&ip_host(ip))
}

fn ip_host(ip: IpAddr) -> url::Host<&'static str> {
    match ip {
        IpAddr::V4(a) => url::Host::Ipv4(a),
        IpAddr::V6(a) => url::Host::Ipv6(a),
    }
}

/// Looks the host up once and refuses the lot if any address is not
/// allowed for this request ([`address_allowed`]). Remembers a refusal so
/// [`send`] can say "not allowed" rather than "no answer".
#[derive(Debug)]
pub struct CheckedResolver {
    lookup: Arc<dyn Lookup>,
    plain: bool,
    refused: Arc<AtomicBool>,
}

impl Resolver for CheckedResolver {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let addrs = self.lookup.lookup(uri, config, timeout)?;
        if addrs.is_empty() || addrs.iter().any(|a| !address_allowed(a.ip(), self.plain)) {
            self.refused.store(true, Ordering::SeqCst);
            return Err(ureq::Error::HostNotFound);
        }
        Ok(addrs)
    }
}

/// Send one request. `Ok(())` for any 2xx answer.
pub fn send(req: &Request) -> Result<(), Failure> {
    send_with(req, Arc::new(SystemLookup))
}

/// [`send`], looking hosts up with `lookup`.
pub fn send_with(req: &Request, lookup: Arc<dyn Lookup>) -> Result<(), Failure> {
    if !may_send_to(&req.url) {
        return Err(Failure::NotAllowed);
    }
    // ureq takes a proxy from HTTP(S)_PROXY by default. Plain http goes
    // only to this home network, so never through a proxy, which would
    // carry the token and the reminder off it unprotected.
    let plain = url::Url::parse(&req.url)
        .map(|u| u.scheme() == "http")
        .unwrap_or(true);
    let mut config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(TIMEOUT_SECS)))
        .http_status_as_error(false)
        .max_redirects(0)
        .user_agent("Housewright");
    if plain {
        config = config.proxy(None);
    }
    let refused = Arc::new(AtomicBool::new(false));
    let resolver = CheckedResolver {
        lookup,
        plain,
        refused: refused.clone(),
    };
    let agent = ureq::Agent::with_parts(config.build(), DefaultConnector::default(), resolver);
    let mut b = ureq::http::Request::builder()
        .method(req.method)
        .uri(&req.url);
    for (k, v) in &req.headers {
        b = b.header(k.as_str(), v.as_str());
    }
    // Never say why in words from the client: its errors can repeat the
    // address, and Telegram's address holds the bot token.
    let request = b.body(req.body.clone()).map_err(|_| Failure::NotAllowed)?;
    let res = agent.run(request).map_err(|e| {
        if refused.load(Ordering::SeqCst) {
            return Failure::NotAllowed;
        }
        match e {
            ureq::Error::Timeout(_) => Failure::Timeout,
            _ => Failure::Unreachable,
        }
    })?;
    let status = res.status().as_u16();
    // Read (and drop) a little of the answer so the connection ends cleanly.
    let mut sink = Vec::new();
    let _ = res
        .into_body()
        .into_reader()
        .take(ANSWER_MAX as u64)
        .read_to_end(&mut sink);
    match status {
        200..=299 => Ok(()),
        300..=399 => Err(Failure::Redirect),
        s => Err(Failure::Refused(s)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::msg;
    use crate::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    /// What a local test server received.
    pub struct Got {
        pub head: String,
        pub body: Vec<u8>,
    }

    /// A one-request HTTP server on 127.0.0.1 that answers `status`.
    fn server(status: u16, extra: &'static str) -> (String, std::thread::JoinHandle<Got>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut head = String::new();
            let mut len = 0usize;
            loop {
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                if line == "\r\n" || line.is_empty() {
                    break;
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap();
                }
                head.push_str(&line);
            }
            let mut body = vec![0; len];
            r.read_exact(&mut body).unwrap();
            let mut s = s;
            write!(
                s,
                "HTTP/1.1 {status} X\r\n{extra}Content-Length: 2\r\nConnection: close\r\n\r\nok"
            )
            .unwrap();
            Got { head, body }
        });
        (format!("http://127.0.0.1:{port}"), h)
    }

    #[test]
    fn ntfy_on_a_local_server() {
        let (url, h) = server(200, "");
        let n = ntfy::Ntfy {
            server: url,
            topic: "house_jobs".into(),
            token: Some("tk_0123456789".into()),
        };
        send(&n.request(&msg()).unwrap()).unwrap();
        let got = h.join().unwrap();
        assert!(got.head.starts_with("POST / HTTP/1.1"), "{}", got.head);
        assert!(
            got.head.contains("authorization: Bearer tk_0123456789")
                || got.head.contains("Authorization: Bearer tk_0123456789"),
            "{}",
            got.head
        );
        let j: serde_json::Value = serde_json::from_slice(&got.body).unwrap();
        assert_eq!(j["topic"], "house_jobs");
        assert_eq!(j["title"], "Test the smoke alarms");
    }

    #[test]
    fn telegram_and_pushover_against_a_stand_in() {
        let (url, h) = server(200, "");
        let t = telegram::Telegram {
            bot_token: "123456789:AAEabcdefghijklmnopqrstuvwxyz012345".into(),
            chat_id: "42".into(),
            api: Some(url),
        };
        send(&t.request(&msg()).unwrap()).unwrap();
        let got = h.join().unwrap();
        assert!(got.head.starts_with(
            "POST /bot123456789:AAEabcdefghijklmnopqrstuvwxyz012345/sendMessage HTTP/1.1"
        ));
        let (url, h) = server(200, "");
        let p = pushover::Pushover {
            user_key: "u".repeat(30),
            app_token: "a".repeat(30),
            api: Some(url),
        };
        send(&p.request(&msg()).unwrap()).unwrap();
        assert!(h.join().unwrap().head.starts_with("POST /1/messages.json"));
    }

    #[test]
    fn matrix_gotify_and_webhook_on_a_local_server() {
        let (url, h) = server(200, "");
        let m = matrix::Matrix {
            homeserver: url,
            access_token: "syt_abcdefghijklmnopqrstuvwxyz".into(),
            room_id: "!r:example.org".into(),
        };
        send(&m.request(&msg()).unwrap()).unwrap();
        assert!(
            h.join().unwrap().head.starts_with(
                "PUT /_matrix/client/v3/rooms/%21r%3Aexample.org/send/m.room.message/hw"
            )
        );
        let (url, h) = server(200, "");
        let g = gotify::Gotify {
            server: url,
            token: "AbCdEf123456".into(),
        };
        send(&g.request(&msg()).unwrap()).unwrap();
        let got = h.join().unwrap();
        assert!(got.head.starts_with("POST /message"));
        assert!(
            got.head
                .to_ascii_lowercase()
                .contains("x-gotify-key: abcdef123456")
        );
        let (url, h) = server(204, "");
        let w = webhook::Webhook {
            url: format!("{url}/hook"),
            token: None,
        };
        send(&w.request(&msg()).unwrap()).unwrap();
        let got = h.join().unwrap();
        let j: serde_json::Value = serde_json::from_slice(&got.body).unwrap();
        assert_eq!(j["source"], "housewright");
    }

    #[test]
    fn refusals_redirects_and_addresses() {
        let (url, h) = server(401, "");
        let w = webhook::Webhook { url, token: None };
        assert_eq!(
            send(&w.request(&msg()).unwrap()),
            Err(Failure::Refused(401))
        );
        h.join().unwrap();
        let (url, h) = server(302, "Location: https://elsewhere.example/\r\n");
        let w = webhook::Webhook { url, token: None };
        assert_eq!(send(&w.request(&msg()).unwrap()), Err(Failure::Redirect));
        h.join().unwrap();
        // Plain http to a public address is refused before connecting.
        let w = webhook::Webhook {
            url: "http://example.org/hook".into(),
            token: None,
        };
        // `request` refuses such settings; a request built anyway is still
        // refused by `send` before connecting.
        assert!(w.request(&msg()).is_err());
        assert_eq!(send(&w.build(&msg())), Err(Failure::NotAllowed));
        // Nothing listening: unreachable, in words without the address.
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        drop(l);
        let w = webhook::Webhook {
            url: format!("http://127.0.0.1:{port}/secret-path"),
            token: None,
        };
        let e = send(&w.request(&msg()).unwrap()).unwrap_err();
        assert_eq!(e, Failure::Unreachable);
        assert!(!e.words(Service::Webhook).contains("secret-path"));
    }

    /// Answers every lookup with the same addresses, on the asked port.
    #[derive(Debug)]
    struct Fixed(Vec<IpAddr>, std::sync::Mutex<u32>);

    impl Lookup for Fixed {
        fn lookup(
            &self,
            uri: &Uri,
            _: &Config,
            _: NextTimeout,
        ) -> Result<ResolvedSocketAddrs, ureq::Error> {
            *self.1.lock().unwrap() += 1;
            let port = uri.port_u16().unwrap_or(80);
            let mut v = DefaultResolver::default().empty();
            for ip in &self.0 {
                v.push(std::net::SocketAddr::new(*ip, port));
            }
            Ok(v)
        }
    }

    fn fixed(ips: &[&str]) -> Arc<Fixed> {
        Arc::new(Fixed(
            ips.iter().map(|s| s.parse().unwrap()).collect(),
            Default::default(),
        ))
    }

    #[test]
    fn looked_up_addresses_are_checked() {
        for (ip, plain, ok) in [
            ("192.168.1.10", true, true),
            ("10.1.2.3", true, true),
            ("127.0.0.1", true, true),
            ("fd00::1", true, true),
            ("8.8.8.8", true, false),
            ("2001:db8::1", true, false),
            ("169.254.169.254", true, false),
            ("169.254.169.254", false, false),
            ("fe80::1", false, false),
            ("::ffff:169.254.169.254", false, false),
            ("::ffff:8.8.8.8", true, false),
            ("::ffff:192.168.1.2", true, true),
            ("0.0.0.0", false, false),
            ("224.0.0.1", false, false),
            ("8.8.8.8", false, true),
            ("192.168.1.10", false, true),
        ] {
            assert_eq!(
                address_allowed(ip.parse().unwrap(), plain),
                ok,
                "{ip} plain={plain}"
            );
        }
    }

    #[test]
    fn a_home_name_that_is_not_at_home_is_refused_before_connecting() {
        // `ntfy.lan` is allowed plain http by its name, but here it is at a
        // public address (or a link-local one, or one of each): refused,
        // as "not allowed", with nothing sent.
        for ips in [
            &["8.8.8.8"][..],
            &["169.254.169.254"],
            &["192.168.1.10", "8.8.8.8"],
        ] {
            let w = webhook::Webhook {
                url: "http://ntfy.lan:9/hook".into(),
                token: None,
            };
            let look = fixed(ips);
            assert_eq!(
                send_with(&w.request(&msg()).unwrap(), look.clone()),
                Err(Failure::NotAllowed),
                "{ips:?}"
            );
            assert_eq!(*look.1.lock().unwrap(), 1, "looked up once");
        }
        // A public name over https at a link-local address: refused too.
        let w = webhook::Webhook {
            url: "https://hooks.example.org/x".into(),
            token: None,
        };
        assert_eq!(
            send_with(&w.request(&msg()).unwrap(), fixed(&["169.254.169.254"])),
            Err(Failure::NotAllowed)
        );
    }

    #[test]
    fn the_checked_address_is_the_one_reached_by_its_name() {
        // `nas.lan` exists only in this test's lookup: the request reaches
        // the local server at the address that was checked (no second
        // lookup, which would fail), and still names the host it was for.
        let (url, h) = server(204, "");
        let port = url.rsplit(':').next().unwrap();
        let w = webhook::Webhook {
            url: format!("http://nas.lan:{port}/hook"),
            token: None,
        };
        let look = fixed(&["127.0.0.1"]);
        send_with(&w.request(&msg()).unwrap(), look.clone()).unwrap();
        assert_eq!(*look.1.lock().unwrap(), 1);
        let got = h.join().unwrap();
        assert!(got.head.starts_with("POST /hook HTTP/1.1"), "{}", got.head);
        assert!(
            got.head
                .to_ascii_lowercase()
                .contains(&format!("host: nas.lan:{port}")),
            "{}",
            got.head
        );
    }
}
