//! The one open database per process. Tauri commands and the JNI bridge both
//! go through [`call`], so there is never more than one `Store` (and one
//! hybrid logical clock) per database file in a process.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use housewright_api::{Api, ApiError};
use housewright_core::blobs::DirBlobs;
use housewright_core::store::Store;
use serde_json::Value;

pub const DB_FILE: &str = "housewright.db";

/// A desktop's device-local key, beside the database (SH-1).
#[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
pub const KEY_FILE: &str = "housewright.key";

/// The command only the phone's own code may send, through the JNI or C
/// bridge (never the WebView's `api` command): the device-local key that
/// seals this device's sync secrets (SH-1). Args `{"key": base64 | null}`.
pub const NATIVE_DEVICE_KEY: &str = "native_device_key";

static DB_PATH: OnceLock<PathBuf> = OnceLock::new();
static CORE: Mutex<Option<(PathBuf, Api)>> = Mutex::new(None);

/// Where the database lives, when the platform told us (the reminders
/// plugin passes the app's own folder before anything runs: the files
/// directory on Android, Application Support in the sandbox on iOS).
pub fn db_path() -> Option<PathBuf> {
    DB_PATH.get().cloned()
}

#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
pub fn set_db_path(p: PathBuf) {
    let _ = DB_PATH.set(p);
}

/// Run `f` on the one open [`Api`] for the database at `path`.
pub fn with_api<T>(
    path: &Path,
    f: impl FnOnce(&mut Api) -> Result<T, ApiError>,
) -> Result<T, ApiError> {
    let mut guard = CORE.lock().unwrap_or_else(|e| e.into_inner());
    if guard.as_ref().is_none_or(|(p, _)| p != path) {
        let dir = path
            .parent()
            .ok_or_else(|| ApiError::internal("the database has no folder"))?;
        std::fs::create_dir_all(dir).map_err(|e| ApiError::internal(e.to_string()))?;
        keep_private(dir, path).map_err(|e| ApiError::internal(e.to_string()))?;
        let store = Store::open(path)?;
        // Photos and documents live beside the database, named by content
        // hash (D-71).
        let blobs = DirBlobs::open(dir.join("blobs"))?;
        let mut api = Api::with_blobs(store, Box::new(blobs))?;
        // The device-local key for the sync secrets (SH-1). A phone hands
        // it over through `native_call` once its key store answers; until
        // then sealed secrets are left alone and sync waits ("not now",
        // never "this is a copy"). A desktop keeps it in a 0600 file.
        #[cfg(any(target_os = "android", target_os = "ios"))]
        api.set_device_key(housewright_core::store::DeviceKey::NotNow)?;
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        api.set_device_key(housewright_api::device_key_file(&dir.join(KEY_FILE)))?;
        // Sync over HTTPS with rustls (D-96, D-97). Only used once sync is
        // set up; until then nothing touches the network.
        api.set_transport(Box::new(housewright_sync::native::UreqTransport::default()));
        #[cfg(feature = "ocr")]
        api.set_ocr_loader(Box::new(|| {
            // Bundled with the app, never downloaded (D-74).
            static DETECTION: &[u8] = include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../models/ocr/text-detection.onnx"
            ));
            static RECOGNITION: &[u8] = include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../models/ocr/text-recognition.onnx"
            ));
            housewright_media::ocr::Ocr::from_static(DETECTION, RECOGNITION)
        }));
        *guard = Some((path.to_path_buf(), api));
    }
    let (_, api) = guard.as_mut().expect("opened above");
    f(api)
}

/// On a desktop, the database folder is the user's alone (0700) and the
/// database file too (0600), whatever the umask (SH-16). SQLite gives its
/// -wal and -shm files the database file's permissions. Android and iOS
/// keep each app's files to itself already, so nothing is changed there.
#[cfg(all(unix, not(any(target_os = "android", target_os = "ios"))))]
fn keep_private(dir: &Path, db: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    // Create an empty file with the right mode before SQLite does (SQLite
    // takes an empty file as a new database); tighten an existing one.
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(db)?;
    std::fs::set_permissions(db, std::fs::Permissions::from_mode(0o600))
}

#[cfg(not(all(unix, not(any(target_os = "android", target_os = "ios")))))]
fn keep_private(_dir: &Path, _db: &Path) -> std::io::Result<()> {
    Ok(())
}

pub fn call(path: &Path, cmd: &str, args: Value) -> Result<Value, ApiError> {
    with_api(path, |api| api.call(cmd, args))
}

/// A call from the phone's own code (`android.rs`, `ios.rs`): the same
/// commands, plus [`NATIVE_DEVICE_KEY`], which the WebView cannot send.
#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
pub fn native_call(path: &Path, cmd: &str, args: Value) -> Result<Value, ApiError> {
    if cmd == NATIVE_DEVICE_KEY {
        let key = housewright_api::device_key_from_native(&args);
        return with_api(path, |api| {
            let out = api.set_device_key(key)?;
            Ok(Value::String(format!("{out:?}")))
        });
    }
    call(path, cmd, args)
}

#[cfg(all(test, unix, not(any(target_os = "android", target_os = "ios"))))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn the_desktop_database_is_the_users_alone() {
        let dir = std::env::temp_dir().join(format!("hw-private-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        let db = dir.join(super::DB_FILE);
        std::fs::write(&db, b"").unwrap();
        std::fs::set_permissions(&db, std::fs::Permissions::from_mode(0o644)).unwrap();
        super::keep_private(&dir, &db).unwrap();
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&db), 0o600);
        // A new database file is created with 0600 too.
        std::fs::remove_file(&db).unwrap();
        super::keep_private(&dir, &db).unwrap();
        assert_eq!(mode(&db), 0o600);
        // And it opens as a fresh database.
        housewright_core::store::Store::open(&db).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
