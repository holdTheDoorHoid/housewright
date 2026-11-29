//! "Download everything" (Owner, D-199; D-217): the household's encrypted
//! copy as one plain tar file, streamed, and loaded into a self-hosted
//! server with `housewright-server import-archive`.
//!
//! The archive is exactly what the server holds for the household, still
//! end-to-end encrypted: rosters, key envelopes, the recovery anchor,
//! device public keys, operation batches and file copies. On its own it
//! is useless to anyone without one of the household's devices or the
//! recovery key, so the one-time download link is a convenience, not a
//! secret worth more than the data it opens. Report and job links are
//! left out (they are short-lived, and devices already hold what arrived).
//!
//! The download needs a ticket because a browser cannot sign requests:
//! a household device asks for one (signed), and gets an address that
//! works once, for ten minutes.

use std::io::{Read, Write};
use std::path::Path;

use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::{Path as UrlPath, State};
use axum::http::{HeaderMap, Method, Uri};
use axum::response::{IntoResponse, Response};
use housewright_crypto::encoding::{b64, unb64};
use housewright_crypto::roster::DeviceRole;
use housewright_crypto::wire::ArchiveTicket;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use super::{hash, random_token};
use crate::handlers::ClientIp;
use crate::{ApiErr, AppState, device_of};

type R<T> = Result<T, ApiErr>;

const TICKET_MS: u64 = 10 * 60 * 1000;
const FORMAT: u32 = 1;

