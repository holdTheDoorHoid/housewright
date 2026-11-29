//! A small token-bucket rate limiter, per client address and purpose.
//! Used on the endpoints anyone can reach without a device key: pairing
//! invitations, creating a household and recovery lookups.

use std::collections::HashMap;
use std::net::IpAddr;

#[derive(Default)]
pub struct Limiter {
    buckets: HashMap<(&'static str, String), (f64, u64)>,
}

/// Most addresses remembered at once (M4). Past it the least recently
/// seen are dropped; a global bucket per purpose still applies.
const MAX_KEYS: usize = 10_000;

/// The key for an address: IPv6 addresses by their /64 (one home or
/// server usually has a whole /64, so per-address limits would mean
/// nothing), IPv4 as is.
pub fn client_key(ip: &str) -> String {
    match ip.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V6(v6)) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return v4.to_string();
            }
            let s = v6.segments();
            format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
        }
        Ok(std::net::IpAddr::V4(v4)) => v4.to_string(),
        Err(_) => ip.to_string(),
    }
}

/// A wider key, for counting what a whole network sends (review pass 3,
/// Q1): IPv6 by its /48 (what one site is usually given), IPv4 by its /24.
pub fn network_key(ip: &str) -> String {
    match ip.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V6(v6)) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                let o = v4.octets();
                return format!("{}.{}.{}.0/24", o[0], o[1], o[2]);
            }
            let s = v6.segments();
            format!("{:x}:{:x}:{:x}::/48", s[0], s[1], s[2])
        }
        Ok(std::net::IpAddr::V4(v4)) => {
            let o = v4.octets();
            format!("{}.{}.{}.0/24", o[0], o[1], o[2])
        }
        Err(_) => ip.to_string(),
    }
}

/// (capacity, tokens refilled per minute)
fn rule(bucket: &str) -> (f64, f64) {
    match bucket {
        "pair" => (30.0, 30.0),
        "create" => (5.0, 5.0 / 60.0),
        "recovery" => (10.0, 10.0),
        // Pairing and recovery requests that name no invitation or carry
        // no valid signature (review SV-4): their own buckets, as links'
        // junk has (D-189), so junk cannot use up real pairings' budget.
        "pair-bad" => (30.0, 10.0),
        "recovery-bad" => (10.0, 5.0),
        // Per invitation (not per address): one pairing is a dozen
        // requests, polls included; this bounds hammering one code.
        "pair-per-invitation" => (120.0, 120.0),
        // Opening a link and reading replies; sending a report (D-180),
        // counted only for requests with a valid link token (D-189).
        "link" => (60.0, 30.0),
        "link-send" => (10.0, 1.0),
        // Requests to unknown links or with wrong tokens: their own
        // buckets, so junk cannot spend real link holders' budget.
        "link-bad" => (30.0, 10.0),
        // Per link id (not per address): page loads and reply reads.
        "link-per-link" => (120.0, 120.0),
        // Hosting (Phase 11). Starting a sign-in sends an e-mail: per
        // address (IPv6 per /64) here; per mailbox in accounts.db, which
        // nothing can evict (review M5).
        "signin" => (5.0, 0.5),
        // Creating a hosted household with a wrong claim (a right one is
        // a single-use secret and needs no limit; review M5).
        "create-bad" => (5.0, 5.0 / 60.0),
        "signin-link" => (20.0, 10.0),
        "signin-poll" => (120.0, 60.0),
        // Billing webhooks whose signature does not verify (review HO-1).
        // A signed one spends nothing: the signature is checked first, so
        // junk from anywhere can never block the payment service.
        "webhook-bad" => (30.0, 10.0),
        // Replacing one destination's reminder schedule, keyed by the
        // destination (review HO-3); signed requests only.
        "reminders-put" => (20.0, 2.0),
        "destination" => (10.0, 1.0),
        "labels" => (10.0, 2.0),
        // Archive tickets, per household (signed requests; review HO-8).
        "archive" => (5.0, 1.0),
        // Downloads with a wrong or expired ticket, per address (HO-8).
        "archive-bad" => (30.0, 10.0),
        _ => (60.0, 60.0),
    }
}

