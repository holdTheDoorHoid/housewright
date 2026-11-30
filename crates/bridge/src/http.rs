//! The local API (D-117): JSON over HTTP, bound to 127.0.0.1 by default,
//! every route but `/api/v1/health` needing `Authorization: Bearer
//! <token>`. The token is compared in constant time. No CORS headers are
//! sent, so a web page in a browser on this computer cannot read answers.

use std::path::Path;
use std::sync::{Arc, Mutex};

use axum::Json;
use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use housewright_api::ApiError;
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tokio::sync::Notify;

use crate::Bridge;
use crate::dto::*;

/// Shared between the HTTP handlers and the sync loop.
#[derive(Clone)]
pub struct Shared {
    pub bridge: Arc<Mutex<Bridge>>,
    token_hash: [u8; 32],
    /// Woken after every change, so it reaches the server soon.
    pub changed: Arc<Notify>,
}

impl Shared {
    pub fn new(bridge: Bridge, token: &str) -> Self {
        Self {
            bridge: Arc::new(Mutex::new(bridge)),
            token_hash: Sha256::digest(token.as_bytes()).into(),
            changed: Arc::new(Notify::new()),
        }
    }
}

/// Whether `presented` is the token. Both sides are hashed first, so the
/// comparison takes the same time whatever the length or content.
pub fn token_matches(expected_hash: &[u8; 32], presented: &str) -> bool {
    let h: [u8; 32] = Sha256::digest(presented.as_bytes()).into();
    bool::from(h.ct_eq(expected_hash))
}

/// Make the data folder (and any missing parents) so that only its owner
/// can enter it, with no moment when it is open to others; an existing
/// one is tightened. It holds the household's keys (D-95) and the token.
pub fn private_dir(dir: &Path) -> Result<(), String> {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(dir)
        .map_err(|e| format!("data folder {}: {e}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("data folder {}: {e}", dir.display()))?;
    }
    Ok(())
}

/// A warning when the token file can be read by other users of this
/// computer (made by an older version, or changed by hand).
pub fn token_file_warning(p: &Path) -> Option<String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(p).ok()?.permissions().mode();
        if mode & 0o077 != 0 {
            return Some(format!(
                "warning: {} could be read by other users of this computer (mode {:o}). It is now private, but someone may have copied it: delete the file and restart the bridge to make a new token, then enter the new one in Home Assistant.",
                p.display(),
                mode & 0o777
            ));
        }
    }
    #[cfg(not(unix))]
    let _ = p;
    None
}

/// The token kept in the data folder (`api-token`), made on first use:
/// 30 random bytes as Base32. The file is created readable by its owner
/// only (never with the umask first).
pub fn stored_token(dir: &Path) -> Result<String, String> {
    private_dir(dir)?;
    let p = dir.join("api-token");
    if let Ok(t) = std::fs::read_to_string(&p) {
        let t = t.trim().to_string();
        if t.len() >= 32 {
            if let Some(w) = token_file_warning(&p) {
                eprintln!("housewright-bridge: {w}");
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600))
                        .map_err(|e| format!("the token file: {e}"))?;
                }
            }
            return Ok(t);
        }
        // Too short to be ours: replace it.
        std::fs::remove_file(&p).map_err(|e| format!("the token file: {e}"))?;
    }
    // 30 bytes: Base32 needs a multiple of 5 bits (240 bits, 48 letters).
    let raw = housewright_crypto::primitives::random::<30>().map_err(|e| e.to_string())?;
    let t = housewright_crypto::encoding::base32(&raw);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(&p).map_err(|e| format!("writing the token: {e}"))?;
    use std::io::Write;
    f.write_all(format!("{t}\n").as_bytes())
        .and_then(|_| f.sync_all())
        .map_err(|e| format!("writing the token: {e}"))?;
    Ok(t)
}

pub struct Failure(pub ApiError);