/// `POST /v1/s/{space}/archive`: a one-time download address.
pub async fn ticket(
    State(s): State<AppState>,
    ip: ClientIp,
    UrlPath(space): UrlPath<String>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> R<Json<ArchiveTicket>> {
    let h = s.hosted().ok_or_else(ApiErr::not_found)?;
    s.limit("archive", &ip.0)?;
    let sp = space.parse().map_err(|_| ApiErr::not_found())?;
    let me = device_of(&s, &method, &uri, &headers, &body, sp)?;
    if me.role == DeviceRole::Recovery {
        return Err(ApiErr::forbidden("not for the recovery key"));
    }
    let t = random_token::<32>();
    let expires_ms = s.now() + TICKET_MS;
    h.tickets
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(hash(&t), (space, expires_ms));
    Ok(Json(ArchiveTicket {
        url: h.cfg.url(&format!("/v1/archive/{t}")),
        expires_ms,
    }))
}

/// `GET /v1/archive/{ticket}`: the tar file, streamed.
pub async fn download(
    State(s): State<AppState>,
    ip: ClientIp,
    UrlPath(t): UrlPath<String>,
) -> R<Response> {
    let h = s.hosted().ok_or_else(ApiErr::not_found)?;
    s.limit("archive", &ip.0)?;
    let space = {
        let mut map = h.tickets.lock().unwrap_or_else(|e| e.into_inner());
        match map.remove(&hash(&t)) {
            Some((space, exp)) if exp > s.now() => space,
            _ => return Err(ApiErr::not_found()),
        }
    };
    let (w, r) = tokio::io::duplex(256 * 1024);
    let st = s.clone();
    let sp = space.clone();
    tokio::task::spawn_blocking(move || {
        let mut out = tokio_util::io::SyncIoBridge::new(w);
        if let Err(e) = write_archive(&st, &sp, &mut out) {
            eprintln!("housewright-server: archive stopped: {e}");
        }
        let _ = out.shutdown();
    });
    let body = Body::from_stream(tokio_util::io::ReaderStream::new(r));
    Ok((
        [
            ("content-type", "application/x-tar".to_string()),
            (
                "content-disposition",
                "attachment; filename=\"housewright-encrypted-copy.tar\"".to_string(),
            ),
        ],
        body,
    )
        .into_response())
}

// -- the tar format (POSIX ustar, regular files only) ----------------------------

fn tar_header(name: &str, size: u64, mtime_s: u64) -> std::io::Result<[u8; 512]> {
    if name.len() > 99 || !name.is_ascii() {
        return Err(std::io::Error::other("archive name too long"));
    }
    let mut h = [0u8; 512];
    h[..name.len()].copy_from_slice(name.as_bytes());
    let octal = |h: &mut [u8; 512], at: usize, len: usize, v: u64| {
        let s = format!("{v:0w$o}", w = len - 1);
        h[at..at + len - 1].copy_from_slice(s.as_bytes());
    };
    octal(&mut h, 100, 8, 0o600);
    octal(&mut h, 108, 8, 0);
    octal(&mut h, 116, 8, 0);
    octal(&mut h, 124, 12, size);
    octal(&mut h, 136, 12, mtime_s);
    h[148..156].copy_from_slice(b"        ");
    h[156] = b'0';
    h[257..263].copy_from_slice(b"ustar\0");
    h[263..265].copy_from_slice(b"00");
    let sum: u32 = h.iter().map(|b| *b as u32).sum();
    let s = format!("{sum:06o}\0 ");
    h[148..156].copy_from_slice(s.as_bytes());
    Ok(h)
}

fn tar_file(out: &mut dyn Write, name: &str, data: &[u8], mtime_s: u64) -> std::io::Result<()> {
    out.write_all(&tar_header(name, data.len() as u64, mtime_s)?)?;
    out.write_all(data)?;
    out.write_all(&vec![0u8; (512 - data.len() % 512) % 512])
}

fn tar_stream(out: &mut dyn Write, name: &str, path: &Path, mtime_s: u64) -> std::io::Result<()> {
    let mut f = std::fs::File::open(path)?;
    let size = f.metadata()?.len();
    out.write_all(&tar_header(name, size, mtime_s)?)?;
    let n = std::io::copy(&mut (&mut f).take(size), out)?;
    if n != size {
        return Err(std::io::Error::other("file changed while archiving"));
    }
    out.write_all(&vec![0u8; ((512 - size % 512) % 512) as usize])
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    format: u32,
    space: String,
    created_ms: u64,
    server_version: String,
    roster_version: i64,
    epoch: i64,
    space_created_ms: i64,
}

#[derive(Serialize, Deserialize)]
struct RosterRow {
    version: i64,
    data: String,
}
#[derive(Serialize, Deserialize)]
struct EnvelopeRow {
    device: String,
    epoch: i64,
    data: String,
}
#[derive(Serialize, Deserialize)]
struct DeviceRow {
    id: String,
    sign: String,
    dh: String,
    role: String,
    revoked: i64,
    added_ms: i64,
}
#[derive(Serialize, Deserialize)]
struct BatchRow {
    seq: i64,
    batch_id: String,
    device: String,
    device_seq: i64,
    received_ms: i64,
    data: String,
}
#[derive(Serialize, Deserialize)]
struct BlobRow {
    name: String,
    device: String,
    size: i64,
    created_ms: i64,
}

fn lines<T: Serialize>(rows: &[T]) -> Vec<u8> {
    let mut v = Vec::new();
    for r in rows {
        v.extend(serde_json::to_vec(r).unwrap_or_default());
        v.push(b'\n');
    }
    v
}

fn query<T>(
    conn: &Connection,
    sql: &str,
    space: &str,
    f: impl Fn(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
) -> rusqlite::Result<Vec<T>> {
    let mut s = conn.prepare(sql)?;
    s.query_map([space], f)?.collect()
}

/// Write a household's archive.
pub(crate) fn write_archive(
    state: &AppState,
    space: &str,
    out: &mut dyn Write,
) -> std::io::Result<()> {
    let e = |x: rusqlite::Error| std::io::Error::other(x.to_string());
    let now = state.now();
    let mt = now / 1000;
    let (manifest, rosters, envelopes, anchor, devices, blobs) = {
        let conn = state.db();
        let (rv, epoch, created): (i64, i64, i64) = conn
            .query_row(
                "SELECT roster_version, epoch, created_ms FROM spaces WHERE id = ?1",
                [space],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(e)?;
        let rosters = query(
            &conn,
            "SELECT version, data FROM rosters WHERE space = ?1 ORDER BY version",
            space,
            |r| {
                Ok(RosterRow {
                    version: r.get(0)?,
                    data: r.get(1)?,
                })
            },
        )
        .map_err(e)?;
        let envelopes = query(
            &conn,
            "SELECT device, epoch, data FROM envelopes WHERE space = ?1 ORDER BY epoch, device",
            space,
            |r| {
                Ok(EnvelopeRow {
                    device: r.get(0)?,
                    epoch: r.get(1)?,
                    data: r.get(2)?,
                })
            },
        )
        .map_err(e)?;
        let anchor: Vec<u8> = conn
            .query_row("SELECT data FROM anchors WHERE space = ?1", [space], |r| {
                r.get(0)
            })
            .map_err(e)?;
        let devices = query(&conn, "SELECT id, sign, dh, role, revoked, added_ms FROM devices WHERE space = ?1 ORDER BY added_ms, id", space, |r| {
            Ok(DeviceRow {
                id: r.get(0)?,
                sign: b64(&r.get::<_, Vec<u8>>(1)?),
                dh: b64(&r.get::<_, Vec<u8>>(2)?),
                role: r.get(3)?,
                revoked: r.get(4)?,
                added_ms: r.get(5)?,
            })
        })
        .map_err(e)?;
        let blobs = query(&conn, "SELECT name, device, size, created_ms FROM blob_copies WHERE space = ?1 ORDER BY name, device", space, |r| {
            Ok(BlobRow { name: r.get(0)?, device: r.get(1)?, size: r.get(2)?, created_ms: r.get(3)? })
        })
        .map_err(e)?;
        (
            Manifest {
                format: FORMAT,
                space: space.into(),
                created_ms: now,
                server_version: env!("CARGO_PKG_VERSION").into(),
                roster_version: rv,
                epoch,
                space_created_ms: created,
            },
            rosters,
            envelopes,
            anchor,
            devices,
            blobs,
        )
    };
    tar_file(
        out,
        "housewright-archive.json",
        &serde_json::to_vec_pretty(&manifest).unwrap_or_default(),
        mt,
    )?;
    tar_file(out, "rosters.jsonl", &lines(&rosters), mt)?;
    tar_file(out, "envelopes.jsonl", &lines(&envelopes), mt)?;
    tar_file(out, "anchor.bin", &anchor, mt)?;
    tar_file(out, "devices.jsonl", &lines(&devices), mt)?;
    // Batches in pages, so the database is never held for long.
    let mut after = 0i64;
    let mut part = 0;
    loop {
        let page: Vec<BatchRow> = {
            let conn = state.db();
            let mut st = conn
                .prepare("SELECT seq, batch_id, device, device_seq, received_ms, data FROM batches WHERE space = ?1 AND seq > ?2 ORDER BY seq LIMIT 2000")
                .map_err(e)?;
            st.query_map(params![space, after], |r| {
                Ok(BatchRow {
                    seq: r.get(0)?,
                    batch_id: r.get(1)?,
                    device: r.get(2)?,
                    device_seq: r.get(3)?,
                    received_ms: r.get(4)?,
                    data: r.get(5)?,
                })
            })
            .map_err(e)?
            .collect::<rusqlite::Result<_>>()
            .map_err(e)?
        };
        let Some(last) = page.last() else { break };
        after = last.seq;
        part += 1;
        tar_file(out, &format!("batches-{part:06}.jsonl"), &lines(&page), mt)?;
    }
    tar_file(out, "blobs.jsonl", &lines(&blobs), mt)?;
    for b in &blobs {
        let Ok(device) = b.device.parse() else {
            continue;
        };
        let path = state.blob_copy_path(
            space
                .parse()
                .map_err(|_| std::io::Error::other("bad space"))?,
            &b.name,
            device,
        );
        tar_stream(out, &format!("blobs/{}.{}", b.name, b.device), &path, mt)?;
    }
    out.write_all(&[0u8; 1024])?;
    out.flush()
}

/// Read a tar file entry by entry.
fn tar_entries(
    r: &mut dyn Read,
    mut f: impl FnMut(&str, &mut dyn Read, u64) -> Result<(), String>,
) -> Result<(), String> {
    let mut h = [0u8; 512];
    loop {
        r.read_exact(&mut h)
            .map_err(|e| format!("reading the archive: {e}"))?;
        if h.iter().all(|b| *b == 0) {
            return Ok(());
        }
        let name_end = h[..100].iter().position(|b| *b == 0).unwrap_or(100);
        let name = std::str::from_utf8(&h[..name_end])
            .map_err(|_| "bad name in the archive")?
            .to_string();
        let size_s = std::str::from_utf8(&h[124..136]).map_err(|_| "bad size in the archive")?;
        let size = u64::from_str_radix(size_s.trim_matches(|c: char| c == '\0' || c == ' '), 8)
            .map_err(|_| "bad size in the archive")?;
        if h[156] != b'0' && h[156] != 0 {
            return Err("the archive holds something other than plain files".into());
        }
        let mut take = (&mut *r).take(size);
        f(&name, &mut take, size)?;
        std::io::copy(&mut take, &mut std::io::sink()).map_err(|e| e.to_string())?;
        let pad = (512 - size % 512) % 512;
        std::io::copy(&mut (&mut *r).take(pad), &mut std::io::sink()).map_err(|e| e.to_string())?;
    }
}

fn read_lines<T: for<'de> Deserialize<'de>>(r: &mut dyn Read) -> Result<Vec<T>, String> {
    let mut s = String::new();
    r.read_to_string(&mut s).map_err(|e| e.to_string())?;
    s.lines()
        .filter(|l| !l.is_empty())
        .map(|l| serde_json::from_str(l).map_err(|e| format!("damaged archive: {e}")))
        .collect()
}

fn name_ok(n: &str) -> bool {
    !n.is_empty() && n.len() <= 80 && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// `housewright-server import-archive`: load an archive into this
/// (self-hosted) server's data folder. Run with the server stopped.
pub fn import_archive(state: &AppState, archive: &Path) -> Result<String, String> {
    let mut space: Option<String> = None;
    let out = import_inner(state, archive, &mut space);
    // A failed import leaves nothing behind (review N4).
    if out.is_err()
        && let Some(sp) = &space
    {
        let _ = super::plans::purge_space(state, sp);
    }
    out
}

fn import_inner(
    state: &AppState,
    archive: &Path,
    started: &mut Option<String>,
) -> Result<String, String> {
    let mut f = std::io::BufReader::new(
        std::fs::File::open(archive).map_err(|e| format!("{}: {e}", archive.display()))?,
    );
    let mut manifest: Option<Manifest> = None;
    let db = |x: rusqlite::Error| format!("database: {x}");
    tar_entries(&mut f, |name, r, _size| {
        if name == "housewright-archive.json" {
            let mut b = Vec::new();
            r.read_to_end(&mut b).map_err(|e| e.to_string())?;
            let m: Manifest =
                serde_json::from_slice(&b).map_err(|e| format!("damaged archive: {e}"))?;
            if m.format != FORMAT {
                return Err(
                    "this archive was made by a newer Housewright; update this server first".into(),
                );
            }
            if !name_ok(&m.space) {
                return Err("damaged archive".into());
            }
            let conn = state.db();
            let exists: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM spaces WHERE id = ?1)",
                    [&m.space],
                    |r| r.get(0),
                )
                .map_err(db)?;
            if exists {
                return Err("this server already holds that household".into());
            }
            conn.execute(
                "INSERT INTO spaces (id, created_ms, roster_version, epoch) VALUES (?1, ?2, ?3, ?4)",
                params![m.space, m.space_created_ms, m.roster_version, m.epoch],
            )
            .map_err(db)?;
            *started = Some(m.space.clone());
            manifest = Some(m);
            return Ok(());
        }
        let m = manifest
            .as_ref()
            .ok_or("damaged archive: the manifest must come first")?;
        let space = m.space.as_str();
        let conn = state.db();
        match name {
            "rosters.jsonl" => {
                for x in read_lines::<RosterRow>(r)? {
                    conn.execute(
                        "INSERT INTO rosters (space, version, data) VALUES (?1, ?2, ?3)",
                        params![space, x.version, x.data],
                    )
                    .map_err(db)?;
                }
            }
            "envelopes.jsonl" => {
                for x in read_lines::<EnvelopeRow>(r)? {
                    conn.execute("INSERT INTO envelopes (space, device, epoch, data) VALUES (?1, ?2, ?3, ?4)", params![space, x.device, x.epoch, x.data]).map_err(db)?;
                }
            }
            "anchor.bin" => {
                let mut b = Vec::new();
                r.read_to_end(&mut b).map_err(|e| e.to_string())?;
                conn.execute(
                    "INSERT INTO anchors (space, data) VALUES (?1, ?2)",
                    params![space, b],
                )
                .map_err(db)?;
            }
            "devices.jsonl" => {
                for x in read_lines::<DeviceRow>(r)? {
                    conn.execute(
                        "INSERT INTO devices (id, space, sign, dh, role, revoked, added_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                        params![x.id, space, unb64(&x.sign).map_err(|e| e.to_string())?, unb64(&x.dh).map_err(|e| e.to_string())?, x.role, x.revoked, x.added_ms],
                    )
                    .map_err(db)?;
                }
            }
            "blobs.jsonl" => {
                for x in read_lines::<BlobRow>(r)? {
                    conn.execute(
                        "INSERT INTO blob_copies (space, name, device, size, created_ms) VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![space, x.name, x.device, x.size, x.created_ms],
                    )
                    .map_err(db)?;
                    conn.execute(
                        "INSERT OR IGNORE INTO blobs (space, name, size, created_ms) VALUES (?1, ?2, 0, ?3)",
                        params![space, x.name, x.created_ms],
                    )
                    .map_err(db)?;
                }
            }
            n if n.starts_with("batches-") => {
                for x in read_lines::<BatchRow>(r)? {
                    conn.execute(
                        "INSERT INTO batches (space, seq, batch_id, device, device_seq, received_ms, data) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                        params![space, x.seq, x.batch_id, x.device, x.device_seq, x.received_ms, x.data],
                    )
                    .map_err(db)?;
                }
            }
            n if n.starts_with("blobs/") => {
                drop(conn);
                let file = &n["blobs/".len()..];
                let (blob, device) = file.split_once('.').ok_or("damaged archive")?;
                if !name_ok(blob) || !name_ok(device) {
                    return Err("damaged archive".into());
                }
                let path = state.blob_copy_path(
                    space.parse().map_err(|_| "damaged archive")?,
                    blob,
                    device.parse().map_err(|_| "damaged archive")?,
                );
                std::fs::create_dir_all(path.parent().ok_or("bad path")?)
                    .map_err(|e| e.to_string())?;
                let mut w = std::fs::File::create(&path).map_err(|e| e.to_string())?;
                std::io::copy(r, &mut w).map_err(|e| e.to_string())?;
            }
            _ => return Err(format!("damaged archive: unexpected {name}")),
        }
        Ok(())
    })?;
    manifest
        .map(|m| m.space)
        .ok_or_else(|| "the archive is empty".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tar_round_trip() {
        let mut out = Vec::new();
        tar_file(&mut out, "a.txt", b"hello", 1).unwrap();
        tar_file(&mut out, "b.bin", &vec![7u8; 1000], 1).unwrap();
        out.extend_from_slice(&[0u8; 1024]);
        let mut seen = Vec::new();
        tar_entries(&mut out.as_slice(), |n, r, size| {
            let mut b = Vec::new();
            r.read_to_end(&mut b).unwrap();
            assert_eq!(b.len() as u64, size);
            seen.push((n.to_string(), b));
            Ok(())
        })
        .unwrap();
        assert_eq!(seen[0], ("a.txt".to_string(), b"hello".to_vec()));
        assert_eq!(seen[1].1, vec![7u8; 1000]);
    }
}