/// Everyone together, per purpose: what a flood from many addresses gets.
fn global_rule(bucket: &str) -> (f64, f64) {
    match bucket {
        "create" => (20.0, 20.0 / 60.0),
        "link-bad" => (300.0, 100.0),
        "archive-bad" => (300.0, 100.0),
        "pair-bad" => (300.0, 100.0),
        "recovery-bad" => (100.0, 50.0),
        "create-bad" => (20.0, 20.0 / 60.0),
        _ => (600.0, 600.0),
    }
}

fn take(e: &mut (f64, u64), (cap, per_min): (f64, f64), now_ms: u64) -> bool {
    let elapsed = now_ms.saturating_sub(e.1) as f64 / 60_000.0;
    e.0 = (e.0 + elapsed * per_min).min(cap);
    e.1 = now_ms;
    if e.0 >= 1.0 {
        e.0 -= 1.0;
        true
    } else {
        false
    }
}

impl Limiter {
    pub fn allow(&mut self, bucket: &'static str, ip: &str, now_ms: u64) -> bool {
        let key = client_key(ip);
        if !self.buckets.contains_key(&(bucket, key.clone())) && self.buckets.len() >= MAX_KEYS {
            // Drop the older half (rare; keeps memory bounded).
            let mut times: Vec<u64> = self.buckets.values().map(|v| v.1).collect();
            times.sort_unstable();
            let cut = times[times.len() / 2];
            self.buckets.retain(|k, v| k.1 == "*" || v.1 > cut);
        }
        let r = rule(bucket);
        let e = self.buckets.entry((bucket, key)).or_insert((r.0, now_ms));
        // Per address first (N4): one address that is over its own limit
        // spends nothing of everyone's.
        if !take(e, r, now_ms) {
            return false;
        }
        // Valid link holders have no server-wide ceiling: each link has its
        // own quota, so junk elsewhere can never block them (D-189).
        // Sign-in has none either (review M5): a few addresses must not
        // lock everyone out; the per-mailbox limit bounds e-mail volume.
        // Pairing with a real invitation and recovery with a valid
        // signature have none either (review SV-4), as D-189 did for links.
        if matches!(
            bucket,
            "link"
                | "link-send"
                | "link-per-link"
                | "signin"
                | "signin-link"
                | "signin-poll"
                | "pair"
                | "pair-per-invitation"
                | "recovery"
                // Per address only (review HO-1): a server-wide junk
                // bucket is not needed, as signed webhooks never spend.
                | "webhook-bad"
                // Keyed by a household's own destination: nobody else's.
                | "reminders-put"
                // Per household, after the signature (review HO-8).
                | "archive"
                | "destination"
                | "labels"
        ) {
            return true;
        }
        let g = global_rule(bucket);
        let global = self
            .buckets
            .entry((bucket, "*".to_string()))
            .or_insert((g.0, now_ms));
        take(global, g, now_ms)
    }

    /// Whether this address still has a token in `bucket`, spending
    /// nothing (its own bucket only; the server-wide one is not looked at,
    /// so junk elsewhere cannot make this refuse anyone).
    pub fn peek(&self, bucket: &'static str, ip: &str, now_ms: u64) -> bool {
        let r = rule(bucket);
        match self.buckets.get(&(bucket, client_key(ip))) {
            None => true,
            Some(&(tokens, at)) => {
                let elapsed = now_ms.saturating_sub(at) as f64 / 60_000.0;
                (tokens + elapsed * r.1).min(r.0) >= 1.0
            }
        }
    }

    pub fn len(&self) -> usize {
        self.buckets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buckets.is_empty()
    }
}

/// An address range, `192.168.1.0/24` or `fd00::/8` (or one address),
/// for `--trusted-proxy` (review SV-5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cidr {
    addr: IpAddr,
    bits: u8,
}

