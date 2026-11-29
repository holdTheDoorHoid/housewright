//! `housewright-server`: see `docs/SELF-HOSTING.md`.

use std::net::SocketAddr;
use std::path::PathBuf;

use clap::Parser;
use housewright_server::{AppState, Config, Listen, serve};

/// Housewright sync server. Stores and relays only encrypted data.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// Address and port to listen on.
    #[arg(long, env = "HW_LISTEN", default_value = "127.0.0.1:8787")]
    listen: SocketAddr,
    /// Where the database and encrypted files are kept.
    #[arg(long, env = "HW_DATA_DIR", default_value = "./housewright-data")]
    data_dir: PathBuf,
    /// TLS certificate chain (PEM). With --tls-key, serve HTTPS directly.
    #[arg(long, env = "HW_TLS_CERT", requires = "tls_key")]
    tls_cert: Option<PathBuf>,
    /// TLS private key (PEM).
    #[arg(long, env = "HW_TLS_KEY", requires = "tls_cert")]
    tls_key: Option<PathBuf>,
    /// Plain HTTP behind a reverse proxy that does TLS (Caddy, nginx).
    /// Trusts the proxy's X-Forwarded-For for rate limiting.
    #[arg(long, env = "HW_BEHIND_PROXY")]
    behind_proxy: bool,
    /// Path prefix when the proxy does not strip one, e.g. /housewright.
    #[arg(long, env = "HW_BASE_PATH", default_value = "")]
    base_path: String,
    /// The token a new household needs (typed once at setup). Without this
    /// flag the server makes one on first start, keeps it in the data
    /// folder (`registration-token`) and prints it (D-105).
    #[arg(long, env = "HW_REGISTRATION_TOKEN")]
    registration_token: Option<String>,
    /// Let anyone who can reach the server add a household (no token).
    #[arg(long, env = "HW_OPEN_REGISTRATION")]
    open_registration: bool,
    /// Most a household may store, in megabytes (changes and files).
    #[arg(long, env = "HW_HOUSEHOLD_QUOTA_MB", default_value_t = 2048)]
    household_quota_mb: u64,
    /// Most a household's report and job links may hold, in megabytes
    /// (kept apart from the sync quota, so links can never stop sync).
    #[arg(long, env = "HW_LINK_QUOTA_MB", default_value_t = 256)]
    link_quota_mb: u64,
    /// Most households this server will hold.
    #[arg(long, env = "HW_MAX_HOUSEHOLDS", default_value_t = 20)]
    max_households: u64,
    /// Do not download the public US recall list (CPSC) for the
    /// households' devices; they then fetch it themselves (D-154).
    #[arg(long, env = "HW_NO_RECALL_FEED")]
    no_recall_feed: bool,
    /// How often to download new recalls, in minutes.
    #[arg(long, env = "HW_RECALL_EVERY_MINUTES", default_value_t = 60)]
    recall_every_minutes: u64,
    /// Where to download recalls from (for testing against a stand-in;
    /// the default is the CPSC Recalls API).
    #[arg(long, env = "HW_RECALL_SOURCE", hide = true)]
    recall_source: Option<String>,
    /// Pause between requests during the first download, in milliseconds.
    #[arg(long, env = "HW_RECALL_PAUSE_MS", hide = true)]
    recall_pause_ms: Option<u64>,
}

#[tokio::main]
async fn main() {
    let a = Args::parse();
    let mut cfg = Config::new(&a.data_dir);
    cfg.behind_proxy = a.behind_proxy;
    cfg.max_households = a.max_households;
    cfg.quota_bytes = a.household_quota_mb.saturating_mul(1024 * 1024);
    cfg.link_quota_bytes = a.link_quota_mb.saturating_mul(1024 * 1024);
    cfg.recalls.enabled = !a.no_recall_feed;
    cfg.recalls.every_ms = a.recall_every_minutes.max(5).saturating_mul(60_000);
    if let Some(s) = a.recall_source.filter(|s| !s.is_empty()) {
        cfg.recalls.source = s;
    }
    if let Some(p) = a.recall_pause_ms {
        cfg.recalls.pause_ms = p;
    }
    cfg.registration_token = if a.open_registration {
        None
    } else if let Some(t) = a.registration_token.filter(|t| !t.is_empty()) {
        Some(t)
    } else {
        match housewright_server::stored_token(&a.data_dir) {
            Ok(t) => {
                eprintln!(
                    "housewright-server: registration token (type it once when turning on sync): {t}\n  (also in {}/registration-token; --open-registration turns this off)",
                    a.data_dir.display()
                );
                Some(t)
            }
            Err(e) => {
                eprintln!("housewright-server: {e}");
                std::process::exit(1);
            }
        }
    };
    let state = match AppState::open(cfg) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("housewright-server: {e}");
            std::process::exit(1);
        }
    };
    let listen = match (a.tls_cert, a.tls_key) {
        (Some(cert), Some(key)) => Listen::Tls {
            addr: a.listen,
            cert,
            key,
        },
        _ => {
            if !a.behind_proxy && !a.listen.ip().is_loopback() {
                eprintln!(
                    "housewright-server: warning: plain HTTP on {} without --behind-proxy. \
                     Data stays end-to-end encrypted, but use TLS or a proxy for anything \
                     beyond a home network.",
                    a.listen
                );
            }
            Listen::Plain(a.listen)
        }
    };
    eprintln!(
        "housewright-server {} listening on {} ({}), data in {}",
        env!("CARGO_PKG_VERSION"),
        a.listen,
        match &listen {
            Listen::Tls { .. } => "https",
            Listen::Plain(_) => "http",
        },
        a.data_dir.display()
    );
    if let Err(e) = serve(state, &a.base_path, listen).await {
        eprintln!("housewright-server: {e}");
        std::process::exit(1);
    }
}