impl From<ApiError> for Failure {
    fn from(e: ApiError) -> Self {
        Self(e)
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let status = match self.0.code.as_str() {
            "unauthorized" => StatusCode::UNAUTHORIZED,
            "not_found" => StatusCode::NOT_FOUND,
            "not_paired" | "not_initialized" => StatusCode::CONFLICT,
            "invalid" | "bad_request" => StatusCode::BAD_REQUEST,
            // A limit on writes from Home Assistant (security review BR-2).
            "too_many" => StatusCode::TOO_MANY_REQUESTS,
            "internal" => StatusCode::INTERNAL_SERVER_ERROR,
            // Sync's own codes: the server could not be reached, refused...
            _ => StatusCode::BAD_GATEWAY,
        };
        (status, Json(json!({ "error": self.0 }))).into_response()
    }
}

type Answer<T> = Result<Json<T>, Failure>;

/// Run `f` on the bridge off the async threads (SQLite and sync block).
async fn with<T: Send + 'static>(
    s: &Shared,
    changes: bool,
    f: impl FnOnce(&mut Bridge) -> Result<T, ApiError> + Send + 'static,
) -> Answer<T> {
    let b = s.bridge.clone();
    let out = tokio::task::spawn_blocking(move || {
        let mut g = b.lock().unwrap_or_else(|p| p.into_inner());
        f(&mut g)
    })
    .await
    .map_err(join_failed)?;
    if changes && out.is_ok() {
        s.changed.notify_one();
    }
    Ok(Json(out?))
}

/// A request that failed inside the bridge (a panic). What went wrong goes
/// to the log, never into the answer: a panic message can hold data.
pub(crate) fn join_failed(e: tokio::task::JoinError) -> Failure {
    eprintln!("housewright-bridge: a request failed inside the bridge: {e}");
    Failure(ApiError::internal(
        "Something went wrong inside the bridge. Its log has the details.".to_string(),
    ))
}

async fn auth(State(s): State<Shared>, headers: HeaderMap, req: Request, next: Next) -> Response {
    let ok = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|t| token_matches(&s.token_hash, t.trim()));
    if !ok {
        return Failure(ApiError {
            code: "unauthorized".into(),
            message: "The bridge's token is missing or wrong.".into(),
        })
        .into_response();
    }
    next.run(req).await
}

#[derive(Serialize)]
struct Health {
    ok: bool,
    service: &'static str,
    version: &'static str,
}

async fn health() -> Json<Health> {
    Json(Health {
        ok: true,
        service: "housewright-bridge",
        version: env!("CARGO_PKG_VERSION"),
    })
}

/// Bad JSON comes back as our own error shape.
fn body<T>(r: Result<Json<T>, axum::extract::rejection::JsonRejection>) -> Result<T, Failure> {
    r.map(|Json(t)| t)
        .map_err(|e| Failure(ApiError::invalid(e.body_text())))
}

type In<T> = Result<Json<T>, axum::extract::rejection::JsonRejection>;

