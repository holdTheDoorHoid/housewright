//! Signed appliance library releases (TL-1, Q-24).
//!
//! The app can download a newer appliance library from a public GitHub
//! branch. The release note there (`latest.json`) names the library file
//! with its size and SHA-256, so the file is bound to the note; this module
//! binds the note to the owner. The owner signs every field of the note
//! that matters with an Ed25519 key kept offline, and the app accepts a
//! note only when it is signed by a key compiled into the app
//! ([`TRUSTED_LIBRARY_KEYS`]). Anyone who can write to the branch, but does
//! not hold the key, can no longer change what devices use.
//!
//! The signed message is a labelled transcript (`primitives::transcript`)
//! of: the library format number, version, commit, published date, library
//! file name, its SHA-256, its size, and `not_after`, the last day the note
//! may be used (so a note cannot be replayed for ever). Layout in
//! `docs/security-reviews/2026-11-29-fixes/library-signing.md`.
//!
//! The release key is never the tenant-page key (`page.rs`): the two lists
//! are separate, and the labels differ, so a signature made for one can
//! never be taken for the other.

use crate::encoding::{hex, unhex_array};
use crate::primitives::transcript;
use crate::{CryptoError, Result};

/// The domain-separation label of a library release signature.
pub const SIG_LABEL: &str = "housewright/v1/library-release";

/// Public Ed25519 keys (lowercase hex) whose signed library releases this
/// app accepts: the owner's main key and an offline spare, at most two.
/// Empty until the owner makes the keys (docs/security-reviews/2026-11-29-fixes/
/// library-signing.md, "The owner's procedure"); until then no library
/// update is accepted at all, and the library that came with the app is
/// used. To remove a stolen key, delete its line and ship an app release.
pub const TRUSTED_LIBRARY_KEYS: &[&str] = &[];

/// The most keys the list may hold (a main key and a spare).
pub const MAX_TRUSTED_KEYS: usize = 2;

/// A seed whose private half is public, in this repository, for tests
/// only. No build that people use trusts its key: `TRUSTED_LIBRARY_KEYS`
/// never holds it (a test checks), and the `library-test-key` feature that
/// makes a build trust it refuses to compile without debug assertions,
/// which every release build turns off.
pub const TEST_SEED: [u8; 32] = *b"housewright library TEST key, v1";

/// The public key of [`TEST_SEED`] (a test checks they belong together).
pub const TEST_KEY: &str = "26dfe20d97aeae3ba5545d52dbbc475598a4f6f01af57f34b9c6a3f24dd19374";

#[cfg(all(feature = "library-test-key", not(debug_assertions)))]
compile_error!(
    "the `library-test-key` feature makes this build trust a library key whose private half is in the repository. \
     It is for end-to-end tests only and cannot be built without debug assertions (every release build)."
);

/// The keys this build accepts. Always [`TRUSTED_LIBRARY_KEYS`], except in
/// a test build made with the `library-test-key` feature, which trusts
/// only [`TEST_KEY`] (and so can never accept a real release by mistake).
pub fn accepted_keys() -> &'static [&'static str] {
    #[cfg(feature = "library-test-key")]
    {
        &[TEST_KEY]
    }
    #[cfg(not(feature = "library-test-key"))]
    {
        TRUSTED_LIBRARY_KEYS
    }
}

/// Every field of a release note that the signature covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReleaseFields<'a> {
    pub library_format: u32,
    pub version: &'a str,
    pub commit: &'a str,
    pub published: &'a str,
    pub bundle: &'a str,
    pub sha256: &'a str,
    pub size: u64,
    pub not_after: &'a str,
}

impl ReleaseFields<'_> {
    /// The exact bytes that are signed.
    pub fn message(&self) -> Vec<u8> {
        let format = self.library_format.to_be_bytes();
        let size = self.size.to_be_bytes();
        transcript(
            SIG_LABEL,
            &[
                &format,
                self.version.as_bytes(),
                self.commit.as_bytes(),
                self.published.as_bytes(),
                self.bundle.as_bytes(),
                self.sha256.as_bytes(),
                &size,
                self.not_after.as_bytes(),
            ],
        )
    }
}

/// A signature and the key that made it, both lowercase hex.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signed {
    pub sig: String,
    pub key: String,
}

/// The public key (lowercase hex) of a 32-byte Ed25519 seed.
pub fn public_key(seed: &[u8; 32]) -> String {
    let sk = ed25519_dalek::SigningKey::from_bytes(seed);
    hex(sk.verifying_key().as_bytes())
}

/// Sign a release note's fields with a seed (the owner's offline key).
pub fn sign(fields: &ReleaseFields, seed: &[u8; 32]) -> Signed {
    let sk = ed25519_dalek::SigningKey::from_bytes(seed);
    let sig = ed25519_dalek::Signer::sign(&sk, &fields.message());
    Signed {
        sig: hex(&sig.to_bytes()),
        key: hex(sk.verifying_key().as_bytes()),
    }
}