impl std::str::FromStr for Cidr {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let bad = || format!("{s:?} is not an address or an address range like 10.0.0.0/8");
        let (a, bits) = match s.trim().split_once('/') {
            Some((a, b)) => (a, Some(b.parse::<u8>().map_err(|_| bad())?)),
            None => (s.trim(), None),
        };
        let addr: IpAddr = a.parse().map_err(|_| bad())?;
        let max = if addr.is_ipv4() { 32 } else { 128 };
        let bits = bits.unwrap_or(max);
        if bits > max {
            return Err(bad());
        }
        Ok(Cidr { addr, bits })
    }
}

impl Cidr {
    pub fn contains(&self, ip: IpAddr) -> bool {
        let ip = canonical(ip);
        match (canonical(self.addr), ip) {
            (IpAddr::V4(n), IpAddr::V4(a)) => {
                let m = u32::MAX.checked_shl(32 - self.bits as u32).unwrap_or(0);
                u32::from(n) & m == u32::from(a) & m
            }
            (IpAddr::V6(n), IpAddr::V6(a)) => {
                let m = u128::MAX.checked_shl(128 - self.bits as u32).unwrap_or(0);
                u128::from(n) & m == u128::from(a) & m
            }
            _ => false,
        }
    }
}

/// An IPv4 address written as IPv6 (`::ffff:a.b.c.d`) as plain IPv4.
pub fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(ip),
        v4 => v4,
    }
}

