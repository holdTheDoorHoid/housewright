//! How a version of the library travels: one gzip-compressed JSON file
//! holding every TOML file's text (a *bundle*), and, for updates, a small
//! *release manifest* (`latest.json`) naming the newest bundle with its size
//! and SHA-256.
//!
//! The same bundle format is compiled into the app (built from the vendored
//! snapshot in `library/` by `crates/api/build.rs`) and downloaded by
//! "Get appliance library updates". Everything here is pure: bytes in,
//! values out, with hard size limits so a hostile file cannot exhaust
//! memory.

use std::collections::BTreeMap;
use std::io::Read;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const BUNDLE_FORMAT: &str = "housewright-library-bundle";
pub const MANIFEST_FORMAT: &str = "housewright-library-release";

/// A downloaded bundle may be at most this big, compressed.
pub const MAX_COMPRESSED: usize = 2 * 1024 * 1024;
/// ... and this big once decompressed.
pub const MAX_DECOMPRESSED: usize = 8 * 1024 * 1024;
/// At most this many files, each at most this big.
pub const MAX_FILES: usize = 5000;
pub const MAX_FILE_BYTES: usize = 64 * 1024;
/// A release manifest is tiny.
pub const MAX_MANIFEST: usize = 4096;

/// One version of the library: file path -> TOML text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bundle {
    pub format: String,
    pub bundle: u32,
    pub files: BTreeMap<String, String>,
}

/// Paths a bundle may hold: the snapshot record, the two reference files,
/// and categories, brands and families named by valid ids.
pub fn path_allowed(path: &str) -> bool {
    fn stem(s: &str) -> Option<&str> {
        s.strip_suffix(".toml")
            .filter(|x| super::check::valid_id(x))
    }
    match path.split('/').collect::<Vec<_>>().as_slice() {
        ["SNAPSHOT.toml"] => true,
        ["reference", "templates.toml" | "domains.toml"] => true,
        ["categories", f] | ["brands", f] => stem(f).is_some(),
        ["families", b, f] => super::check::valid_id(b) && stem(f).is_some(),
        _ => false,
    }
}

impl Bundle {
    pub fn new(files: BTreeMap<String, String>) -> Self {
        Self {
            format: BUNDLE_FORMAT.into(),
            bundle: 1,
            files,
        }
    }

    /// Gzip-compressed JSON.
    pub fn to_gz(&self) -> Vec<u8> {
        use std::io::Write;
        let json = serde_json::to_vec(self).expect("a bundle serialises");
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        enc.write_all(&json).expect("writing to memory");
        enc.finish().expect("writing to memory")
    }

    /// Read a gzip-compressed bundle, refusing anything over the limits or
    /// any path a bundle may not hold.
    pub fn from_gz(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_COMPRESSED {
            return Err(format!(
                "the library file is {} bytes; at most {MAX_COMPRESSED} are accepted",
                bytes.len()
            ));
        }
        let mut json = Vec::new();
        flate2::read::GzDecoder::new(bytes)
            .take(MAX_DECOMPRESSED as u64 + 1)
            .read_to_end(&mut json)
            .map_err(|e| format!("the library file is not gzip data ({e})"))?;
        if json.len() > MAX_DECOMPRESSED {
            return Err("the library file unpacks to more than the limit".into());
        }
        Self::from_json(&json)
    }

    /// The uncompressed JSON (kept on the device after an update).
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("a bundle serialises")
    }

    /// Read uncompressed bundle JSON, with the same limits and path rules.
    pub fn from_json(json: &[u8]) -> Result<Self, String> {
        if json.len() > MAX_DECOMPRESSED {
            return Err("the library file is larger than the limit".into());
        }
        let b: Bundle = serde_json::from_slice(json)
            .map_err(|e| format!("the library file is not a library bundle ({e})"))?;
        if b.format != BUNDLE_FORMAT || b.bundle != 1 {
            return Err(format!(
                "the library file is format '{}' {}, which this app does not read",
                b.format, b.bundle
            ));
        }
        if b.files.len() > MAX_FILES {
            return Err("the library file holds too many files".into());
        }
        for (path, text) in &b.files {
            if !path_allowed(path) {
                return Err(format!(
                    "the library file holds an unexpected path '{path}'"
                ));
            }
            if text.len() > MAX_FILE_BYTES {
                return Err(format!("{path} is larger than {MAX_FILE_BYTES} bytes"));
            }
        }
        Ok(b)
    }
}

