//! `housewright-server`: see `docs/SELF-HOSTING.md`.

use std::net::SocketAddr;
use std::path::PathBuf;

use clap::Parser;
use housewright_server::{AppState, Config, Listen, serve};

/// Housewright sync server. Stores and relays only encrypted data.
#[derive(Parser)]
#[command(version)]
struct Args {
    #[command(subcommand)]
    cmd: Option<Cmd>,
    /// Run as Housewright hosting with this settings file (Phase 11;
    /// deploy/hosted/hosted.example.toml). Without it the server is a
    /// self-hosted server, exactly as before.
    #[arg(long, env = "HW_HOSTED")]
    hosted: Option<PathBuf>,
    /// Address and port to listen on.
    #[arg(long, env = "HW_LISTEN", default_value = "127.0.0.1:8787")]
    listen: SocketAddr,
    /// Where the database and encrypted files are kept.
    #[arg(
        long,
        env = "HW_DATA_DIR",
        default_value = "./housewright-data",
        global = true
    )]
    data_dir: PathBuf,
    /// TLS certificate chain (PEM). With --tls-key, serve HTTPS directly.
    #[arg(long, env = "HW_TLS_CERT", requires = "tls_key")]
    tls_cert: Option<PathBuf>,
    /// TLS private key (PEM).
    #[arg(long, env = "HW_TLS_KEY", requires = "tls_cert")]
    tls_key: Option<PathBuf>,
    /// Plain HTTP behind a reverse proxy that does TLS (Caddy, nginx).
    /// Trusts the proxy's X-Forwarded-For for rate limiting, on requests
    /// that come from this machine or from a --trusted-proxy address.
    #[arg(long, env = "HW_BEHIND_PROXY")]
    behind_proxy: bool,
    /// With --behind-proxy: a proxy on another machine or container
    /// (an address or a range such as 172.16.0.0/12) whose
    /// X-Forwarded-For is believed. Repeat it, or separate with commas.
    #[arg(long, env = "HW_TRUSTED_PROXY", value_delimiter = ',')]
    trusted_proxy: Vec<housewright_server::Cidr>,
    /// Path prefix when the proxy does not strip one, e.g. /housewright.
    #[arg(long, env = "HW_BASE_PATH", default_value = "")]
    base_path: String,
    /// The token a new household needs (typed once at setup). Without this
    /// flag the server makes one on first start, keeps it in the data
    /// folder (`registration-token`) and prints it (D-105).
    #[arg(long, env = "HW_REGISTRATION_TOKEN")]
    registration_token: Option<String>,
    /// Let anyone who can reach the server add a household (no token).
    /// Only on a private network. Web pages in a browser cannot add one
    /// then (any site someone on the network visits could otherwise fill
    /// the server), except from the origins in --app-origin.
    #[arg(long, env = "HW_OPEN_REGISTRATION")]
    open_registration: bool,
    /// With --open-registration: the origin of your household web app
    /// (e.g. https://home.example:8443), which may then add a household
    /// from the browser. Repeat it, or separate with commas.
    #[arg(long, env = "HW_APP_ORIGIN", value_delimiter = ',')]
    app_origin: Vec<String>,
    /// Requests with a body (up to 4 MB each) handled at once; more are
    /// told the server is busy and try again later.
    #[arg(long, env = "HW_MAX_BODIES", default_value_t = 64)]
    max_bodies: usize,
    /// File uploads (up to 26 MB each) handled at once.
    #[arg(long, env = "HW_MAX_UPLOADS", default_value_t = 8)]
    max_uploads: usize,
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

#[derive(clap::Subcommand)]
enum Cmd {
    /// Print the tenant page's release record (its file hashes and digest);
    /// with --sign-key, signed with the offline release key (D-216).
    PageRelease {
        #[arg(long)]
        sign_key: Option<PathBuf>,
        /// The release number to sign (monotonic; defaults to this build's).
        #[arg(long)]
        release: Option<u64>,
    },
    /// Make a new offline release key (32 random bytes) and print its
    /// public half, to compile into the app.
    ReleaseKey {
        #[arg(long)]
        out: PathBuf,
    },
    /// Copy the databases consistently into a folder, for backups (the
    /// server may keep running). `blobs/` is backed up as it is.
    Snapshot {
        #[arg(long)]
        out: PathBuf,
    },
    /// Load a household's encrypted copy (from "Download everything" on
    /// Housewright hosting) into this server's data folder. Stop the
    /// server first.
    ImportArchive { file: PathBuf },
}