/// The client's address (review SV-5). The socket's peer, unless the
/// server runs behind a proxy (`behind_proxy`) and this request came from
/// that proxy (this machine, or an address in `trusted`): then the
/// address the proxy put at the end of `X-Forwarded-For`. Proxies append,
/// so the last entry of the last header line is the one the nearest proxy
/// wrote; anything a client sent itself comes before it. A value that is
/// not an address is never used: the peer's address is. `peer` is `None`
/// only for a request handed to the router in-process (tests), which has
/// no socket to check, and is then treated as coming from this machine.
pub fn client_ip<'a>(
    peer: Option<IpAddr>,
    forwarded: impl Iterator<Item = &'a [u8]>,
    behind_proxy: bool,
    trusted: &[Cidr],
) -> IpAddr {
    let fallback = peer
        .map(canonical)
        .unwrap_or(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
    let from_proxy = match peer {
        None => true,
        Some(p) => {
            p.is_loopback() || canonical(p).is_loopback() || trusted.iter().any(|c| c.contains(p))
        }
    };
    if !behind_proxy || !from_proxy {
        return fallback;
    }
    forwarded
        .last()
        .and_then(|line| std::str::from_utf8(line).ok())
        .and_then(|line| line.rsplit(',').next())
        .and_then(|v| v.trim().parse::<IpAddr>().ok())
        .map(canonical)
        .unwrap_or(fallback)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_keys() {
        assert_eq!(network_key("2001:db8:1:2::5"), "2001:db8:1::/48");
        assert_eq!(network_key("2001:db8:1:ffff::5"), "2001:db8:1::/48");
        assert_eq!(network_key("198.51.100.7"), "198.51.100.0/24");
        assert_eq!(network_key("::ffff:198.51.100.7"), "198.51.100.0/24");
    }

    #[test]
    fn client_address_is_believed_only_from_a_trusted_proxy() {
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        let lo = Some(ip("127.0.0.1"));
        let none: &[Cidr] = &[];
        let xff = |lines: &'static [&'static str]| lines.iter().map(|l| l.as_bytes());
        // Two header lines: the forged first line loses; the proxy's last
        // entry of the last line wins.
        assert_eq!(
            client_ip(lo, xff(&["6.6.6.6", "1.1.1.1, 203.0.113.7"]), true, none),
            ip("203.0.113.7")
        );
        // Not an address: the peer's address, never the string.
        assert_eq!(
            client_ip(lo, xff(&["not-an-ip"]), true, none),
            ip("127.0.0.1")
        );
        let peer = Some(ip("198.51.100.4"));
        // A peer that is not this machine nor a trusted proxy: ignored.
        assert_eq!(
            client_ip(peer, xff(&["203.0.113.7"]), true, none),
            ip("198.51.100.4")
        );
        let trusted: Vec<Cidr> = vec!["198.51.100.0/24".parse().unwrap()];
        assert_eq!(
            client_ip(peer, xff(&["203.0.113.7"]), true, &trusted),
            ip("203.0.113.7")
        );
        // Not behind a proxy: never believed, even from this machine.
        assert_eq!(
            client_ip(lo, xff(&["203.0.113.7"]), false, none),
            ip("127.0.0.1")
        );
        // IPv4 as IPv6 counts as IPv4.
        assert_eq!(
            client_ip(
                Some(ip("::ffff:127.0.0.1")),
                xff(&["2001:db8::1"]),
                true,
                none
            ),
            ip("2001:db8::1")
        );
    }

    #[test]
    fn ranges() {
        let c: Cidr = "10.1.0.0/16".parse().unwrap();
        assert!(c.contains("10.1.200.3".parse().unwrap()));
        assert!(c.contains("::ffff:10.1.0.9".parse().unwrap()));
        assert!(!c.contains("10.2.0.1".parse().unwrap()));
        let c: Cidr = "fd00::/8".parse().unwrap();
        assert!(c.contains("fd12::1".parse().unwrap()));
        assert!(!c.contains("fe80::1".parse().unwrap()));
        let one: Cidr = "192.0.2.1".parse().unwrap();
        assert!(one.contains("192.0.2.1".parse().unwrap()));
        assert!(!one.contains("192.0.2.2".parse().unwrap()));
        assert!(
            "0.0.0.0/0"
                .parse::<Cidr>()
                .unwrap()
                .contains("8.8.8.8".parse().unwrap())
        );
        assert!("10.0.0.0/33".parse::<Cidr>().is_err());
        assert!("proxy".parse::<Cidr>().is_err());
    }

    #[test]
    fn peeking_spends_nothing() {
        let mut l = Limiter::default();
        for _ in 0..5 {
            assert!(l.peek("create-bad", "1.2.3.4", 0));
            assert!(l.allow("create-bad", "1.2.3.4", 0));
        }
        assert!(!l.peek("create-bad", "1.2.3.4", 0));
        assert!(l.peek("create-bad", "1.2.3.5", 0), "per address");
        assert!(l.peek("create-bad", "1.2.3.4", 13 * 60_000), "refills");
    }

    #[test]
    fn buckets_drain_and_refill() {
        let mut l = Limiter::default();
        for _ in 0..30 {
            assert!(l.allow("pair", "1.2.3.4", 0));
        }
        assert!(!l.allow("pair", "1.2.3.4", 0));
        assert!(l.allow("pair", "5.6.7.8", 0), "per address");
        assert!(l.allow("pair", "1.2.3.4", 2_000), "refills");
    }

    #[test]
    fn ipv6_counts_per_64_and_memory_is_bounded() {
        let mut l = Limiter::default();
        for i in 0..30 {
            assert!(l.allow("pair", &format!("2001:db8:1:2::{i:x}"), 0));
        }
        assert!(!l.allow("pair", "2001:db8:1:2:ffff::1", 0), "same /64");
        for i in 0..30_000u32 {
            let _ = l.allow(
                "other",
                &format!("10.{}.{}.{}", i >> 16, (i >> 8) & 255, i & 255),
                i as u64 * 10_000,
            );
        }
        assert!(l.len() <= MAX_KEYS + 2);
        // The global bucket stops a flood of junk from many addresses.
        let mut l = Limiter::default();
        let ok = (0..1000)
            .filter(|i| l.allow("pair-bad", &format!("10.0.{}.{}", i / 250, i % 250), 0))
            .count();
        assert_eq!(ok, 300);
        // Real pairings have no server-wide ceiling (SV-4).
        let ok = (0..1000)
            .filter(|i| l.allow("pair", &format!("10.0.{}.{}", i / 250, i % 250), 0))
            .count();
        assert_eq!(ok, 1000);
        // N4: one address hammering does not use up everyone's allowance.
        let mut l = Limiter::default();
        for _ in 0..10_000 {
            let _ = l.allow("pair", "203.0.113.9", 0);
        }
        assert!(
            l.allow("pair", "198.51.100.1", 0),
            "another address still gets in"
        );
    }
}
