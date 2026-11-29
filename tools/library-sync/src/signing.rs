//! The owner's signing tools for library releases (TL-1): make a key,
//! sign a release note, check a signed one.
//!
//! The private key is a small text file kept offline (a USB stick, with a
//! second copy). It is written with owner-only permissions and its
//! contents are never printed. Only the public key is printed, as the line
//! to paste into `TRUSTED_LIBRARY_KEYS` in `crates/crypto/src/library.rs`.

use std::path::Path;

use housewright_core::appliances::bundle::{self, MAX_NOTE_DAYS, Manifest};
use housewright_crypto::library as signing;

/// The first line of a key file, so a stray copy explains itself.
const KEY_HEADER: &str = "# Housewright appliance library signing key (PRIVATE: keep it offline; never put it in GitHub, CI, email or a cloud drive)";

/// How long a signed note is valid unless `--days` says otherwise.
pub const DEFAULT_DAYS: i64 = 90;

/// A private seed, wiped from memory when dropped (best effort).
pub struct Seed([u8; 32]);

impl Drop for Seed {
    fn drop(&mut self) {
        for b in self.0.iter_mut() {
            // SAFETY: a plain write to memory this value owns.
            unsafe { std::ptr::write_volatile(b, 0) };
        }
    }
}

/// `keygen --out FILE`: write a new private key (mode 0600, never over an
/// existing file) and return the public key.
pub fn keygen(out: &Path) -> Result<String, String> {
    let seed = housewright_crypto::primitives::random_secret::<32>()
        .map_err(|e| format!("could not make a key: {e}"))?;
    let public = signing::public_key(&seed);
    let text = format!(
        "{KEY_HEADER}\n# public key: {public}\n{}\n",
        housewright_crypto::encoding::hex(seed.as_ref())
    );
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(out).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            format!(
                "{} already exists; a key is never overwritten. Choose another name",
                out.display()
            )
        } else {
            format!("{}: {e}", out.display())
        }
    })?;
    std::io::Write::write_all(&mut f, text.as_bytes()).map_err(|e| e.to_string())?;
    f.sync_all().map_err(|e| e.to_string())?;
    Ok(public)
}

/// Read a key file written by [`keygen`].
pub fn read_key(path: &Path) -> Result<Seed, String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(path)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .permissions()
            .mode();
        if mode & 0o077 != 0 {
            return Err(format!(
                "{} can be read by other users of this computer; run `chmod 600 {}` first",
                path.display(),
                path.display()
            ));
        }
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))
        .ok_or("the key file holds no key")?;
    let seed: [u8; 32] = housewright_crypto::encoding::unhex_array(line)
        .map_err(|_| "the key file is damaged (it should hold 64 hex characters)")?;
    Ok(Seed(seed))
}

