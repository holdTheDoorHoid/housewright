//! library-sync: bring a pinned version of the appliance library
//! (`holdTheDoorHoid/housewright-library`, CC BY 4.0) into `library/`, check
//! it the way the app will, and build the files a library release publishes.
//!
//! ```text
//! library-sync copy --from ../housewright-library [--version 2026.11.28]
//!     copy a local checkout (must be clean); the commit is recorded
//! library-sync fetch --tag v2026.11.28 [--version ...] [--expect-commit SHA]
//!     download that tag's tarball from GitHub and copy it; with
//!     --expect-commit (the full 40-character commit, which a tag, being
//!     movable, is not) it stops if the tarball is a different commit
//! library-sync check
//!     check library/ against templates/ (what the tests also do)
//! library-sync bundle --out DIR
//!     write DIR/latest.json and DIR/library-<version>.json.gz from library/,
//!     the two files the app's "Get appliance library updates" reads
//!     (the note is unsigned: the app takes it only once signed)
//!
//! The owner's release signing (TL-1; the procedure is in
//! docs/security-reviews/2026-11-29-fixes/library-signing.md):
//! library-sync keygen --out FILE
//!     make a signing key: FILE is private (owner-only permissions, never
//!     overwritten); prints only the public key line for the app
//! library-sync diff --old A --new B
//!     what changed between two versions, in plain words; A and B are each
//!     a .json.gz library file, a folder holding latest.json and its file,
//!     or a library folder like library/
//! library-sync sign --key FILE --dir DIR [--days 90]
//!     sign DIR/latest.json in place, valid for 90 days from today, after
//!     checking the library file beside it matches its size and SHA-256
//! library-sync verify --dir DIR [--trust PUBLIC_KEY]
//!     what the app will make of DIR/latest.json today
//! ```
//!
//! Run from the repository root. It only ever writes inside `library/` (and
//! `--out`). Licensed AGPL-3.0-only.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use housewright_core::appliances::bundle::{self, Bundle, MANIFEST_FORMAT, Manifest};
use housewright_core::appliances::{Library, SnapshotMeta};
use housewright_core::template::Library as Templates;

mod diff;
mod signing;

