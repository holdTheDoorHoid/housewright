//! The tenant page (`/l/`) as a fixed, checkable release (Phase 11; Q-42,
//! D-216).
//!
//! On a server someone else runs (Housewright hosting), the operator serves
//! the page a tenant or contractor types into. A changed page could read
//! what they type before it is encrypted. So the page is published as a
//! release: a manifest of the SHA-256 of every file the page is made of,
//! plus the exact Content Security Policy header, hashed into one digest
//! and (once the owner has a release key) signed with Ed25519.
//!
//! The page has no build step: its files are the bytes in
//! `crates/server/page/`, compiled into both the server and every
//! household app from the same source. A household app therefore knows
//! the digest of its own release without trusting anyone, and checks the
//! copy the server actually serves against it (or against a newer release
//! signed by a key the app trusts) before offering hosted links.
//!
//! Anyone can recompute the digest: `sha256sum crates/server/page/*` gives
//! the file hashes; `housewright-server page-release` prints the manifest.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::encoding::{hex, unhex_array};
use crate::primitives::sha256;
use crate::{CryptoError, Result};

/// The files of the page, by the path they are served at under `/l/`.
pub const FILES: [(&str, &[u8], &str); 4] = [
    (
        "",
        include_bytes!("../../server/page/index.html"),
        "text/html; charset=utf-8",
    ),
    (
        "report.js",
        include_bytes!("../../server/page/report.js"),
        "text/javascript; charset=utf-8",
    ),
    (
        "link-crypto.js",
        include_bytes!("../../server/page/link-crypto.js"),
        "text/javascript; charset=utf-8",
    ),
    (
        "report.css",
        include_bytes!("../../server/page/report.css"),
        "text/css; charset=utf-8",
    ),
];

/// The page's Content Security Policy (D-180): its own scripts and styles
/// only, no inline code, no frames, nothing sent anywhere but this server,
/// photos shown only from `blob:` and `data:` URLs the page makes itself.
/// Part of the release: a server that loosened it would no longer match.
pub const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob: data:; connect-src 'self'; form-action 'none'; frame-ancestors 'none'; base-uri 'none'";

/// The domain-separation prefix of a release signature.
const SIG_LABEL: &str = "housewright tenant page release v2\n";

/// The release number of the page compiled into this build. Raise it with
/// every change to `crates/server/page/` (a test pins the digest it
/// belongs to). Signed releases carry their number, and an app never
/// accepts a signed release older than its own or than the newest it has
/// accepted (review N5: no rollback to an old signed page).
///
/// Release 2 (2026-11-29): signed link manifests, HWM2 (review CR-2, CR-3).
/// Release 3 (2026-11-30): "Report a problem" stickers (D-352): the page
/// reads an optional sticker hint after the link (`#<link>.<hint>`) and
/// offers that thing; links without a hint open exactly as before.
pub const PAGE_RELEASE: u64 = 3;

/// The oldest page release that understands sticker links (D-352). The
/// app prints "Report a problem" stickers only for a server whose page is
/// a genuine release at least this new: an older page cannot open a link
/// with a hint after it.
pub const STICKER_PAGE_RELEASE: u64 = 3;

/// The digest of release [`PAGE_RELEASE`]; a test fails when the page
/// changes without the number moving.
pub const PAGE_RELEASE_DIGEST: &str =
    "d05de796d3e16fece22b30c77d979d61d8e90db8d4b1d5c0f35d25373590e01e";

/// Public Ed25519 keys (hex) whose signed page releases this build
/// accepts besides its own. Empty until the owner makes the offline
/// release key (docs/GO-LIVE.md, "Tenant page release key"); until then
/// only the page this app was built with is accepted.
pub const TRUSTED_RELEASE_KEYS: &[&str] = &[];

/// What a release is made of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageManifest {
    pub v: u32,
    pub name: String,
    /// The Housewright version the page shipped with (for people; the
    /// digest is what is checked).
    pub version: String,
    pub csp: String,
    /// Served path under `/l/` to the file's SHA-256 (hex).
    pub files: BTreeMap<String, String>,
}

impl PageManifest {
    /// The manifest of the page compiled into this build.
    pub fn current() -> Self {
        Self::of(
            FILES.iter().map(|(p, b, _)| (p.to_string(), b.to_vec())),
            CSP,
            env!("CARGO_PKG_VERSION"),
        )
    }

    /// The manifest of some files and a CSP header (what a server served).
    pub fn of(
        files: impl IntoIterator<Item = (String, Vec<u8>)>,
        csp: &str,
        version: &str,
    ) -> Self {
        PageManifest {
            v: 1,
            name: "housewright-tenant-page".into(),
            version: version.into(),
            csp: csp.into(),
            files: files
                .into_iter()
                .map(|(p, b)| (p, hex(&sha256(&b))))
                .collect(),
        }
    }