/// The day `days` after `from`.
fn add_days(from: jiff::civil::Date, days: i64) -> Result<jiff::civil::Date, String> {
    from.checked_add(
        jiff::Span::new()
            .try_days(days)
            .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

fn read_note(dir: &Path) -> Result<(Manifest, Vec<u8>), String> {
    let p = dir.join("latest.json");
    let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    let m = Manifest::parse(&text)?;
    let b = dir.join(&m.bundle);
    let bytes = std::fs::read(&b).map_err(|e| {
        format!(
            "{}: {e} (the library file must be beside latest.json)",
            b.display()
        )
    })?;
    m.verify(&bytes).map_err(|e| {
        format!(
            "{e}. The library file beside latest.json is not the one the note describes; nothing was signed"
        )
    })?;
    Ok((m, bytes))
}

/// What `sign` did, for the owner to read.
pub struct SignedNote {
    pub version: String,
    pub not_after: String,
    pub key: String,
    pub trusted_by_this_app: bool,
}

/// `sign --key FILE --dir DIR [--days N]`: sign `DIR/latest.json` in place,
/// valid from `today` for `days` days, after checking the library file
/// beside it matches the note's size and SHA-256.
pub fn sign(
    dir: &Path,
    seed: &Seed,
    days: i64,
    today: jiff::civil::Date,
) -> Result<SignedNote, String> {
    if !(1..=MAX_NOTE_DAYS).contains(&days) {
        return Err(format!(
            "--days must be 1 to {MAX_NOTE_DAYS} (the app refuses longer)"
        ));
    }
    let (mut m, _) = read_note(dir)?;
    let published = bundle::plain_date(&m.published).ok_or_else(|| {
        format!(
            "the note's published date '{}' is not a date like 2026-12-01",
            m.published
        )
    })?;
    if published > today {
        return Err(format!(
            "the note is dated {published}, after today ({today}); check this computer's date"
        ));
    }
    let last = add_days(today, days)?;
    if bundle::note_dates_problem(&m.published, &last.to_string(), now_ms(today)).is_some() {
        return Err(format!(
            "the note was published on {published}; a note may be used for at most {MAX_NOTE_DAYS} days after that. Make a new release instead"
        ));
    }
    m.not_after = last.to_string();
    let s = signing::sign(&crate::fields(&m), &seed.0);
    m.sig = Some(s.sig);
    m.key = Some(s.key.clone());
    let json = serde_json::to_string_pretty(&m).map_err(|e| e.to_string())? + "\n";
    // Check what is about to be written before writing it.
    let back = Manifest::parse(&json)?;
    signing::verify(
        &crate::fields(&back),
        back.sig.as_deref(),
        back.key.as_deref(),
        &[s.key.as_str()],
    )
    .map_err(|p| format!("the new signature did not check out: {}", p.message()))?;
    let p = dir.join("latest.json");
    std::fs::write(&p, json).map_err(|e| format!("{}: {e}", p.display()))?;
    Ok(SignedNote {
        version: m.version,
        not_after: m.not_after,
        trusted_by_this_app: signing::TRUSTED_LIBRARY_KEYS.contains(&s.key.as_str()),
        key: s.key,
    })
}

/// Noon UTC on `day`, in milliseconds (the clock the core's checks take).
fn now_ms(day: jiff::civil::Date) -> u64 {
    jiff::tz::TimeZone::UTC
        .to_timestamp(day.at(12, 0, 0, 0))
        .map(|t| u64::try_from(t.as_millisecond()).unwrap_or(0))
        .unwrap_or(0)
}

/// `verify --dir DIR [--trust KEY]`: what the app will make of the note
/// today, checked against `trusted` (by default the keys compiled into
/// this checkout's app). Returns a summary, or why the app would refuse it.
pub fn verify(dir: &Path, trusted: &[&str], today: jiff::civil::Date) -> Result<String, String> {
    let (m, _) = read_note(dir)?;
    signing::verify(
        &crate::fields(&m),
        m.sig.as_deref(),
        m.key.as_deref(),
        trusted,
    )
    .map_err(|p| format!("the app would refuse this note: {}", p.message()))?;
    if let Some(p) = bundle::note_dates_problem(&m.published, &m.not_after, now_ms(today)) {
        return Err(format!("the app would refuse this note: {p}"));
    }
    Ok(format!(
        "latest.json is signed by a trusted key and matches {}: version {}, usable until {}",
        m.bundle, m.version, m.not_after
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use housewright_core::appliances::bundle::{MANIFEST_FORMAT, sha256_hex};

    fn day(s: &str) -> jiff::civil::Date {
        s.parse().unwrap()
    }

    fn release_dir(name: &str) -> std::path::PathBuf {
        let d = crate::tests::scratch(name);
        let gz = b"not really gzip, but signing only binds the bytes".to_vec();
        let m = Manifest {
            format: MANIFEST_FORMAT.into(),
            library_format: 1,
            version: "2026.12.1".into(),
            commit: "d623c10820f220f6c3de8d415394bb271a18b416".into(),
            published: "2026-12-01".into(),
            bundle: "library-2026.12.1.json.gz".into(),
            sha256: sha256_hex(&gz),
            size: gz.len() as u64,
            not_after: String::new(),
            sig: None,
            key: None,
        };
        std::fs::write(d.join(&m.bundle), &gz).unwrap();
        std::fs::write(d.join("latest.json"), serde_json::to_string(&m).unwrap()).unwrap();
        d
    }

    fn test_seed() -> Seed {
        Seed(signing::TEST_SEED)
    }

    #[test]
    fn keygen_writes_a_private_file_and_prints_only_the_public_key() {
        let d = crate::tests::scratch("keygen");
        let p = d.join("library.key");
        let public = keygen(&p).unwrap();
        assert!(signing::key_problem(&public).is_none());
        let text = std::fs::read_to_string(&p).unwrap();
        let seed = read_key(&p).unwrap();
        assert_eq!(signing::public_key(&seed.0), public);
        // The returned (printed) text is the public key, never the seed.
        assert!(!public.contains(&housewright_crypto::encoding::hex(&seed.0)));
        assert!(text.contains(&housewright_crypto::encoding::hex(&seed.0)));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&p).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
            // A key readable by others is refused.
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(read_key(&p).err().unwrap().contains("chmod 600"));
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        // Never overwritten.
        assert!(keygen(&p).unwrap_err().contains("never overwritten"));
        assert_eq!(read_key(&p).unwrap().0, seed.0);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn sign_then_verify() {
        let d = release_dir("sign");
        let s = sign(&d, &test_seed(), DEFAULT_DAYS, day("2026-12-02")).unwrap();
        assert_eq!(s.not_after, "2027-03-02");
        assert_eq!(s.key, signing::TEST_KEY);
        assert!(!s.trusted_by_this_app);
        let ok = verify(&d, &[signing::TEST_KEY], day("2026-12-03")).unwrap();
        assert!(ok.contains("usable until 2027-03-02"), "{ok}");
        // Not trusted by the app's own list (empty, or the owner's keys).
        assert!(verify(&d, signing::TRUSTED_LIBRARY_KEYS, day("2026-12-03")).is_err());
        // Expired.
        let e = verify(&d, &[signing::TEST_KEY], day("2027-03-03")).unwrap_err();
        assert!(e.contains("expired"), "{e}");
        // Changed after signing.
        let p = d.join("latest.json");
        let t = std::fs::read_to_string(&p).unwrap();
        std::fs::write(&p, t.replace("2027-03-02", "2027-04-01")).unwrap();
        let e = verify(&d, &[signing::TEST_KEY], day("2026-12-03")).unwrap_err();
        assert!(e.contains("signature does not match"), "{e}");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn sign_refuses_a_file_that_does_not_match_the_note() {
        let d = release_dir("mismatch");
        let f = d.join("library-2026.12.1.json.gz");
        let mut b = std::fs::read(&f).unwrap();
        b[0] ^= 1;
        std::fs::write(&f, &b).unwrap();
        let e = sign(&d, &test_seed(), 90, day("2026-12-02")).err().unwrap();
        assert!(e.contains("nothing was signed"), "{e}");
        b.push(0);
        std::fs::write(&f, &b).unwrap();
        assert!(sign(&d, &test_seed(), 90, day("2026-12-02")).is_err());
        std::fs::remove_file(&f).unwrap();
        assert!(sign(&d, &test_seed(), 90, day("2026-12-02")).is_err());
        // Nothing was written.
        let t = std::fs::read_to_string(d.join("latest.json")).unwrap();
        assert!(!t.contains("sig"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn sign_refuses_bad_days_and_dates() {
        let d = release_dir("days");
        for days in [0, 181, -1] {
            assert!(
                sign(&d, &test_seed(), days, day("2026-12-02")).is_err(),
                "{days}"
            );
        }
        // The note is dated after this computer's today.
        let e = sign(&d, &test_seed(), 90, day("2026-11-30")).err().unwrap();
        assert!(e.contains("check this computer's date"), "{e}");
        // Re-signing long after publication would outlive the cap.
        let e = sign(&d, &test_seed(), 90, day("2027-05-01")).err().unwrap();
        assert!(e.contains("Make a new release"), "{e}");
        // Re-signing within the cap renews the same release.
        let s = sign(&d, &test_seed(), 30, day("2027-03-01")).unwrap();
        assert_eq!(s.not_after, "2027-03-31");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