pub fn router(s: Shared) -> Router {
    let api = Router::new()
        .route(
            "/api/v1/status",
            get(|State(s): State<Shared>| async move { with(&s, false, |b| b.status()).await }),
        )
        .route(
            "/api/v1/snapshot",
            get(|State(s): State<Shared>| async move { with(&s, false, |b| b.snapshot()).await }),
        )
        .route(
            "/api/v1/tasks",
            get(|State(s): State<Shared>| async move { with(&s, false, |b| b.tasks()).await }),
        )
        .route(
            "/api/v1/items",
            get(|State(s): State<Shared>| async move { with(&s, false, |b| b.items()).await }),
        )
        .route(
            "/api/v1/shopping",
            get(|State(s): State<Shared>| async move { with(&s, false, |b| b.shopping()).await }),
        )
        .route(
            "/api/v1/shopping/bought",
            post(|State(s): State<Shared>, a: In<BoughtIn>| async move {
                let a = body(a)?;
                with(&s, true, move |b| b.bought(a)).await
            }),
        )
        .route(
            "/api/v1/members",
            get(|State(s): State<Shared>| async move { with(&s, false, |b| b.members()).await }),
        )
        .route(
            "/api/v1/complete",
            post(|State(s): State<Shared>, a: In<CompleteIn>| async move {
                let a = body(a)?;
                with(&s, true, move |b| b.complete(a)).await
            }),
        )
        .route(
            "/api/v1/snooze",
            post(|State(s): State<Shared>, a: In<SnoozeIn>| async move {
                let a = body(a)?;
                with(&s, true, move |b| b.snooze(a)).await
            }),
        )
        .route(
            "/api/v1/readings",
            post(|State(s): State<Shared>, a: In<ReadingIn>| async move {
                let a = body(a)?;
                with(&s, true, move |b| b.reading(a)).await
            }),
        )
        .route(
            "/api/v1/events",
            post(|State(s): State<Shared>, a: In<EventIn>| async move {
                let a = body(a)?;
                with(&s, true, move |b| b.event(a)).await
            }),
        )
        .route(
            "/api/v1/devices/match",
            post(|State(s): State<Shared>, a: In<DevicesIn>| async move {
                let a = body(a)?;
                with(&s, false, move |b| b.match_devices(a.devices)).await
            }),
        )
        .route(
            "/api/v1/devices/import",
            post(|State(s): State<Shared>, a: In<DevicesIn>| async move {
                let a = body(a)?;
                with(&s, true, move |b| b.import_devices(a.devices)).await
            }),
        )
        .route(
            "/api/v1/pairing",
            post(|State(s): State<Shared>, a: In<PairIn>| async move {
                let a = body(a)?;
                with(&s, false, move |b| b.pair_start(a)).await
            })
            .get(|State(s): State<Shared>| async move { with(&s, true, |b| b.pair_poll()).await }),
        )
        .route(
            "/api/v1/pairing/confirm",
            post(|State(s): State<Shared>, a: In<ConfirmIn>| async move {
                let a = body(a)?;
                with(&s, true, move |b| b.pair_confirm(a.matches)).await
            }),
        )
        .route(
            "/api/v1/sync",
            post(|State(s): State<Shared>| async move {
                with(&s, false, |b| {
                    b.sync_quietly();
                    b.status()
                })
                .await
            }),
        )
        .layer(middleware::from_fn_with_state(s.clone(), auth));
    Router::new()
        .route("/api/v1/health", get(health))
        .merge(api)
        .fallback(|| async {
            Failure(ApiError {
                code: "not_found".into(),
                message: "No such address on the bridge.".into(),
            })
        })
        .layer(tower_http::limit::RequestBodyLimitLayer::new(256 * 1024))
        .with_state(s)
}

/// Limits for the local API's server.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Connections served at once; more wait until one closes.
    pub max_connections: u32,
    /// A connection that has not sent a whole request head in this time
    /// (or sits idle this long between requests) is closed.
    pub header_timeout: std::time::Duration,
}

impl Default for Limits {
    /// Home Assistant uses a handful of connections and sends each
    /// request at once; 64 and 30 seconds leave room for many times that.
    fn default() -> Self {
        Self {
            max_connections: 64,
            header_timeout: std::time::Duration::from_secs(30),
        }
    }
}

