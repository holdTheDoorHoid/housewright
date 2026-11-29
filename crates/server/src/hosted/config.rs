//! The hosted service's settings file (`--hosted hosted.toml`). Secrets are
//! never in it: it names files that hold them (systemd credentials in
//! production, see `deploy/hosted/`). An example with every key is
//! `deploy/hosted/hosted.example.toml`.

use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostedConfig {
    /// The address people and devices use (`https://sync.example.org`).
    pub public_url: String,
    /// The seller of record (D-203): a placeholder until the owner's
    /// business exists.
    #[serde(default = "d_seller")]
    pub seller_name: String,
    #[serde(default = "d_support")]
    pub support_email: String,
    /// The From address of every e-mail.
    #[serde(default = "d_from")]
    pub from_email: String,
    #[serde(default)]
    pub plan: PlanConfig,
    #[serde(default)]
    pub caps: CapsConfig,
    #[serde(default)]
    pub limits: LimitsConfig,
    #[serde(default)]
    pub prices: PriceLabels,
    #[serde(default)]
    pub providers: ProviderChoice,
    #[serde(default)]
    pub paddle: PaddleConfig,
    #[serde(default)]
    pub postmark: PostmarkConfig,
    #[serde(default)]
    pub twilio: TwilioConfig,
    #[serde(default)]
    pub claude: ClaudeConfig,
    #[serde(default)]
    pub push: PushConfig,
    /// A signed release record for the tenant page (`housewright-server
    /// page-release --sign-key`), served at `/l/release.json`.
    #[serde(default)]
    pub page_release_file: Option<PathBuf>,
    /// Allow the fake providers on a public address (review HO-15). Off
    /// by default: a server on a real address with a fake payment or mail
    /// provider refuses to start unless this says so.
    #[serde(default)]
    pub test_mode: bool,
}