const REPO: &str = "https://github.com/holdTheDoorHoid/housewright-library";
const OUT: &str = "library";
/// The library's data directories and files, the only things copied.
const DATA_DIRS: &[&str] = &["categories", "brands", "families", "reference"];

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1).cloned())
    };
    let result = match args.first().map(String::as_str) {
        Some("copy") => match flag("--from") {
            Some(from) => copy_checkout(Path::new(&from), flag("--version")),
            None => Err("copy needs --from <library checkout>".into()),
        },
        Some("fetch") => match flag("--tag") {
            Some(tag) => fetch_tag(&tag, flag("--version"), flag("--expect-commit")),
            None => Err("fetch needs --tag <tag>".into()),
        },
        Some("check") => check().map(|l| {
            println!(
                "library {} ({}): {} categories, {} brands, {} families; no problems",
                l.meta.version,
                &l.meta.commit[..l.meta.commit.len().min(12)],
                l.categories.len(),
                l.brands.len(),
                l.families.len()
            );
        }),
        Some("bundle") => match flag("--out") {
            Some(out) => write_release(Path::new(&out)),
            None => Err("bundle needs --out <dir>".into()),
        },
        Some("keygen") => match flag("--out") {
            Some(out) => signing::keygen(Path::new(&out)).map(|public| {
                println!("Private key written to {out} (readable only by you).");
                println!("Keep it offline (a USB stick, plus a second copy kept elsewhere).");
                println!("Never put it in GitHub, CI, email or a cloud drive.");
                println!();
                println!("Public key: {public}");
                println!("Paste this line into TRUSTED_LIBRARY_KEYS in crates/crypto/src/library.rs:");
                println!("    \"{public}\",");
            }),
            None => Err("keygen needs --out <file for the private key>".into()),
        },
        Some("sign") => match (flag("--key"), flag("--dir")) {
            (Some(key), Some(dir)) => (|| {
                let days = match flag("--days") {
                    Some(d) => d.parse().map_err(|_| format!("'{d}' is not a number of days"))?,
                    None => signing::DEFAULT_DAYS,
                };
                let seed = signing::read_key(Path::new(&key))?;
                let s = signing::sign(Path::new(&dir), &seed, days, today())?;
                println!(
                    "Signed library {} (latest.json in {dir}); devices will take it until {}.",
                    s.version, s.not_after
                );
                println!("Signing key: {}", s.key);
                if !s.trusted_by_this_app {
                    println!(
                        "WARNING: this key is not in TRUSTED_LIBRARY_KEYS in this checkout, so the app here would refuse it."
                    );
                }
                Ok(())
            })(),
            _ => Err("sign needs --key <private key file> --dir <folder with latest.json>".into()),
        },
        Some("verify") => match flag("--dir") {
            Some(dir) => {
                let trust = flag("--trust");
                let keys: Vec<&str> = match &trust {
                    Some(k) => vec![k.as_str()],
                    None => housewright_crypto::library::TRUSTED_LIBRARY_KEYS.to_vec(),
                };
                signing::verify(Path::new(&dir), &keys, today()).map(|s| println!("{s}"))
            }
            None => Err("verify needs --dir <folder with latest.json>".into()),
        },
        Some("diff") => match (flag("--old"), flag("--new")) {
            (Some(old), Some(new)) => (|| {
                let t = templates()?;
                let old = load_any(Path::new(&old), &t)?;
                let new = load_any(Path::new(&new), &t)?;
                let shipped = check().ok();
                for line in diff::diff(&old, &new, shipped.as_ref()) {
                    println!("{line}");
                }
                Ok(())
            })(),
            _ => Err("diff needs --old <previous release> --new <new release>".into()),
        },
        _ => Err(
            "usage: library-sync copy --from DIR | fetch --tag TAG [--expect-commit SHA] | check | bundle --out DIR | keygen --out FILE | diff --old A --new B | sign --key FILE --dir DIR [--days N] | verify --dir DIR [--trust KEY]"
                .into(),
        ),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("library-sync: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Today's date (UTC), from this computer's clock.
fn today() -> jiff::civil::Date {
    housewright_core::schedule::civil_date(jiff::Timestamp::now(), &jiff::tz::TimeZone::UTC)
}

/// The fields of a note its signature covers.
pub(crate) fn fields(m: &Manifest) -> housewright_crypto::library::ReleaseFields<'_> {
    housewright_crypto::library::ReleaseFields {
        library_format: m.library_format,
        version: &m.version,
        commit: &m.commit,
        published: &m.published,
        bundle: &m.bundle,
        sha256: &m.sha256,
        size: m.size,
        not_after: &m.not_after,
    }
}

/// A library from a `.json.gz` file, a folder holding `latest.json` and
/// the file it names, or a library folder (with `SNAPSHOT.toml`). Loaded
/// leniently, so a diff still shows a version with problems.
fn load_any(p: &Path, t: &Templates) -> Result<Library, String> {
    let b = if p.is_file() {
        Bundle::from_gz(&std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?)?
    } else if p.join("latest.json").is_file() {
        let m = Manifest::parse(
            &std::fs::read_to_string(p.join("latest.json")).map_err(|e| e.to_string())?,
        )?;
        let gz = std::fs::read(p.join(&m.bundle)).map_err(|e| format!("{}: {e}", m.bundle))?;
        m.verify(&gz)?;
        Bundle::from_gz(&gz)?
    } else {
        let (mut files, _) = read_tree(p)?;
        let snap = std::fs::read_to_string(p.join("SNAPSHOT.toml"))
            .map_err(|e| format!("{}: {e}", p.join("SNAPSHOT.toml").display()))?;
        files.insert("SNAPSHOT.toml".into(), snap);
        Bundle::new(files)
    };
    Library::load(&b, t, false)
}

fn templates() -> Result<Templates, String> {
    Templates::load_dir("templates").map_err(|e| format!("loading templates/: {e}"))
}

/// Every file of a library tree as (relative path, text), plus its LICENSE.
fn read_tree(root: &Path) -> Result<(BTreeMap<String, String>, String), String> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, String>) -> Result<(), String> {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .collect();
        entries.sort();
        for p in entries {
            // Never follow a link: a symlink in the tree could point at any
            // file the person running this can read (TL-4).
            let meta =
                std::fs::symlink_metadata(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            if meta.file_type().is_symlink() {
                return Err(format!(
                    "refusing a symbolic link in the library: {}",
                    p.display()
                ));
            }
            if meta.is_dir() {
                walk(root, &p, out)?;
                continue;
            }
            let rel = p
                .strip_prefix(root)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            if !bundle::path_allowed(&rel) {
                return Err(format!("unexpected file in the library: {rel}"));
            }
            let text = std::fs::read_to_string(&p).map_err(|e| format!("{rel}: {e}"))?;
            out.insert(rel, text);
        }
        Ok(())
    }
    let mut files = BTreeMap::new();
    for d in DATA_DIRS {
        refuse_symlink(&root.join(d))?;
        walk(root, &root.join(d), &mut files)?;
    }
    refuse_symlink(&root.join("LICENSE"))?;
    let licence =
        std::fs::read_to_string(root.join("LICENSE")).map_err(|e| format!("LICENSE: {e}"))?;
    if !licence.contains("Attribution 4.0 International") {
        return Err("the library's LICENSE is not CC BY 4.0; stopping".into());
    }
    Ok((files, licence))
}