/// Serve `app` on `listener` (HTTP/1.1) until `shutdown` finishes, then
/// give requests in progress a few seconds to end.
pub async fn serve(
    listener: tokio::net::TcpListener,
    app: Router,
    limits: Limits,
    shutdown: impl std::future::Future<Output = ()> + Send,
) {
    let slots = Arc::new(tokio::sync::Semaphore::new(
        limits.max_connections.max(1) as usize
    ));
    tokio::pin!(shutdown);
    loop {
        let slot = tokio::select! {
            s = slots.clone().acquire_owned() => match s {
                Ok(s) => s,
                Err(_) => break,
            },
            _ = &mut shutdown => break,
        };
        let stream = tokio::select! {
            r = listener.accept() => match r {
                Ok((s, _)) => s,
                Err(e) => {
                    // Out of file handles and the like: wait a little.
                    eprintln!("housewright-bridge: accepting a connection: {e}");
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    continue;
                }
            },
            _ = &mut shutdown => break,
        };
        let service = hyper_util::service::TowerToHyperService::new(app.clone());
        tokio::spawn(async move {
            let _slot = slot;
            let mut b = hyper::server::conn::http1::Builder::new();
            b.timer(hyper_util::rt::TokioTimer::new())
                .header_read_timeout(limits.header_timeout);
            let _ = b
                .serve_connection(hyper_util::rt::TokioIo::new(stream), service)
                .await;
        });
    }
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        slots.acquire_many(limits.max_connections.max(1)),
    )
    .await;
}

/// Sync every `every`, and soon after each change.
pub async fn sync_loop(s: Shared, every: std::time::Duration) {
    loop {
        tokio::select! {
            _ = tokio::time::sleep(every) => {}
            _ = s.changed.notified() => {
                // Let a burst of changes settle into one sync.
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            }
        }
        let b = s.bridge.clone();
        let _ = tokio::task::spawn_blocking(move || {
            b.lock().unwrap_or_else(|p| p.into_inner()).sync_quietly();
        })
        .await;
    }
}

/// Reminders to other apps (D-342, D-344): every `every`, work out what
/// is due on the channels this bridge sends, send each without holding the
/// bridge's lock (each request takes at most ten seconds), then record what
/// happened. A status change (a problem, a test's answer) syncs at once.
pub async fn notify_loop(s: Shared, every: std::time::Duration) {
    loop {
        tokio::time::sleep(every).await;
        let b = s.bridge.clone();
        let changed = tokio::task::spawn_blocking(move || -> bool {
            let round = {
                let mut g = b.lock().unwrap_or_else(|p| p.into_inner());
                if !g.is_paired() {
                    return false;
                }
                match g.api().notify_prepare() {
                    Ok(r) => r,
                    Err(e) => {
                        // The kind of error only: a message could name a
                        // record.
                        eprintln!("housewright-bridge: reminders to other apps: {}", e.code);
                        return false;
                    }
                }
            };
            let results: Vec<_> = round
                .items
                .iter()
                .map(|o| housewright_notify::send(&o.request))
                .collect();
            let failed = results.iter().filter(|r| r.is_err()).count();
            if failed > 0 {
                // Never the address or the answer: both can hold a token.
                eprintln!(
                    "housewright-bridge: {failed} of {} message(s) to other apps did not go; the app shows why",
                    results.len()
                );
            }
            for e in &round.errors {
                eprintln!("housewright-bridge: reminders to other apps: one channel skipped ({e})");
            }
            let mut g = b.lock().unwrap_or_else(|p| p.into_inner());
            match g.api().notify_finish(round, results) {
                Ok(changed) => changed,
                Err(e) => {
                    eprintln!(
                        "housewright-bridge: reminders to other apps: could not record what was sent ({})",
                        e.code
                    );
                    false
                }
            }
        })
        .await
        .unwrap_or(false);
        if changed {
            s.changed.notify_one();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;

    /// A panic's message stays in the log (security review BR-7).
    #[tokio::test]
    async fn a_panic_message_never_reaches_the_answer() {
        let e = tokio::task::spawn_blocking(|| panic!("SECRET-IN-A-PANIC"))
            .await
            .unwrap_err();
        let r = join_failed(e).into_response();
        assert_eq!(r.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let body = r.into_body().collect().await.unwrap().to_bytes();
        let text = String::from_utf8_lossy(&body);
        assert!(!text.contains("SECRET"), "{text}");
        assert!(text.contains("internal"), "{text}");
    }
}