    /// One SHA-256 over the CSP and every file hash, in path order. The
    /// version text is not part of it, so the same bytes always give the
    /// same digest.
    pub fn digest(&self) -> String {
        let mut parts: Vec<Vec<u8>> = vec![self.csp.as_bytes().to_vec()];
        for (p, h) in &self.files {
            parts.push(p.as_bytes().to_vec());
            parts.push(h.as_bytes().to_vec());
        }
        let refs: Vec<&[u8]> = parts.iter().map(|p| p.as_slice()).collect();
        hex(&sha256(&crate::primitives::transcript(
            "housewright tenant page manifest v1",
            &refs,
        )))
    }
}

/// What the server publishes at `/l/release.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageRelease {
    pub manifest: PageManifest,
    pub digest: String,
    /// The release number (monotonic; signed with the digest).
    #[serde(default)]
    pub release: u64,
    /// Ed25519 over the label and the digest (hex), when signed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    /// The signing key (hex), when signed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

impl PageRelease {
    pub fn unsigned(manifest: PageManifest) -> Self {
        let digest = manifest.digest();
        PageRelease {
            manifest,
            digest,
            release: PAGE_RELEASE,
            signature: None,
            key: None,
        }
    }

    /// Sign with an Ed25519 seed (the offline release key).
    pub fn sign(manifest: PageManifest, release: u64, seed: &[u8; 32]) -> Self {
        let sk = ed25519_dalek::SigningKey::from_bytes(seed);
        let digest = manifest.digest();
        let msg = format!("{SIG_LABEL}{release}\n{digest}");
        let sig = ed25519_dalek::Signer::sign(&sk, msg.as_bytes());
        PageRelease {
            manifest,
            digest,
            release,
            signature: Some(hex(&sig.to_bytes())),
            key: Some(hex(sk.verifying_key().as_bytes())),
        }
    }

    /// Check the signature against the given trusted keys (hex). The key
    /// named in the release must be one of them.
    pub fn verify(&self, trusted: &[&str]) -> Result<()> {
        if self.manifest.digest() != self.digest {
            return Err(CryptoError::Rejected(
                "the release's digest does not match its files".into(),
            ));
        }
        let (Some(sig), Some(key)) = (&self.signature, &self.key) else {
            return Err(CryptoError::Signature);
        };
        if !trusted.iter().any(|t| t.eq_ignore_ascii_case(key)) {
            return Err(CryptoError::Rejected(
                "the release is signed by a key this app does not trust".into(),
            ));
        }
        let pk: [u8; 32] = unhex_array(key)?;
        let sig: [u8; 64] = unhex_array(sig)?;
        crate::keys::verify(
            &pk,
            format!("{SIG_LABEL}{}\n{}", self.release, self.digest).as_bytes(),
            &sig,
        )
    }
}

/// The verdict on what a server serves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageCheck {
    /// True only when every file and the CSP header match a release this
    /// app accepts.
    pub matches: bool,
    /// `same_as_app`, `signed_release` or `differs`.
    pub how: String,
    /// The digest of what was served.
    pub served_digest: String,
    /// The digest of this app's own release.
    pub app_digest: String,
    /// Paths (or `csp`) that differ from this app's own release.
    pub differing: Vec<String>,
    /// The release number accepted (to remember as the new minimum).
    #[serde(default)]
    pub release: u64,
    /// The page is a genuine release, but older than one this device has
    /// already accepted from this server (review N5, pass 2 P6): links
    /// pause until the person says to trust this server's page again.
    #[serde(default)]
    pub rolled_back: bool,
    /// The release number of what the server serves, when it is a genuine
    /// release (this app's own, or signed by a trusted key); 0 otherwise.
    #[serde(default)]
    pub served_release: u64,
    /// The newest release this device has accepted from this server (set
    /// by the app, for the "trust again" screen; review pass 3, Q4).
    #[serde(default)]
    pub seen_release: u64,
}

