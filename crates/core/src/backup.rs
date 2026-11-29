//! The full backup (D-73): one ZIP file holding the JSON export and every
//! attachment's bytes, so photos and manuals survive a move to a new device.
//!
//! Layout (see `docs/FILE-FORMAT.md`):
//!
//! ```text
//! housewright-export.json   the ordinary JSON export (unchanged format)
//! blobs/<sha256>            one file per stored blob, named by its hash
//! README.txt                a short note for whoever opens the zip
//! ```
//!
//! A plain JSON export still works alone; it simply has no file contents.

use std::io::{Cursor, Read, Write};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::blobs::{self, BlobStore, sha256_hex};
use crate::error::{Error, Result};
use crate::export::{self, ImportReport};
use crate::records::MAX_DOCUMENT_BYTES;
use crate::store::Store;

pub const EXPORT_ENTRY: &str = "housewright-export.json";
const README: &str = "This is a Housewright full backup.\n\n\
housewright-export.json holds everything you recorded, in the documented\n\
format (docs/FILE-FORMAT.md in the Housewright source). The blobs folder holds\n\
your photos and documents; each file is named by the SHA-256 of its contents,\n\
which is how the export refers to it (the \"sha256\" of an attachment).\n\
To restore, start Housewright on a fresh install and choose \"Restore a backup\".\n";

fn zerr(e: zip::result::ZipError) -> Error {
    Error::Import(format!("zip: {e}"))
}

fn ioerr(e: std::io::Error) -> Error {
    Error::Import(format!("zip: {e}"))
}

/// Write the full backup. Only blobs some live attachment uses are included.
/// The result is read back before it is returned; an error means the backup
/// would not restore, and nothing should be saved.
pub fn write(store: &Store, blobs: &dyn BlobStore) -> Result<Vec<u8>> {
    let e = export::export(store)?;
    let json = export::to_json_unchecked(&e)?;
    let mut zw = ZipWriter::new(Cursor::new(Vec::new()));
    let text = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    // Photos and PDFs are already compressed: store them as they are.
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zw.start_file(EXPORT_ENTRY, text).map_err(zerr)?;
    zw.write_all(json.as_bytes()).map_err(ioerr)?;
    zw.start_file("README.txt", text).map_err(zerr)?;
    zw.write_all(README.as_bytes()).map_err(ioerr)?;
    for h in blobs::referenced(store)? {
        if let Some(bytes) = blobs.get(&h)? {
            zw.start_file(format!("blobs/{h}"), stored).map_err(zerr)?;
            zw.write_all(&bytes).map_err(ioerr)?;
        }
    }
    let bytes = zw.finish().map_err(zerr)?.into_inner();
    check_backup(&bytes)?;
    Ok(bytes)
}

/// Read a just-written backup's export back, as a restore would: a backup
/// that could not be restored is reported at once, not on the day it is
/// needed (review finding CO-2).
fn check_backup(bytes: &[u8]) -> Result<()> {
    let mut za = ZipArchive::new(Cursor::new(bytes)).map_err(zerr)?;
    let mut f = za.by_name(EXPORT_ENTRY).map_err(zerr)?;
    let mut s = String::new();
    f.read_to_string(&mut s).map_err(ioerr)?;
    export::check_readable(&s)
}

/// What a restore did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreReport {
    pub import: ImportReport,
    pub blobs: usize,
    /// Attachments whose bytes were not in the backup.
    pub missing: usize,
}

/// Whether `bytes` look like a zip file (a full backup) rather than JSON.
pub fn is_zip(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04")
}

/// The most a backup's export may inflate to, whatever the zip's size.
pub const MAX_EXPORT_BYTES: u64 = 512 * 1024 * 1024;
/// The most one stored file may inflate to: the largest file Housewright
/// keeps ([`MAX_DOCUMENT_BYTES`]).
pub const MAX_BLOB_BYTES: u64 = MAX_DOCUMENT_BYTES as u64;
/// Below these, a small backup is never refused for its size.
const MIN_EXPORT_ALLOWANCE: u64 = 64 * 1024 * 1024;
const MIN_BLOBS_ALLOWANCE: u64 = 64 * 1024 * 1024;