/// Why a release note's signature is not accepted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignatureProblem {
    /// This build trusts no library key yet: no update can be accepted.
    NoTrustedKeys,
    /// The note carries no signature or no key.
    Unsigned,
    /// Signed by a key this build does not trust.
    UnknownKey,
    /// The signature does not match the fields (something was changed
    /// after signing), or is malformed.
    Invalid,
}

impl SignatureProblem {
    /// Plain words for a person.
    pub fn message(&self) -> &'static str {
        match self {
            Self::NoTrustedKeys => {
                "library updates are not available in this version of the app yet"
            }
            Self::Unsigned => "it is not signed by the library's publisher",
            Self::UnknownKey => "it is signed by a key this app does not trust",
            Self::Invalid => {
                "its signature does not match it (it may have been changed after it was signed)"
            }
        }
    }
}

/// Check a release note's signature against `trusted` (lowercase hex
/// public keys; pass [`accepted_keys`]). Strict Ed25519 verification
/// (`verify_strict`: no small-order keys, no malleable signatures).
pub fn verify(
    fields: &ReleaseFields,
    sig: Option<&str>,
    key: Option<&str>,
    trusted: &[&str],
) -> std::result::Result<(), SignatureProblem> {
    if trusted.is_empty() {
        return Err(SignatureProblem::NoTrustedKeys);
    }
    let (Some(sig), Some(key)) = (sig, key) else {
        return Err(SignatureProblem::Unsigned);
    };
    if sig.is_empty() || key.is_empty() {
        return Err(SignatureProblem::Unsigned);
    }
    // Exact match: the list is lowercase hex, and so is every key this
    // module writes.
    if !trusted.contains(&key) {
        return Err(SignatureProblem::UnknownKey);
    }
    check(fields, sig, key).map_err(|_| SignatureProblem::Invalid)
}

fn check(fields: &ReleaseFields, sig: &str, key: &str) -> Result<()> {
    let pk: [u8; 32] = unhex_array(key)?;
    let sig: [u8; 64] = unhex_array(sig)?;
    crate::keys::verify(&pk, &fields.message(), &sig)
}