/// Fail if `p` is a symbolic link (a missing path is left for the caller's
/// own error).
fn refuse_symlink(p: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(p) {
        Ok(m) if m.file_type().is_symlink() => Err(format!(
            "refusing a symbolic link in the library: {}",
            p.display()
        )),
        _ => Ok(()),
    }
}

/// `--expect-commit` must be a full commit hash (lowercased here).
fn parse_expected_commit(expected: Option<&str>) -> Result<Option<String>, String> {
    let Some(want) = expected else {
        return Ok(None);
    };
    let want = want.trim().to_ascii_lowercase();
    if want.len() != 40 || !want.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("--expect-commit needs the full 40-character commit hash".into());
    }
    Ok(Some(want))
}

/// The fetched archive must name exactly the expected commit (a tag can be
/// moved after you reviewed it).
fn check_expected_commit(actual: &str, expected: Option<&str>) -> Result<(), String> {
    let Some(want) = parse_expected_commit(expected)? else {
        return Ok(());
    };
    if actual.trim().to_ascii_lowercase() != want {
        return Err(format!(
            "the downloaded archive is commit {}, not the expected {want}; the tag may have been moved. Nothing was written",
            actual.trim()
        ));
    }
    Ok(())
}

fn snapshot_toml(version: &str, commit: &str, published: &str) -> String {
    format!(
        "# Written by tools/library-sync; do not edit by hand.\n\
         # The appliance library data in this folder is CC BY 4.0 (LICENSE).\n\
         format = 1\n\
         version = \"{version}\"\n\
         commit = \"{commit}\"\n\
         source = \"{REPO}\"\n\
         published = {published}\n\
         licence = \"CC BY 4.0\"\n\
         credit = \"Housewright appliance library contributors\"\n"
    )
}