fn run_cmd(cmd: Cmd, data_dir: &std::path::Path) -> Result<(), String> {
    use housewright_crypto::page::{PageManifest, PageRelease};
    match cmd {
        Cmd::PageRelease { sign_key, release } => {
            let m = PageManifest::current();
            let r = match sign_key {
                Some(p) => {
                    let b = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
                    let seed: [u8; 32] = b
                        .try_into()
                        .map_err(|_| "the release key must be 32 bytes".to_string())?;
                    PageRelease::sign(
                        m,
                        release.unwrap_or(housewright_crypto::page::PAGE_RELEASE),
                        &seed,
                    )
                }
                None => PageRelease::unsigned(m),
            };
            println!(
                "{}",
                serde_json::to_string_pretty(&r).map_err(|e| e.to_string())?
            );
        }
        Cmd::ReleaseKey { out } => {
            if out.exists() {
                return Err(format!("{} exists; not overwriting a key", out.display()));
            }
            let seed = housewright_crypto::primitives::random::<32>().map_err(|e| e.to_string())?;
            std::fs::write(&out, seed).map_err(|e| format!("{}: {e}", out.display()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o600));
            }
            let r = PageRelease::sign(PageManifest::current(), 0, &seed);
            println!("{}", r.key.unwrap_or_default());
        }
        Cmd::Snapshot { out } => housewright_server::snapshot(data_dir, &out)?,
        Cmd::ImportArchive { file } => {
            let state = AppState::open(Config::new(data_dir))?;
            let space = housewright_server::hosted::archive::import_archive(&state, &file)?;
            eprintln!(
                "housewright-server: imported household {space}. Restore a device with the recovery key, or point the household's devices at this server."
            );
        }
    }
    Ok(())
}

#[tokio::main]
async fn main() {
    let mut a = Args::parse();
    if let Some(cmd) = a.cmd.take() {
        if let Err(e) = run_cmd(cmd, &a.data_dir) {
            eprintln!("housewright-server: {e}");
            std::process::exit(1);
        }
        return;
    }
    let mut cfg = Config::new(&a.data_dir);
    if let Some(p) = &a.hosted {
        let setup = housewright_server::hosted::HostedConfig::load(p)
            .and_then(|h| housewright_server::hosted::HostedSetup::from_config(h, &a.data_dir));
        match setup {
            Ok(s) => {
                for (what, v) in [
                    ("billing", &s.cfg.providers.billing),
                    ("e-mail", &s.cfg.providers.email),
                    ("texts", &s.cfg.providers.sms),
                    ("push", &s.cfg.providers.push),
                    ("labels", &s.cfg.providers.labels),
                ] {
                    if v == "fake" {
                        eprintln!(
                            "housewright-server: TEST MODE: {what} uses the fake provider (nothing is sent or charged)"
                        );
                    }
                }
                cfg.hosted = Some(s);
            }
            Err(e) => {
                eprintln!("housewright-server: {e}");
                std::process::exit(1);
            }
        }
    }
    cfg.behind_proxy = a.behind_proxy;
    cfg.trusted_proxies = a.trusted_proxy.clone();
    cfg.app_origins = a.app_origin.clone();
    cfg.http.bodies = a.max_bodies.max(1);
    cfg.http.blob_bodies = a.max_uploads.max(1);
    if !a.trusted_proxy.is_empty() && !a.behind_proxy {
        eprintln!(
            "housewright-server: warning: --trusted-proxy has no effect without --behind-proxy"
        );
    }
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
    cfg.registration_token = if a.open_registration || cfg.hosted.is_some() {
        // Hosted: each household needs its account's one-time claim instead.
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