fn d_seller() -> String {
    "{{SELLER_NAME}}".into()
}
fn d_support() -> String {
    "{{SUPPORT_EMAIL}}".into()
}
fn d_from() -> String {
    "{{FROM_EMAIL}}".into()
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PlanConfig {
    pub trial_days: u32,
    pub trial_gb: u64,
    pub paid_gb: u64,
    pub block_gb: u64,
    pub max_blocks: u32,
    pub read_only_days: u32,
    /// The second warning goes this many days before deletion.
    pub second_warning_days: u32,
}

impl Default for PlanConfig {
    fn default() -> Self {
        Self {
            trial_days: 30,
            trial_gb: 2,
            paid_gb: 25,
            block_gb: 50,
            max_blocks: 20,
            read_only_days: 60,
            second_warning_days: 7,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct CapsConfig {
    pub texts: u32,
    pub labels: u32,
    pub trial_texts: u32,
    pub trial_labels: u32,
    pub texts_topup: u32,
    pub labels_topup: u32,
}

impl Default for CapsConfig {
    fn default() -> Self {
        Self {
            texts: 50,
            labels: 30,
            // Texts and AI label reading come with a paid plan only
            // (D-221, review H2): the trial has e-mail and push.
            trial_texts: 0,
            trial_labels: 0,
            texts_topup: 100,
            labels_topup: 50,
        }
    }
}

/// Service-wide daily ceilings and anti-abuse limits (review H2, M3). When
/// a ceiling is reached the extras fall back calmly (texts go by e-mail or
/// push, label reading asks to type); nothing is ever billed.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct LimitsConfig {
    /// Texts sent by the whole service in one UTC day.
    pub daily_texts: u32,
    /// AI label readings by the whole service in one UTC day.
    pub daily_labels: u32,
    /// Confirmation-code e-mails by the whole service in one UTC day.
    pub daily_code_mail: u32,
    /// Of those, the most that trial households may cause (review pass 2,
    /// P3): throwaway trials cannot use up everyone's budget.
    pub daily_code_mail_trial: u32,
    /// Codes one address or number may receive from one household in a
    /// UTC day.
    pub codes_per_recipient_day: u32,
    /// Codes one address or number may receive in all in a UTC day (a
    /// higher ceiling, so one household cannot lock an address out).
    pub codes_per_address_day: u32,
    /// Reminder addresses one household may add in a UTC day (removed
    /// ones count too).
    pub adds_per_household_day: u32,
    /// Sign-in e-mails to one mailbox in an hour, and in a UTC day, from
    /// everyone together (review pass 3, Q1).
    pub signin_mail_per_mailbox_hour: u32,
    pub signin_mail_per_mailbox_day: u32,
    /// Sign-in e-mails by the whole service in a UTC day; reaching it
    /// logs an alert. High enough that a few networks cannot use it up.
    pub daily_signin_mail: u32,
    /// Sign-in e-mails one network (IPv6 /48, IPv4 /24) may cause in a UTC
    /// day, to all mailboxes together (review HO-7): one network cannot
    /// use up the service's day.
    pub signin_mail_per_network_day: u32,
    /// Reminders sent to one destination in a UTC day; past it the rest of
    /// that day's are dropped (review HO-3). A home's own schedule never
    /// comes near it.
    pub reminders_per_destination_day: u32,
    /// Reminders sent for one household in a UTC day, all destinations.
    pub reminders_per_household_day: u32,
    /// Reminder e-mails (fallbacks from texts included) by the whole
    /// service in a UTC day; reaching it logs an ALERT and reminders wait.
    pub daily_reminder_mail: u32,
    /// Web pushes by the whole service in a UTC day (the same).
    pub daily_push: u32,
    /// "Download everything" streams at once, service-wide; each
    /// household has at most one (review HO-2). More are told "busy".
    pub archive_streams: u32,
    /// A download whose reader takes nothing for this long is ended, and
    /// its thread and slot are freed (review HO-2).
    pub archive_stall_seconds: u64,
    /// New free trials the whole service starts in a UTC day (review
    /// HO-5); past it, "try tomorrow" and an ALERT.
    pub daily_new_trials: u32,
    /// Below this much free disk, trial households can no longer add data
    /// (review HO-5; an ALERT is logged).
    pub trial_min_free_gb: u64,
    /// Below this much, nobody can (paid households included).
    pub min_free_gb: u64,
}

impl Default for LimitsConfig {
    fn default() -> Self {
        Self {
            daily_texts: 2000,
            daily_labels: 1000,
            daily_code_mail: 5000,
            daily_code_mail_trial: 500,
            codes_per_recipient_day: 3,
            codes_per_address_day: 10,
            adds_per_household_day: 10,
            signin_mail_per_mailbox_hour: 10,
            signin_mail_per_mailbox_day: 30,
            daily_signin_mail: 50_000,
            signin_mail_per_network_day: 200,
            reminders_per_destination_day: 50,
            reminders_per_household_day: 200,
            daily_reminder_mail: 20_000,
            daily_push: 100_000,
            archive_streams: 4,
            archive_stall_seconds: 60,
            daily_new_trials: 300,
            trial_min_free_gb: 10,
            min_free_gb: 2,
        }
    }
}

/// Prices as shown to people. The amounts charged live in Paddle; these
/// must say the same (docs/GO-LIVE.md).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PriceLabels {
    pub month: String,
    pub year: String,
    pub block: String,
    pub texts: String,
    pub labels: String,
}

impl Default for PriceLabels {
    fn default() -> Self {
        Self {
            month: "$5 a month".into(),
            year: "$50 a year".into(),
            block: "$2 a month ($20 a year) for each 50 GB more".into(),
            texts: "$3 for 100 more texts".into(),
            labels: "$2 for 50 more label readings".into(),
        }
    }
}

/// Which implementation of each provider to use: the real one, or
/// `fake` (writes what it would send to `outbox`, for tests and demos).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ProviderChoice {
    pub billing: String,
    pub email: String,
    pub sms: String,
    pub labels: String,
    pub push: String,
    /// Where fake providers write (`outbox.jsonl` inside it).
    pub outbox: Option<PathBuf>,
}

impl Default for ProviderChoice {
    fn default() -> Self {
        Self {
            billing: "paddle".into(),
            email: "postmark".into(),
            sms: "twilio".into(),
            labels: "claude".into(),
            push: "webpush".into(),
            outbox: None,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PaddleConfig {
    /// `sandbox` (default) or `live`; nothing else (review HO-15).
    pub environment: String,
    pub api_key_file: Option<PathBuf>,
    pub webhook_secret_file: Option<PathBuf>,
    pub price_month: String,
    pub price_year: String,
    pub price_block_month: String,
    pub price_block_year: String,
    pub price_texts: String,
    pub price_labels: String,
}

impl Default for PaddleConfig {
    fn default() -> Self {
        Self {
            environment: "sandbox".into(),
            api_key_file: None,
            webhook_secret_file: None,
            price_month: String::new(),
            price_year: String::new(),
            price_block_month: String::new(),
            price_block_year: String::new(),
            price_texts: String::new(),
            price_labels: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PostmarkConfig {
    pub token_file: Option<PathBuf>,
    pub message_stream: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct TwilioConfig {
    pub account_sid: String,
    pub auth_token_file: Option<PathBuf>,
    pub messaging_service_sid: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ClaudeConfig {
    pub api_key_file: Option<PathBuf>,
    pub model: String,
}

impl Default for ClaudeConfig {
    fn default() -> Self {
        Self {
            api_key_file: None,
            // From the claude-api reference (D-211).
            model: "claude-opus-5-5".into(),
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PushConfig {
    pub enabled: bool,
    /// Push services a subscription may point at (exact host names, or
    /// `*.suffix`). Anything else is refused, so the server can never be
    /// made to send requests to an arbitrary address.
    pub allowed_hosts: Vec<String>,
}

impl Default for PushConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            allowed_hosts: vec![
                "fcm.googleapis.com".into(),
                "updates.push.services.mozilla.com".into(),
                "web.push.apple.com".into(),
                "*.notify.windows.com".into(),
            ],
        }
    }
}

impl PushConfig {
    /// A push endpoint the server may send to (review M1), parsed with a
    /// real URL parser: `https`, a host name (never an IP literal) on the
    /// allow-list, no user info, no port, no fragment. A query is allowed
    /// (Microsoft's endpoints carry `?token=`); the host is the parsed one,
    /// so `?` or `#` cannot smuggle another host past the list. Returns
    /// the parsed URL, which is what is then requested.
    pub fn endpoint_ok(&self, endpoint: &str) -> Option<url::Url> {
        if endpoint.len() > 1024 {
            return None;
        }
        let u = url::Url::parse(endpoint).ok()?;
        let host = match u.host()? {
            url::Host::Domain(d) => d.to_string(),
            _ => return None,
        };
        let ok = u.scheme() == "https"
            && u.username().is_empty()
            && u.password().is_none()
            && u.port().is_none()
            && u.fragment().is_none()
            && !endpoint.contains(['#', '@', '\\'])
            && self.host_allowed(&host);
        ok.then_some(u)
    }

    pub fn host_allowed(&self, host: &str) -> bool {
        let host = host.to_ascii_lowercase();
        self.allowed_hosts.iter().any(|a| {
            if let Some(suffix) = a.strip_prefix("*.") {
                host.ends_with(&format!(".{suffix}"))
            } else {
                *a == host
            }
        })
    }
}

impl HostedConfig {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let c: HostedConfig =
            toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        c.check()?;
        Ok(c)
    }

    /// A configuration with every provider faked (tests, demos).
    pub fn fake(public_url: &str) -> Self {
        HostedConfig {
            public_url: public_url.into(),
            seller_name: d_seller(),
            support_email: d_support(),
            from_email: d_from(),
            plan: PlanConfig::default(),
            caps: CapsConfig::default(),
            // No free-disk marks in tests and demos (review HO-5): the
            // machine's own free space must not decide what a test sees.
            limits: LimitsConfig {
                trial_min_free_gb: 0,
                min_free_gb: 0,
                ..LimitsConfig::default()
            },
            prices: PriceLabels::default(),
            providers: ProviderChoice {
                billing: "fake".into(),
                email: "fake".into(),
                sms: "fake".into(),
                labels: "fake".into(),
                push: "fake".into(),
                outbox: None,
            },
            paddle: PaddleConfig {
                environment: "sandbox".into(),
                price_month: "pri_test_month".into(),
                price_year: "pri_test_year".into(),
                price_block_month: "pri_test_block_month".into(),
                price_block_year: "pri_test_block_year".into(),
                price_texts: "pri_test_texts".into(),
                price_labels: "pri_test_labels".into(),
                ..Default::default()
            },
            postmark: PostmarkConfig::default(),
            twilio: TwilioConfig::default(),
            claude: ClaudeConfig::default(),
            push: PushConfig::default(),
            page_release_file: None,
            test_mode: true,
        }
    }

    /// The public address is this machine's (tests and demos).
    pub fn is_local(&self) -> bool {
        let u = self.public_url.trim_end_matches('/');
        u.starts_with("http://127.0.0.1") || u.starts_with("http://localhost")
    }

    pub fn check(&self) -> Result<(), String> {
        let u = self.public_url.trim_end_matches('/');
        if !(u.starts_with("https://") || self.is_local()) {
            return Err("public_url must start with https://".into());
        }
        if !matches!(self.paddle.environment.as_str(), "sandbox" | "live") {
            return Err("paddle.environment must be \"sandbox\" or \"live\"".into());
        }
        let p = &self.providers;
        let fake = [&p.billing, &p.email, &p.sms, &p.labels, &p.push]
            .iter()
            .any(|v| v.as_str() == "fake");
        if fake && !(self.test_mode || self.is_local()) {
            return Err(format!(
                "a provider is \"fake\" (nothing is sent or charged) but public_url is {u}: set test_mode = true to run a test server there"
            ));
        }
        if self.plan.trial_days == 0 || self.plan.read_only_days < self.plan.second_warning_days {
            return Err("plan: trial_days must be at least 1 and read_only_days at least second_warning_days".into());
        }
        Ok(())
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.public_url.trim_end_matches('/'))
    }

    pub fn gb(n: u64) -> u64 {
        n.saturating_mul(1024 * 1024 * 1024)
    }
}

/// Read a secret from a file (trimmed). Errors name the file, never its
/// contents.
pub fn read_secret(p: &Option<PathBuf>, what: &str) -> Result<String, String> {
    let p = p
        .as_ref()
        .ok_or_else(|| format!("hosted settings: {what} is not set"))?;
    let s = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let s = s.trim().to_string();
    if s.is_empty() {
        return Err(format!("{} is empty", p.display()));
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_example_settings_file_is_valid() {
        let c: HostedConfig = toml::from_str(include_str!(
            "../../../../deploy/hosted/hosted.example.toml"
        ))
        .unwrap();
        c.check().unwrap();
        assert_eq!(c.providers.billing, "paddle");
        assert_eq!(c.paddle.environment, "sandbox");
        assert_eq!(c.claude.model, "claude-opus-5-5");
        assert!(c.push.host_allowed("fcm.googleapis.com"));
        assert!(c.push.host_allowed("wns2-bn3p.notify.windows.com"));
        assert!(!c.push.host_allowed("notify.windows.com.evil.example"));
        assert!(!c.push.host_allowed("evil.example"));
        // Review M1: what a naive split would let through.
        for bad in [
            "https://evil.example?.notify.windows.com/x",
            "https://169.254.169.254#.notify.windows.com",
            "https://evil.example#.notify.windows.com/x",
            "https://fcm.googleapis.com@evil.example/x",
            "https://evil.example\\@fcm.googleapis.com/x",
            "https://fcm.googleapis.com:8443/x",
            "https://127.0.0.1/x",
            "https://[::1]/x",
            "http://fcm.googleapis.com/x",
            "https://notify.windows.com.evil.example/x",
        ] {
            assert!(c.push.endpoint_ok(bad).is_none(), "{bad}");
        }
        assert!(
            c.push
                .endpoint_ok("https://fcm.googleapis.com/fcm/send/abc")
                .is_some()
        );
        assert!(
            c.push
                .endpoint_ok("https://wns2-bn3p.notify.windows.com/w/?token=x")
                .is_some()
        );
        assert!(
            c.push
                .endpoint_ok("https://wns2-bn3p.notify.windows.com/w/abc")
                .is_some()
        );
    }

    #[test]
    fn fake_providers_only_in_test_mode() {
        let mut c = HostedConfig::fake("https://sync.example.org");
        assert!(c.check().is_ok(), "the fake configuration says test_mode");
        c.test_mode = false;
        assert!(c.check().is_err());
        c.public_url = "http://127.0.0.1:8787".into();
        assert!(c.check().is_ok(), "this machine is always a test");
        for env in ["Live", "production", ""] {
            c.paddle.environment = env.into();
            assert!(c.check().is_err(), "{env}");
        }
        let d: HostedConfig = toml::from_str("public_url = \"https://x.example\"").unwrap();
        assert_eq!(d.paddle.environment, "sandbox");
        assert!(!d.test_mode);
        d.check().unwrap();
    }

    #[test]
    fn plain_http_is_only_for_this_machine() {
        let mut c = HostedConfig::fake("http://example.org");
        assert!(c.check().is_err());
        c.public_url = "http://127.0.0.1:8787".into();
        assert!(c.check().is_ok());
    }
}