/// `latest.json`: what the newest published library is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub format: String,
    /// The library file format the bundle's files use (`format = 1`).
    pub library_format: u32,
    pub version: String,
    pub commit: String,
    pub published: String,
    /// File name of the bundle, beside `latest.json`.
    pub bundle: String,
    /// Lowercase hex SHA-256 of the bundle file as downloaded.
    pub sha256: String,
    pub size: u64,
    /// The last day (`2027-03-01`, UTC) the note may be used (TL-1): set
    /// when the owner signs it, so an old note cannot be replayed for ever.
    /// Empty in an unsigned note.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub not_after: String,
    /// Ed25519 signature (hex) over every field above
    /// (`housewright_crypto::library`), when signed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sig: Option<String>,
    /// The public key (hex) that made `sig`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.len() > MAX_MANIFEST {
            return Err("the release note is too large".into());
        }
        let m: Manifest = serde_json::from_str(text)
            .map_err(|e| format!("the release note is not readable ({e})"))?;
        if m.format != MANIFEST_FORMAT {
            return Err("the release note is not a library release".into());
        }
        if m.library_format != 1 {
            return Err(format!(
                "the newest library uses format {}; this version of the app reads format 1. An app update will bring it.",
                m.library_format
            ));
        }
        parse_version(&m.version).ok_or_else(|| format!("'{}' is not a version", m.version))?;
        let name_ok = m
            .bundle
            .strip_prefix("library-")
            .and_then(|s| s.strip_suffix(".json.gz"))
            .is_some_and(|v| parse_version(v).is_some());
        if !name_ok {
            return Err(format!("'{}' is not a library file name", m.bundle));
        }
        if m.sha256.len() != 64
            || !m
                .sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err("the release note's checksum is malformed".into());
        }
        if m.size == 0 || m.size > MAX_COMPRESSED as u64 {
            return Err(format!(
                "the library file would be {} bytes; too large",
                m.size
            ));
        }
        if m.commit.is_empty() || !m.commit.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("the release note's commit is malformed".into());
        }
        Ok(m)
    }

    /// Does `bytes` match what this manifest promised?
    pub fn verify(&self, bytes: &[u8]) -> Result<(), String> {
        if bytes.len() as u64 != self.size {
            return Err(format!(
                "the library file is {} bytes, but the release says {}; not used",
                bytes.len(),
                self.size
            ));
        }
        if sha256_hex(bytes) != self.sha256 {
            return Err("the library file does not match its checksum; not used".into());
        }
        Ok(())
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `2026.11.28.1` -> [2026, 11, 28, 1]. At most six parts.
pub fn parse_version(v: &str) -> Option<Vec<u32>> {
    let parts: Option<Vec<u32>> = v.split('.').map(|p| p.parse().ok()).collect();
    parts.filter(|p| !p.is_empty() && p.len() <= 6)
}

/// A library update may be dated at most this many days after the
/// device's own clock (TL-2). Releases are dated the day they are made, so
/// a week covers time zones and a clock that is a few days slow.
pub const MAX_DAYS_AHEAD_OF_CLOCK: i64 = 7;
/// ... and at most this many days after the snapshot the app shipped with
/// (about ten years): only a device whose clock is far wrong ever meets
/// this limit, and it stops such a device accepting a version so far ahead
/// that it would block every real update after it.
pub const MAX_DAYS_AHEAD_OF_SHIPPED: i64 = 3653;
/// A day's releases are numbered from 1; no day has this many.
pub const MAX_RELEASES_A_DAY: u32 = 999;

/// The date and same-day release number of a library version written the
/// way real releases are: `2026.11.28` or `2026.11.28.3` (year, month, day,
/// and optionally the release of that day). `None` for anything else,
/// including dates that do not exist (`2026.2.30`).
pub fn dated_version(v: &str) -> Option<(jiff::civil::Date, u32)> {
    let p = parse_version(v)?;
    let (y, m, d, n) = match p.as_slice() {
        [y, m, d] => (*y, *m, *d, 0),
        [y, m, d, n] if (1..=MAX_RELEASES_A_DAY).contains(n) => (*y, *m, *d, *n),
        _ => return None,
    };
    if !(2000..=9999).contains(&y) {
        return None;
    }
    let date = jiff::civil::Date::new(
        i16::try_from(y).ok()?,
        i8::try_from(m).ok()?,
        i8::try_from(d).ok()?,
    )
    .ok()?;
    Some((date, n))
}

/// Why a library version may not be used on this device, if it may not
/// (TL-2): it must be dated the way releases are, no more than
/// [`MAX_DAYS_AHEAD_OF_CLOCK`] days after the device's clock (`now_ms`, a
/// parameter: the core never reads the clock), and no more than
/// [`MAX_DAYS_AHEAD_OF_SHIPPED`] days after the version the app shipped
/// with. Without these, one release numbered `4294967295` (or dated in the
/// year 9999) would be "newer" than every real release that followed and
/// freeze the library on every device that took it.
pub fn version_problem(v: &str, shipped: &str, now_ms: u64) -> Option<String> {
    let Some((date, _)) = dated_version(v) else {
        return Some(format!(
            "'{v}' is not a library version (a date like 2026.11.28, optionally with a release number)"
        ));
    };
    let now = jiff::Timestamp::from_millisecond(i64::try_from(now_ms).unwrap_or(i64::MAX))
        .unwrap_or(jiff::Timestamp::MAX);
    let today = crate::schedule::civil_date(now, &jiff::tz::TimeZone::UTC);
    let days_after = |base: jiff::civil::Date| {
        base.until(date)
            .map(|span| i64::from(span.get_days()))
            .unwrap_or(i64::MAX)
    };
    if days_after(today) > MAX_DAYS_AHEAD_OF_CLOCK {
        return Some(format!(
            "version {v} is dated after today ({today}); check this device's date"
        ));
    }
    if let Some((shipped, _)) = dated_version(shipped)
        && days_after(shipped) > MAX_DAYS_AHEAD_OF_SHIPPED
    {
        return Some(format!(
            "version {v} is dated more than ten years after this app's own library; check this device's date"
        ));
    }
    None
}

/// A signed release note may be used for at most this many days after the
/// day it was published (TL-1). The owner signs with 90 days (the
/// `library-sync sign` default) and renews by signing again; this cap only
/// stops a note being signed, by mistake, to last for years.
pub const MAX_NOTE_DAYS: i64 = 180;

/// A `YYYY-MM-DD` date, exactly.
pub fn plain_date(s: &str) -> Option<jiff::civil::Date> {
    let b = s.as_bytes();
    let shape = b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
    if !shape {
        return None;
    }
    s.parse().ok()
}

/// Why a signed release note's dates make it unusable today, if they do
/// (TL-1): `published` must be a date no more than
/// [`MAX_DAYS_AHEAD_OF_CLOCK`] days after the device's clock; `not_after`
/// a date from `published` to [`MAX_NOTE_DAYS`] days after it; and today
/// (UTC, from `now_ms`, a parameter: the core never reads the clock) must
/// not be after `not_after`. Checked before anything is downloaded; not
/// checked again for a library already in use (it stays in use).
pub fn note_dates_problem(published: &str, not_after: &str, now_ms: u64) -> Option<String> {
    let Some(published_on) = plain_date(published) else {
        return Some(format!(
            "its publication date '{published}' is not a date like 2026-12-01"
        ));
    };
    let Some(last) = plain_date(not_after) else {
        return Some("it has no valid last day of use (not_after)".into());
    };
    let now = jiff::Timestamp::from_millisecond(i64::try_from(now_ms).unwrap_or(i64::MAX))
        .unwrap_or(jiff::Timestamp::MAX);
    let today = crate::schedule::civil_date(now, &jiff::tz::TimeZone::UTC);
    let days = |from: jiff::civil::Date, to: jiff::civil::Date| {
        from.until(to)
            .map(|span| i64::from(span.get_days()))
            .unwrap_or(i64::MAX)
    };
    if days(today, published_on) > MAX_DAYS_AHEAD_OF_CLOCK {
        return Some(format!(
            "it is dated {published_on}, after today ({today}); check this device's date"
        ));
    }
    let span = days(published_on, last);
    if !(0..=MAX_NOTE_DAYS).contains(&span) {
        return Some(format!(
            "its last day of use ({last}) is not within {MAX_NOTE_DAYS} days of its publication ({published_on})"
        ));
    }
    if today > last {
        return Some(format!(
            "its release note expired on {last} and has not been renewed by the library's publisher; the library on this device stays as it is"
        ));
    }
    None
}

/// Is version `a` newer than `b`? (Unparseable versions are never newer.)
pub fn is_newer(a: &str, b: &str) -> bool {
    match (parse_version(a), parse_version(b)) {
        (Some(a), Some(b)) => a > b,
        (Some(_), None) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(is_newer("2026.12.1", "2026.11.28"));
        assert!(is_newer("2026.11.28.1", "2026.11.28"));
        assert!(!is_newer("2026.11.28", "2026.11.28"));
        assert!(!is_newer("2026.2.1", "2026.11.28"));
        assert!(!is_newer("x", "2026.11.28"));
        assert!(parse_version("1.2.3.4.5.6.7").is_none());
    }

    /// TL-2: only dated versions, not far in the future.
    #[test]
    fn tl2_versions_are_real_recent_dates() {
        // 2026-11-27 12:00 UTC.
        let now = 1_795_780_800_000;
        let shipped = "2026.11.28";
        for ok in [
            "2026.11.28",
            "2026.11.28.3",
            "2026.12.1",
            "2026.12.04.999",
            "2020.1.1",
        ] {
            assert_eq!(version_problem(ok, shipped, now), None, "{ok}");
        }
        for bad in [
            "4294967295",
            "2026.11.28.4294967295",
            "2026.11.28.0",
            "2026.11.28.1000",
            "2026.11.28.1.1",
            "2026.11",
            "2026.2.30",
            "2026.13.1",
            "1999.12.31",
            "2026.12.5",
            "2099.1.1",
            "9999.12.31",
            "x",
        ] {
            assert!(version_problem(bad, shipped, now).is_some(), "{bad}");
        }
        // A clock set far ahead still cannot take a version years past
        // the app's own library.
        let far = 4_102_444_800_000; // 2100-01-01
        assert!(version_problem("2099.1.1", shipped, far).is_some());
        assert_eq!(version_problem("2036.11.1", shipped, far), None);
        // Absurd clocks do not panic.
        assert!(version_problem("2026.11.28", shipped, u64::MAX).is_none());
        assert!(version_problem("2026.11.28", shipped, 0).is_some());
    }

    /// TL-1: a release note's dates: not from the future, not expired,
    /// not valid for longer than the cap.
    #[test]
    fn tl1_note_dates() {
        // 2026-11-27 12:00 UTC.
        let now = 1_795_780_800_000;
        assert_eq!(note_dates_problem("2026-11-27", "2027-02-25", now), None);
        assert_eq!(note_dates_problem("2026-12-04", "2026-12-04", now), None);
        assert_eq!(note_dates_problem("2026-06-01", "2026-11-27", now), None);
        for (published, not_after, why) in [
            ("2026-11-27", "", "last day"),
            ("2026-11-27", "2027-2-25", "last day"),
            ("x", "2027-02-25", "not a date"),
            ("2026.11.27", "2027-02-25", "not a date"),
            ("2026-12-05", "2027-02-25", "after today"),
            ("2099-01-01", "2099-01-02", "after today"),
            ("2026-11-01", "2026-11-26", "expired"),
            ("2026-11-27", "2027-05-27", "within 180 days"),
            ("2026-11-27", "2026-11-26", "within 180 days"),
        ] {
            let p = note_dates_problem(published, not_after, now)
                .unwrap_or_else(|| panic!("{published} {not_after} accepted"));
            assert!(p.contains(why), "{published} {not_after}: {p}");
        }
        assert!(plain_date("2026-02-30").is_none());
        // Absurd clocks do not panic.
        assert!(note_dates_problem("2026-11-27", "2027-02-25", u64::MAX).is_some());
        assert!(note_dates_problem("2026-11-27", "2027-02-25", 0).is_some());
    }

    #[test]
    fn signed_fields_round_trip_and_unsigned_notes_still_parse() {
        let m = format!(
            r#"{{"format":"{MANIFEST_FORMAT}","library_format":1,"version":"2026.12.1","commit":"abc123","published":"2026-12-01","bundle":"library-2026.12.1.json.gz","sha256":"{}","size":5,"not_after":"2027-03-01","sig":"aa","key":"bb"}}"#,
            sha256_hex(b"hello")
        );
        let m = Manifest::parse(&m).unwrap();
        assert_eq!(m.not_after, "2027-03-01");
        assert_eq!(m.sig.as_deref(), Some("aa"));
        assert_eq!(
            Manifest::parse(&serde_json::to_string(&m).unwrap()).unwrap(),
            m
        );
        let unsigned = Manifest {
            not_after: String::new(),
            sig: None,
            key: None,
            ..m
        };
        let text = serde_json::to_string(&unsigned).unwrap();
        assert!(!text.contains("sig") && !text.contains("not_after"));
        assert_eq!(Manifest::parse(&text).unwrap(), unsigned);
    }

    #[test]
    fn paths() {
        assert!(path_allowed("brands/rheem.toml"));
        assert!(path_allowed("families/rheem/xg-gas.toml"));
        assert!(path_allowed("SNAPSHOT.toml"));
        assert!(!path_allowed("families/rheem/../x.toml"));
        assert!(!path_allowed("families/rheem/manual.pdf"));
        assert!(!path_allowed("/etc/passwd"));
        assert!(!path_allowed("reference/other.toml"));
    }

    #[test]
    fn round_trip_and_limits() {
        let mut files = BTreeMap::new();
        files.insert("brands/acme.toml".to_string(), "format = 1".to_string());
        let b = Bundle::new(files);
        let gz = b.to_gz();
        assert_eq!(Bundle::from_gz(&gz).unwrap(), b);
        assert!(Bundle::from_gz(b"not gzip").is_err());

        // A path that may not be in a bundle.
        let mut bad = b.clone();
        bad.files
            .insert("families/acme/manual.pdf".into(), "%PDF".into());
        assert!(
            Bundle::from_gz(&bad.to_gz())
                .unwrap_err()
                .contains("unexpected path")
        );

        // A decompression bomb: small compressed, huge unpacked.
        let mut big = b.clone();
        big.files
            .insert("brands/big.toml".into(), "a".repeat(MAX_DECOMPRESSED + 10));
        assert!(Bundle::from_gz(&big.to_gz()).is_err());
    }

    #[test]
    fn manifests() {
        let body = b"hello";
        let m = format!(
            r#"{{"format":"{MANIFEST_FORMAT}","library_format":1,"version":"2026.12.1","commit":"abc123","published":"2026-12-01","bundle":"library-2026.12.1.json.gz","sha256":"{}","size":5}}"#,
            sha256_hex(body)
        );
        let m = Manifest::parse(&m).unwrap();
        m.verify(body).unwrap();
        assert!(m.verify(b"hellp").unwrap_err().contains("checksum"));
        assert!(m.verify(b"hello!").unwrap_err().contains("bytes"));
        let evil = r#"{"format":"housewright-library-release","library_format":1,"version":"2026.12.1","commit":"abc","published":"x","bundle":"../../evil.json.gz","sha256":"00","size":5}"#;
        assert!(Manifest::parse(evil).is_err());
        let newer_format = r#"{"format":"housewright-library-release","library_format":2,"version":"2026.12.1","commit":"abc","published":"x","bundle":"library-2026.12.1.json.gz","sha256":"00","size":5}"#;
        assert!(
            Manifest::parse(newer_format)
                .unwrap_err()
                .contains("format 2")
        );
    }
}