/// Judge the served files (path under `/l/` to bytes), the served CSP
/// header and the release the server published (if any).
pub fn check_served(
    served: &BTreeMap<String, Vec<u8>>,
    csp_header: &str,
    release: Option<&PageRelease>,
    trusted: &[&str],
    min_release: u64,
) -> PageCheck {
    let mine = PageManifest::current();
    let got = PageManifest::of(
        served.iter().map(|(p, b)| (p.clone(), b.clone())),
        csp_header,
        "",
    );
    let served_digest = got.digest();
    let app_digest = mine.digest();
    let mut differing: Vec<String> = mine
        .files
        .iter()
        .filter(|(p, h)| got.files.get(*p) != Some(*h))
        .map(|(p, _)| {
            if p.is_empty() {
                "index.html".into()
            } else {
                p.clone()
            }
        })
        .collect();
    differing.extend(
        got.files
            .keys()
            .filter(|p| !mine.files.contains_key(*p))
            .cloned(),
    );
    if got.csp != mine.csp {
        differing.push("csp".into());
    }
    let signed_ok = release.filter(|r| {
        r.digest == served_digest && r.release > PAGE_RELEASE && r.verify(trusted).is_ok()
    });
    let mut rolled_back = false;
    let served_release = if served_digest == app_digest {
        PAGE_RELEASE
    } else {
        signed_ok.map(|r| r.release).unwrap_or(0)
    };
    let (matches, how, accepted) = if served_digest == app_digest {
        if PAGE_RELEASE >= min_release {
            (true, "same_as_app", PAGE_RELEASE)
        } else {
            rolled_back = true;
            (false, "older_than_seen", 0)
        }
    } else if let Some(r) = signed_ok {
        if r.release >= min_release {
            (true, "signed_release", r.release)
        } else {
            rolled_back = true;
            (false, "older_than_seen", 0)
        }
    } else {
        (false, "differs", 0)
    };
    PageCheck {
        served_release,
        seen_release: min_release,
        rolled_back,
        release: accepted,
        matches,
        how: how.into(),
        served_digest,
        app_digest,
        differing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn served() -> BTreeMap<String, Vec<u8>> {
        FILES
            .iter()
            .map(|(p, b, _)| (p.to_string(), b.to_vec()))
            .collect()
    }

    #[test]
    fn the_apps_own_page_matches() {
        let c = check_served(&served(), CSP, None, &[], 0);
        assert!(c.matches);
        assert_eq!(c.how, "same_as_app");
        assert!(c.differing.is_empty());
    }

    #[test]
    fn a_changed_file_or_a_loosened_csp_does_not() {
        let mut s = served();
        s.get_mut("report.js").unwrap().extend_from_slice(b"\n//x");
        let c = check_served(&s, CSP, None, &[], 0);
        assert!(!c.matches);
        assert_eq!(c.differing, vec!["report.js".to_string()]);
        let c = check_served(&served(), "default-src *", None, &[], 0);
        assert!(!c.matches);
        assert_eq!(c.differing, vec!["csp".to_string()]);
        // A missing file is a difference too.
        let mut s = served();
        s.remove("report.css");
        assert!(!check_served(&s, CSP, None, &[], 0).matches);
    }

    #[test]
    fn a_newer_page_is_accepted_only_when_signed_by_a_trusted_key() {
        let mut s = served();
        s.get_mut("report.css")
            .unwrap()
            .extend_from_slice(b"\n/* v2 */");
        let m = PageManifest::of(s.clone(), CSP, "9.9.9");
        let seed = [7u8; 32];
        // Numbers relative to this build's own release.
        let n = PAGE_RELEASE;
        let r = PageRelease::sign(m.clone(), n + 1, &seed);
        let key = r.key.clone().unwrap();
        assert!(check_served(&s, CSP, Some(&r), &[key.as_str()], 0).matches);
        assert_eq!(
            check_served(&s, CSP, Some(&r), &[key.as_str()], 0).how,
            "signed_release"
        );
        // Untrusted key, unsigned, or a forged digest: refused.
        assert!(!check_served(&s, CSP, Some(&r), &["00".repeat(32).as_str()], 0).matches);
        assert!(
            !check_served(
                &s,
                CSP,
                Some(&PageRelease::unsigned(m.clone())),
                &[key.as_str()],
                0
            )
            .matches
        );
        let mut forged = r.clone();
        forged.manifest.csp = "default-src *".into();
        assert!(forged.verify(&[key.as_str()]).is_err());
        // Review N5: the number is signed, and old releases are refused.
        let mut renumbered = r.clone();
        renumbered.release = n + 8;
        assert!(renumbered.verify(&[key.as_str()]).is_err());
        assert_eq!(
            check_served(&s, CSP, Some(&r), &[key.as_str()], 0).release,
            n + 1
        );
        assert!(
            !check_served(&s, CSP, Some(&r), &[key.as_str()], n + 2).matches,
            "rollback"
        );
        let stale = PageRelease::sign(m, n, &seed);
        assert!(
            !check_served(&s, CSP, Some(&stale), &[key.as_str()], 0).matches,
            "not newer than the app's own"
        );
        // The app's own page after a newer one was accepted: a rollback too,
        // and said so (so the app can offer "trust this server again").
        let c = check_served(&served(), CSP, None, &[], n + 1);
        assert!(!c.matches && c.rolled_back);
        assert!(
            !check_served(&s, CSP, None, &[], 0).rolled_back,
            "a changed page is not a rollback"
        );
    }

    #[test]
    fn the_release_number_moves_with_the_page() {
        assert_eq!(
            PageManifest::current().digest(),
            PAGE_RELEASE_DIGEST,
            "crates/server/page changed: raise PAGE_RELEASE and set PAGE_RELEASE_DIGEST"
        );
    }

    #[test]
    fn the_digest_ignores_the_version_text() {
        let a = PageManifest::of(served(), CSP, "1");
        let b = PageManifest::of(served(), CSP, "2");
        assert_eq!(a.digest(), b.digest());
        assert_eq!(a.digest(), PageManifest::current().digest());
    }
}