/// Is `key` a well-formed public key line for [`TRUSTED_LIBRARY_KEYS`]
/// (64 lowercase hex characters naming a valid Ed25519 point)?
pub fn key_problem(key: &str) -> Option<CryptoError> {
    if key.len() != 64 || !key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Some(CryptoError::Malformed(
            "a library key is 64 lowercase hex characters".into(),
        ));
    }
    let pk: [u8; 32] = match unhex_array(key) {
        Ok(pk) => pk,
        Err(e) => return Some(e),
    };
    match ed25519_dalek::VerifyingKey::from_bytes(&pk) {
        Ok(vk) if !vk.is_weak() => None,
        _ => Some(CryptoError::Malformed("not a usable Ed25519 key".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields() -> ReleaseFields<'static> {
        ReleaseFields {
            library_format: 1,
            version: "2026.12.1",
            commit: "d623c10820f220f6c3de8d415394bb271a18b416",
            published: "2026-12-01",
            bundle: "library-2026.12.1.json.gz",
            sha256: "2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae",
            size: 123_456,
            not_after: "2027-03-01",
        }
    }

    #[test]
    fn the_test_key_belongs_to_the_test_seed() {
        assert_eq!(public_key(&TEST_SEED), TEST_KEY);
        assert!(key_problem(TEST_KEY).is_none());
    }

    #[test]
    fn a_signed_note_verifies_against_a_trusted_key() {
        let s = sign(&fields(), &TEST_SEED);
        assert_eq!(s.key, TEST_KEY);
        verify(&fields(), Some(&s.sig), Some(&s.key), &[TEST_KEY]).unwrap();
    }

    #[test]
    fn unsigned_or_unknown_keys_are_refused() {
        let s = sign(&fields(), &TEST_SEED);
        let f = fields();
        assert_eq!(
            verify(&f, None, None, &[TEST_KEY]),
            Err(SignatureProblem::Unsigned)
        );
        assert_eq!(
            verify(&f, Some(""), Some(TEST_KEY), &[TEST_KEY]),
            Err(SignatureProblem::Unsigned)
        );
        assert_eq!(
            verify(&f, Some(&s.sig), None, &[TEST_KEY]),
            Err(SignatureProblem::Unsigned)
        );
        // Signed by someone else, who names their own key.
        let other = sign(&f, &[9u8; 32]);
        assert_eq!(
            verify(&f, Some(&other.sig), Some(&other.key), &[TEST_KEY]),
            Err(SignatureProblem::UnknownKey)
        );
        // ... or who names the trusted key: the signature does not match.
        assert_eq!(
            verify(&f, Some(&other.sig), Some(TEST_KEY), &[TEST_KEY]),
            Err(SignatureProblem::Invalid)
        );
        // Upper case is not the listed key (no guessing at equivalents).
        assert_eq!(
            verify(
                &f,
                Some(&s.sig),
                Some(&TEST_KEY.to_uppercase()),
                &[TEST_KEY]
            ),
            Err(SignatureProblem::UnknownKey)
        );
        // No keys at all: nothing is accepted, whatever it carries.
        assert_eq!(
            verify(&f, Some(&s.sig), Some(&s.key), &[]),
            Err(SignatureProblem::NoTrustedKeys)
        );
        // Garbage in the signature.
        assert_eq!(
            verify(&f, Some("zz"), Some(TEST_KEY), &[TEST_KEY]),
            Err(SignatureProblem::Invalid)
        );
    }

    #[test]
    fn every_field_is_covered() {
        let s = sign(&fields(), &TEST_SEED);
        let ok = |f: &ReleaseFields| verify(f, Some(&s.sig), Some(&s.key), &[TEST_KEY]);
        let changed: Vec<ReleaseFields> = vec![
            ReleaseFields {
                library_format: 2,
                ..fields()
            },
            ReleaseFields {
                version: "2026.12.2",
                ..fields()
            },
            ReleaseFields {
                commit: "e623c10820f220f6c3de8d415394bb271a18b416",
                ..fields()
            },
            ReleaseFields {
                published: "2026-12-02",
                ..fields()
            },
            ReleaseFields {
                bundle: "library-2026.12.2.json.gz",
                ..fields()
            },
            ReleaseFields {
                sha256: "3c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae",
                ..fields()
            },
            ReleaseFields {
                size: 123_457,
                ..fields()
            },
            ReleaseFields {
                not_after: "2099-12-31",
                ..fields()
            },
        ];
        for f in changed {
            assert_eq!(ok(&f), Err(SignatureProblem::Invalid), "{f:?}");
        }
        // Moving bytes between neighbouring fields changes the message.
        let a = ReleaseFields {
            version: "2026.12.1x",
            commit: "abc",
            ..fields()
        };
        let b = ReleaseFields {
            version: "2026.12.1",
            commit: "xabc",
            ..fields()
        };
        assert_ne!(a.message(), b.message());
        assert_eq!(ok(&fields()), Ok(()));
    }

    #[test]
    fn a_tenant_page_signature_is_never_a_library_signature() {
        assert_ne!(SIG_LABEL, "housewright tenant page release v2\n");
        assert!(
            fields()
                .message()
                .windows(SIG_LABEL.len())
                .any(|w| w == SIG_LABEL.as_bytes())
        );
    }

    #[test]
    fn the_compiled_in_list_is_well_formed() {
        assert!(TRUSTED_LIBRARY_KEYS.len() <= MAX_TRUSTED_KEYS);
        for k in TRUSTED_LIBRARY_KEYS {
            assert!(key_problem(k).is_none(), "{k}");
            assert!(
                !crate::page::TRUSTED_RELEASE_KEYS.contains(k),
                "the library key must not be a tenant-page key"
            );
        }
        assert!(key_problem("00").is_some());
        assert!(key_problem(&TEST_KEY.to_uppercase()).is_some());
        // The all-zero point is small-order: never a usable key.
        assert!(key_problem(&"00".repeat(32)).is_some());
    }

    /// The default build trusts only the owner's keys: none derived from
    /// any seed written anywhere in this repository's sources (the test
    /// seed, `[n; 32]` seeds, and every 64-hex-character string, each tried
    /// as a seed).
    #[test]
    fn no_repository_seed_is_trusted() {
        let mut seeds: Vec<[u8; 32]> = vec![TEST_SEED];
        seeds.extend((0..=255u8).map(|n| [n; 32]));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut found = 0;
        for dir in [
            "crates",
            "tools",
            "web",
            "web-binder",
            "app/src",
            "app/tests",
        ] {
            collect_hex(&root.join(dir), &mut |h| {
                if let Ok(s) = unhex_array::<32>(h) {
                    seeds.push(s);
                    found += 1;
                }
            });
        }
        assert!(found > 10, "the scan found only {found} hex strings");
        for s in &seeds {
            let pk = public_key(s);
            assert!(
                !TRUSTED_LIBRARY_KEYS.contains(&pk.as_str()),
                "TRUSTED_LIBRARY_KEYS holds a key whose seed is in the repository"
            );
        }
        #[cfg(not(feature = "library-test-key"))]
        assert_eq!(accepted_keys(), TRUSTED_LIBRARY_KEYS);
    }

    fn collect_hex(dir: &std::path::Path, f: &mut dyn FnMut(&str)) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            let name = e.file_name();
            let name = name.to_string_lossy();
            if name == "target" || name == "node_modules" || name == "pkg" || name.starts_with('.')
            {
                continue;
            }
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() {
                collect_hex(&p, f);
            } else if t.is_file()
                && ["rs", "ts", "js", "json", "toml", "svelte", "mjs"]
                    .iter()
                    .any(|x| name.ends_with(&format!(".{x}")))
                && let Ok(text) = std::fs::read_to_string(&p)
            {
                for w in text.split(|c: char| !c.is_ascii_hexdigit()) {
                    if w.len() == 64 {
                        f(&w.to_ascii_lowercase());
                    }
                }
            }
        }
    }
}