/// Check and write `library/` from a tree's files.
fn install(
    files: BTreeMap<String, String>,
    licence: String,
    commit: &str,
    published: &str,
    version: Option<String>,
) -> Result<(), String> {
    let version = version.unwrap_or_else(|| published.replace('-', "."));
    if bundle::parse_version(&version).is_none() {
        return Err(format!("'{version}' is not a version (use dotted numbers)"));
    }
    let mut all = files.clone();
    all.insert(
        "SNAPSHOT.toml".into(),
        snapshot_toml(&version, commit, published),
    );
    let b = Bundle::new(all.clone());
    let lib = Library::load(&b, &templates()?, true)?;

    let out = Path::new(OUT);
    if out.exists() {
        for d in DATA_DIRS {
            let p = out.join(d);
            if p.exists() {
                std::fs::remove_dir_all(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            }
        }
    }
    for (rel, text) in &all {
        let p = out.join(rel);
        std::fs::create_dir_all(p.parent().expect("has a parent"))
            .map_err(|e| format!("{}: {e}", p.display()))?;
        std::fs::write(&p, text).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    std::fs::write(out.join("LICENSE"), licence).map_err(|e| e.to_string())?;
    println!(
        "library/ now holds version {version} (commit {commit}): {} brands, {} families",
        lib.brands.len(),
        lib.families.len()
    );
    Ok(())
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .map_err(|e| format!("running git: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn copy_checkout(from: &Path, version: Option<String>) -> Result<(), String> {
    let mut status_args = vec!["status", "--porcelain", "--"];
    status_args.extend(DATA_DIRS);
    status_args.push("LICENSE");
    let dirty = git(from, &status_args)?;
    if !dirty.is_empty() {
        return Err(format!(
            "the checkout has uncommitted changes to its data; commit or stash them first:\n{dirty}"
        ));
    }
    let commit = git(from, &["rev-parse", "HEAD"])?;
    let published = git(from, &["log", "-1", "--format=%cs"])?;
    let (files, licence) = read_tree(from)?;
    install(files, licence, &commit, &published, version)
}

fn fetch_tag(
    tag: &str,
    version: Option<String>,
    expect_commit: Option<String>,
) -> Result<(), String> {
    // Reject a malformed hash before any download.
    parse_expected_commit(expect_commit.as_deref())?;
    if !tag
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err(format!("'{tag}' is not a tag name"));
    }
    let url = format!("{REPO}/archive/refs/tags/{tag}.tar.gz");
    eprintln!("downloading {url}");
    let mut res = ureq::get(&url)
        .header("User-Agent", "housewright-library-sync")
        .call()
        .map_err(|e| format!("{url}: {e}"))?;
    let gz = res
        .body_mut()
        .with_config()
        .limit(32 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    let mut tar = Vec::new();
    flate2::read::GzDecoder::new(&gz[..])
        .take(256 * 1024 * 1024)
        .read_to_end(&mut tar)
        .map_err(|e| format!("not a gzip tarball: {e}"))?;
    let (entries, commit) = untar(&tar)?;
    let commit = commit.ok_or("the tarball does not say which commit it is")?;
    check_expected_commit(&commit, expect_commit.as_deref())?;
    let mut files = BTreeMap::new();
    let mut licence = None;
    for (path, bytes) in entries {
        // GitHub puts everything under "<repo>-<ref>/".
        let Some((_, rel)) = path.split_once('/') else {
            continue;
        };
        let text = || String::from_utf8(bytes.clone()).map_err(|_| format!("{rel} is not text"));
        if rel == "LICENSE" {
            licence = Some(text()?);
        } else if DATA_DIRS.iter().any(|d| rel.starts_with(&format!("{d}/"))) {
            if !bundle::path_allowed(rel) {
                return Err(format!("unexpected file in the library: {rel}"));
            }
            files.insert(rel.to_string(), text()?);
        }
    }
    let licence = licence.ok_or("the tarball has no LICENSE")?;
    if !licence.contains("Attribution 4.0 International") {
        return Err("the library's LICENSE is not CC BY 4.0; stopping".into());
    }
    // Tags are versions ("v2026.12.1"); the first three parts are the date.
    let version = version.unwrap_or_else(|| tag.trim_start_matches('v').to_string());
    let parts = bundle::parse_version(&version)
        .filter(|p| p.len() >= 3)
        .ok_or_else(|| {
            format!("'{version}' is not a dated version like 2026.12.1; pass --version")
        })?;
    let published = format!("{:04}-{:02}-{:02}", parts[0], parts[1], parts[2]);
    install(files, licence, &commit, &published, Some(version))
}

/// A minimal reader for the ustar files GitHub serves: regular files, and
/// the global pax header whose `comment` is the commit hash.
/// (path, bytes) of each file, and the commit hash when given.
type Untarred = (Vec<(String, Vec<u8>)>, Option<String>);

fn untar(t: &[u8]) -> Result<Untarred, String> {
    let field = |b: &[u8]| {
        let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        String::from_utf8_lossy(&b[..end]).to_string()
    };
    let mut out = Vec::new();
    let mut commit = None;
    let mut at = 0;
    while at + 512 <= t.len() {
        let h = &t[at..at + 512];
        if h.iter().all(|&b| b == 0) {
            break;
        }
        let name = field(&h[0..100]);
        let size = usize::from_str_radix(field(&h[124..136]).trim(), 8)
            .map_err(|_| "a tar header is damaged".to_string())?;
        let kind = h[156];
        let prefix = field(&h[345..500]);
        let full = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let start = at + 512;
        let end = start
            .checked_add(size)
            .filter(|e| *e <= t.len())
            .ok_or("the tarball is cut short")?;
        let body = &t[start..end];
        match kind {
            b'g' => {
                for line in String::from_utf8_lossy(body).lines() {
                    if let Some((_, kv)) = line.split_once(' ')
                        && let Some(c) = kv.strip_prefix("comment=")
                    {
                        commit = Some(c.trim().to_string());
                    }
                }
            }
            b'0' | 0 => {
                if full.contains("..") {
                    return Err(format!("unsafe path in the tarball: {full}"));
                }
                out.push((full, body.to_vec()));
            }
            _ => {}
        }
        at = start + size.div_ceil(512) * 512;
    }
    Ok((out, commit))
}

fn check() -> Result<Library, String> {
    let (mut files, _) = read_tree(Path::new(OUT))?;
    let snap = std::fs::read_to_string(Path::new(OUT).join("SNAPSHOT.toml"))
        .map_err(|e| format!("library/SNAPSHOT.toml: {e}"))?;
    files.insert("SNAPSHOT.toml".into(), snap);
    Library::load(&Bundle::new(files), &templates()?, true)
}

fn write_release(out: &Path) -> Result<(), String> {
    let lib = check()?;
    let meta: &SnapshotMeta = &lib.meta;
    let (mut files, _) = read_tree(Path::new(OUT))?;
    files.insert(
        "SNAPSHOT.toml".into(),
        std::fs::read_to_string(Path::new(OUT).join("SNAPSHOT.toml")).map_err(|e| e.to_string())?,
    );
    let gz = Bundle::new(files).to_gz();
    let name = format!("library-{}.json.gz", meta.version);
    let manifest = Manifest {
        format: MANIFEST_FORMAT.into(),
        library_format: 1,
        version: meta.version.clone(),
        commit: meta.commit.clone(),
        published: meta.published.clone(),
        bundle: name.clone(),
        sha256: bundle::sha256_hex(&gz),
        size: gz.len() as u64,
        // Unsigned: the owner signs it offline (`sign`), which sets the
        // last day of use too.
        not_after: String::new(),
        sig: None,
        key: None,
    };
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    std::fs::write(out.join(&name), &gz).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    // Check what we wrote reads back.
    Manifest::parse(&json)?.verify(&gz)?;
    std::fs::write(out.join("latest.json"), json + "\n").map_err(|e| e.to_string())?;
    println!(
        "wrote {} ({} bytes) and latest.json",
        out.join(&name).display(),
        gz.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

    pub(crate) fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hw-library-sync-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn empty_tree(root: &Path) {
        for d in DATA_DIRS {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        std::fs::write(root.join("LICENSE"), "Attribution 4.0 International\n").unwrap();
    }

    #[test]
    fn expected_commit_must_match() {
        assert!(check_expected_commit(SHA, None).is_ok());
        assert!(check_expected_commit(SHA, Some(SHA)).is_ok());
        assert!(check_expected_commit(SHA, Some(&SHA.to_uppercase())).is_ok());
        let other = "f".repeat(40);
        let e = check_expected_commit(SHA, Some(&other)).unwrap_err();
        assert!(e.contains("not the expected"), "{e}");
    }

    #[test]
    fn expected_commit_must_be_a_full_hash() {
        for bad in ["", "abc1234", "zzzz", &"a".repeat(41)] {
            let e = check_expected_commit(SHA, Some(bad)).unwrap_err();
            assert!(e.starts_with("--expect-commit"), "{bad}: {e}");
        }
        assert!(fetch_tag("v1", None, Some("abc".into())).is_err());
    }

    #[test]
    fn an_empty_tree_is_read() {
        let root = scratch("plain");
        empty_tree(&root);
        let (files, _) = read_tree(&root).unwrap();
        assert!(files.is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_file_is_refused() {
        let root = scratch("link-file");
        empty_tree(&root);
        let secret = root.join("secret.txt");
        std::fs::write(&secret, "private").unwrap();
        std::os::unix::fs::symlink(&secret, root.join("brands/x.toml")).unwrap();
        let e = read_tree(&root).unwrap_err();
        assert!(e.contains("symbolic link"), "{e}");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_directory_or_licence_is_refused() {
        let root = scratch("link-dir");
        empty_tree(&root);
        let outside = scratch("link-dir-outside");
        std::os::unix::fs::symlink(&outside, root.join("brands/sub")).unwrap();
        assert!(read_tree(&root).unwrap_err().contains("symbolic link"));
        std::fs::remove_file(root.join("brands/sub")).unwrap();

        std::fs::remove_file(root.join("LICENSE")).unwrap();
        std::fs::write(outside.join("LICENSE"), "Attribution 4.0 International\n").unwrap();
        std::os::unix::fs::symlink(outside.join("LICENSE"), root.join("LICENSE")).unwrap();
        assert!(read_tree(&root).unwrap_err().contains("symbolic link"));
        std::fs::remove_dir_all(&root).unwrap();
        std::fs::remove_dir_all(&outside).unwrap();
    }
}