/// How much a backup of `zip_len` bytes may inflate to (review finding
/// CO-5, zip bombs). Photos and PDFs are stored uncompressed and barely
/// compress anyway, so all files together may be at most twice the zip's
/// size; the export's text compresses well, so it may be 40 times the
/// zip's size, up to [`MAX_EXPORT_BYTES`]. Small backups always get 64 MB
/// of each.
fn allowances(zip_len: usize) -> (u64, u64) {
    let n = zip_len as u64;
    (
        n.saturating_mul(40)
            .max(MIN_EXPORT_ALLOWANCE)
            .min(MAX_EXPORT_BYTES),
        n.saturating_mul(2).max(MIN_BLOBS_ALLOWANCE),
    )
}

fn too_big(what: &str) -> Error {
    Error::Import(format!(
        "{what} is far larger than a Housewright backup holds; \
         this file is damaged or not a real backup"
    ))
}

/// Read one entry, refusing it as soon as it inflates past `limit` bytes
/// (whatever size its header claims).
fn read_limited(f: impl Read, limit: u64, what: &str) -> Result<Vec<u8>> {
    let mut b = Vec::new();
    f.take(limit.saturating_add(1))
        .read_to_end(&mut b)
        .map_err(ioerr)?;
    if b.len() as u64 > limit {
        return Err(too_big(what));
    }
    Ok(b)
}

/// The stored files of a backup, by index and name.
fn blob_entries(
    za: &mut ZipArchive<Cursor<&[u8]>>,
    allowance: u64,
) -> Result<Vec<(usize, String)>> {
    let mut out = Vec::new();
    let mut declared: u64 = 0;
    for i in 0..za.len() {
        let f = za.by_index_raw(i).map_err(zerr)?;
        let full = f.name().map_err(zerr)?.to_string();
        let Some(name) = full.strip_prefix("blobs/").map(str::to_string) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        if !blobs::is_hash(&name) {
            return Err(Error::Import(format!("unexpected file blobs/{name}")));
        }
        if f.size() > MAX_BLOB_BYTES {
            return Err(too_big(&format!("blobs/{name}")));
        }
        declared = declared.saturating_add(f.size());
        if declared > allowance {
            return Err(too_big("the files in this backup"));
        }
        out.push((i, name));
    }
    Ok(out)
}

/// Restore a full backup into an empty store. Every blob is checked against
/// its name; one whose bytes do not match is refused. Nothing inflates past
/// the backup's allowances ([`allowances`]), and only one file is held in
/// memory at a time.
pub fn restore(
    store: &mut Store,
    blobs: &mut dyn BlobStore,
    bytes: &[u8],
) -> Result<RestoreReport> {
    let (export_allowance, blobs_allowance) = allowances(bytes.len());
    let mut za = ZipArchive::new(Cursor::new(bytes)).map_err(zerr)?;
    let json = {
        let f = za
            .by_name(EXPORT_ENTRY)
            .map_err(|_| Error::Import(format!("this zip has no {EXPORT_ENTRY}")))?;
        if f.size() > export_allowance {
            return Err(too_big(EXPORT_ENTRY));
        }
        let b = read_limited(f, export_allowance, EXPORT_ENTRY)?;
        String::from_utf8(b).map_err(|_| Error::Import(format!("{EXPORT_ENTRY} is not text")))?
    };
    let e = export::from_json(&json)?;
    drop(json);
    // Check every blob before writing anything, one at a time.
    let entries = blob_entries(&mut za, blobs_allowance)?;
    let mut inflated: u64 = 0;
    for (i, name) in &entries {
        let f = za.by_index(*i).map_err(zerr)?;
        let b = read_limited(f, MAX_BLOB_BYTES, &format!("blobs/{name}"))?;
        inflated += b.len() as u64;
        if inflated > blobs_allowance {
            return Err(too_big("the files in this backup"));
        }
        if sha256_hex(&b) != *name {
            return Err(Error::Import(format!(
                "blobs/{name} does not match its name; the backup is damaged"
            )));
        }
    }
    let import = export::import(store, &e, None)?;
    // The files were checked above; store them, again one at a time.
    for (i, name) in &entries {
        let f = za.by_index(*i).map_err(zerr)?;
        let b = read_limited(f, MAX_BLOB_BYTES, &format!("blobs/{name}"))?;
        blobs.put(&b)?;
    }
    let missing = blobs::referenced(store)?
        .into_iter()
        .filter(|h| !blobs.has(h).unwrap_or(false))
        .count();
    Ok(RestoreReport {
        import,
        blobs: entries.len(),
        missing,
    })
}
