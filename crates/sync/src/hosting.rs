//! Housewright hosting from a device (Phase 11, D-195 to D-220).
//!
//! Two kinds of request:
//!
//! * **Account** requests, with the payer's session token (`Bearer`):
//!   signing in by e-mail, the plan, checkout, billing, cancelling,
//!   deleting the account. Only the device that signed in holds a session;
//!   it is kept in this device's own sync state, never synced.
//! * **Household** requests, device-signed like sync: the plan as every
//!   device sees it, the extras and what they share, label reading, the
//!   encrypted download.
//!
//! Plus the check of the tenant page a hosted server serves (Q-42,
//! D-216): every file and the Content Security Policy header, against
//! this app's own release or a release signed by a key it trusts.

use std::collections::BTreeMap;

use housewright_core::store::Store;
use housewright_crypto::page::{PageCheck, PageRelease, TRUSTED_RELEASE_KEYS, check_served};
use housewright_crypto::wire::*;
use serde::Serialize;

use crate::client::{SyncClient, from_json};
use crate::state::State;
use crate::{HttpRequest, HttpResponse, Result, SyncError, check_server_url};

fn body<T: Serialize>(v: &T) -> Vec<u8> {
    serde_json::to_vec(v).expect("protocol types serialise")
}

impl SyncClient {
    /// One account request. `session` is the payer's session token.
    fn account_call(
        &mut self,
        server: &str,
        session: Option<&str>,
        method: &str,
        path: &str,
        b: Vec<u8>,
    ) -> Result<HttpResponse> {
        let server = check_server_url(server)?;
        let mut headers = vec![("content-type".to_string(), "application/json".to_string())];
        if let Some(s) = session {
            headers.push(("authorization".into(), format!("Bearer {s}")));
        }
        let timeout = self.run_timeout();
        let res = self
            .transport
            .send_within(
                HttpRequest {
                    method: method.into(),
                    url: format!("{server}{path}"),
                    headers,
                    body: b,
                },
                crate::limits::SMALL,
                timeout,
            )
            .map_err(SyncError::Offline)?;
        if (200..300).contains(&res.status) {
            Ok(res)
        } else {
            Err(SyncError::from_response(&res))
        }
    }

    /// A device-signed request to this household's server (`{space}` in
    /// the path is filled in). Public for the hosting commands and tests.
    pub fn call_signed(
        &mut self,
        store: &Store,
        method: &str,
        path: &str,
        b: Vec<u8>,
    ) -> Result<HttpResponse> {
        let st = State::load(store)?;
        let path = path.replace("{space}", &st.config.space.to_string());
        let server = st.config.server.clone();
        self.call(store, &server, Some(&st.secret), method, &path, b)
    }

    // -- account --------------------------------------------------------

    pub fn signin_start(&mut self, server: &str, email: &str) -> Result<SigninStarted> {
        let r = self.account_call(
            server,
            None,
            "POST",
            "/v1/account/signin",
            body(&SigninStart {
                email: email.into(),
            }),
        )?;
        from_json(&r)
    }

    /// Ask whether the e-mailed link was confirmed; with `code`, finish
    /// with the code from the e-mail instead.
    pub fn signin_poll(
        &mut self,
        server: &str,
        signin: &str,
        poll_secret: &str,
        code: Option<&str>,
    ) -> Result<SigninState> {
        let path = if code.is_some() {
            "/v1/account/signin/code"
        } else {
            "/v1/account/signin/poll"
        };
        let r = self.account_call(
            server,
            None,
            "POST",
            path,
            body(&SigninPoll {
                signin: signin.into(),
                poll_secret: poll_secret.into(),
                code: code.map(str::to_string),
            }),
        )?;
        from_json(&r)
    }

    pub fn account(&mut self, server: &str, session: &str) -> Result<AccountView> {
        let r = self.account_call(server, Some(session), "GET", "/v1/account", vec![])?;
        from_json(&r)
    }

    pub fn signout(&mut self, server: &str, session: &str) -> Result<()> {
        self.account_call(server, Some(session), "POST", "/v1/account/signout", vec![])?;
        Ok(())
    }

    /// Start the trial (or get a fresh claim) for creating the household.
    pub fn household_claim(&mut self, server: &str, session: &str) -> Result<String> {
        let r = self.account_call(
            server,
            Some(session),
            "POST",
            "/v1/account/household",
            vec![],
        )?;
        Ok(from_json::<HouseholdClaim>(&r)?.claim)
    }

    /// An address for the checkout page: `month`, `year`, `texts`, `labels`.
    pub fn checkout(&mut self, server: &str, session: &str, plan: &str) -> Result<String> {
        let r = self.account_call(
            server,
            Some(session),
            "POST",
            "/v1/account/checkout",
            body(&CheckoutRequest {
                plan: plan.into(),
                blocks: None,
            }),
        )?;
        check_open_url(&from_json::<OpenUrl>(&r)?.url, &check_server_url(server)?)
    }

    pub fn set_blocks(&mut self, server: &str, session: &str, blocks: u32) -> Result<()> {
        self.account_call(
            server,
            Some(session),
            "POST",
            "/v1/account/blocks",
            body(&CheckoutRequest {
                plan: String::new(),
                blocks: Some(blocks),
            }),
        )?;
        Ok(())
    }

    pub fn billing_portal(&mut self, server: &str, session: &str) -> Result<String> {
        let r = self.account_call(server, Some(session), "POST", "/v1/account/portal", vec![])?;
        check_open_url(&from_json::<OpenUrl>(&r)?.url, &check_server_url(server)?)
    }

    pub fn cancel_plan(&mut self, server: &str, session: &str) -> Result<()> {
        self.account_call(server, Some(session), "POST", "/v1/account/cancel", vec![])?;
        Ok(())
    }

    pub fn resume_plan(&mut self, server: &str, session: &str) -> Result<()> {
        self.account_call(server, Some(session), "POST", "/v1/account/resume", vec![])?;
        Ok(())
    }

    pub fn delete_account(&mut self, server: &str, session: &str, email: &str) -> Result<()> {
        self.account_call(
            server,
            Some(session),
            "POST",
            "/v1/account/delete",
            body(&DeleteAccount {
                email: email.into(),
            }),
        )?;
        Ok(())
    }

    // -- household ------------------------------------------------------

    /// The household's plan, as any of its devices may see it.
    pub fn hosting_plan(&mut self, store: &Store) -> Result<PlanView> {
        let r = self.call_signed(store, "GET", "/v1/s/{space}/hosting", vec![])?;
        from_json(&r)
    }

    pub fn extra_on(&mut self, store: &Store, extra: &str, disclosure: u32) -> Result<()> {
        self.call_signed(
            store,
            "PUT",
            &format!("/v1/s/{{space}}/extras/{}", path_part(extra)?),
            body(&ExtraOn { disclosure }),
        )?;
        Ok(())
    }

    pub fn extra_off(&mut self, store: &Store, extra: &str) -> Result<()> {
        self.call_signed(
            store,
            "DELETE",
            &format!("/v1/s/{{space}}/extras/{}", path_part(extra)?),
            vec![],
        )?;
        Ok(())
    }

    pub fn destinations(&mut self, store: &Store) -> Result<Vec<DestinationView>> {
        let r = self.call_signed(store, "GET", "/v1/s/{space}/extras/destinations", vec![])?;
        Ok(from_json::<DestinationList>(&r)?.destinations)
    }

    pub fn add_destination(
        &mut self,
        store: &Store,
        d: &NewDestination,
    ) -> Result<DestinationCreated> {
        let r = self.call_signed(store, "POST", "/v1/s/{space}/extras/destinations", body(d))?;
        from_json(&r)
    }

    pub fn verify_destination(&mut self, store: &Store, id: &str, code: &str) -> Result<()> {
        self.call_signed(
            store,
            "POST",
            &format!(
                "/v1/s/{{space}}/extras/destinations/{}/verify",
                path_part(id)?
            ),
            body(&VerifyDestination { code: code.into() }),
        )?;
        Ok(())
    }

    pub fn remove_destination(&mut self, store: &Store, id: &str) -> Result<()> {
        self.call_signed(
            store,
            "DELETE",
            &format!("/v1/s/{{space}}/extras/destinations/{}", path_part(id)?),
            vec![],
        )?;
        Ok(())
    }

    /// Replace one destination's upcoming reminders.
    pub fn put_reminders(&mut self, store: &Store, id: &str, s: &ReminderSchedule) -> Result<()> {
        self.call_signed(
            store,
            "PUT",
            &format!(
                "/v1/s/{{space}}/extras/destinations/{}/reminders",
                path_part(id)?
            ),
            body(s),
        )?;
        Ok(())
    }

    /// Send one photo to be read (AI label reading). The photo goes in
    /// this request only.
    pub fn read_label(
        &mut self,
        store: &Store,
        media_type: &str,
        image: &[u8],
    ) -> Result<LabelDraft> {
        let r = self.call_signed(
            store,
            "POST",
            "/v1/s/{space}/extras/labels",
            body(&LabelPhoto {
                media_type: media_type.into(),
                image: housewright_crypto::encoding::b64(image),
            }),
        )?;
        from_json(&r)
    }

    pub fn archive_ticket(&mut self, store: &Store) -> Result<ArchiveTicket> {
        let r = self.call_signed(store, "POST", "/v1/s/{space}/archive", vec![])?;
        let mut t: ArchiveTicket = from_json(&r)?;
        let server = State::load(store)?.config.server;
        t.url = check_open_url(&t.url, &server)?;
        Ok(t)
    }

    /// Point this device at a new address for the same household (after
    /// moving it with `import-archive`, D-217). The new server must already
    /// hold this household and this device: a signed request proves it.
    pub fn move_server(&mut self, store: &Store, server: &str) -> Result<()> {
        let server = check_server_url(server)?;
        let mut st = State::load(store)?;
        let path = format!("/v1/s/{}/devices", st.config.space);
        self.call(store, &server, Some(&st.secret), "GET", &path, vec![])?;
        st.config.server = server;
        st.save(store)
    }

    // -- the tenant page (Q-42, D-216) ----------------------------------

    /// Fetch the tenant page a server serves and judge it.
    pub fn check_link_page(&mut self, server: &str, min_release: u64) -> Result<PageCheck> {
        let server = check_server_url(server)?;
        let mut files = BTreeMap::new();
        let mut csp: Option<String> = None;
        let mut csp_same = true;
        for (path, _, _) in housewright_crypto::page::FILES.iter() {
            let timeout = self.run_timeout();
            let r = self
                .transport
                .send_within(
                    HttpRequest {
                        method: "GET".into(),
                        url: format!("{server}/l/{path}"),
                        headers: page_headers(path),
                        body: vec![],
                    },
                    crate::limits::PAGE_FILE,
                    timeout,
                )
                .map_err(SyncError::Offline)?;
            if r.status != 200 {
                files.insert(path.to_string(), format!("HTTP {}", r.status).into_bytes());
                continue;
            }
            let c = r
                .header("content-security-policy")
                .unwrap_or("")
                .to_string();
            match &csp {
                None => csp = Some(c),
                Some(first) if *first != c => csp_same = false,
                _ => {}
            }
            files.insert(path.to_string(), r.body);
        }
        let timeout = self.run_timeout();
        let release: Option<PageRelease> = self
            .transport
            .send_within(
                HttpRequest {
                    method: "GET".into(),
                    url: format!("{server}/l/release.json"),
                    headers: page_headers("release.json"),
                    body: vec![],
                },
                crate::limits::SMALL,
                timeout,
            )
            .ok()
            .filter(|r| r.status == 200)
            .and_then(|r| serde_json::from_slice(&r.body).ok());
        let csp = if csp_same {
            csp.unwrap_or_default()
        } else {
            "differs between files".into()
        };
        Ok(check_served(
            &files,
            &csp,
            release.as_ref(),
            TRUSTED_RELEASE_KEYS,
            min_release,
        ))
    }
}

/// Hosts (besides the hosting server itself) whose addresses the app may
/// open when the server hands one over: Paddle's checkout and customer
/// portal (review H1). The seller's own payment-link domain is added at
/// build time with `HW_OPEN_HOSTS` (comma-separated; docs/GO-LIVE.md).
pub const PAYMENT_HOSTS: &[&str] = &[
    "buy.paddle.com",
    "sandbox-buy.paddle.com",
    "checkout.paddle.com",
    "sandbox-checkout.paddle.com",
    "pay.paddle.io",
    "sandbox-pay.paddle.io",
    "customer-portal.paddle.com",
    "sandbox-customer-portal.paddle.com",
];

fn extra_open_hosts() -> Vec<&'static str> {
    option_env!("HW_OPEN_HOSTS")
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|h| !h.is_empty())
        .collect()
}

/// Check an address a hosting server asked the app to open (review H1):
/// the server's own origin, or `https://` on an allowed payment host. Never
/// any other scheme (`javascript:`, `data:`, ...), user info or IP literal.
pub fn check_open_url(url: &str, server: &str) -> Result<String> {
    let bad =
        || SyncError::Invalid("The hosting server sent an address the app will not open.".into());
    let u = url::Url::parse(url).map_err(|_| bad())?;
    let srv = url::Url::parse(server).map_err(|_| bad())?;
    if !u.username().is_empty() || u.password().is_some() {
        return Err(bad());
    }
    if u.origin() == srv.origin() && matches!(u.scheme(), "https" | "http") {
        return Ok(u.to_string());
    }
    let host = match u.host() {
        Some(url::Host::Domain(d)) => d.to_ascii_lowercase(),
        _ => return Err(bad()),
    };
    let allowed = PAYMENT_HOSTS.contains(&host.as_str())
        || extra_open_hosts()
            .iter()
            .any(|h| h.eq_ignore_ascii_case(&host));
    if u.scheme() == "https" && u.port().is_none() && allowed {
        Ok(u.to_string())
    } else {
        Err(bad())
    }
}

/// Headers a browser sends for the tenant page's files, so the page check
/// does not announce itself as this app (review SY-12). This only removes
/// the easy tells (the HTTP library's own User-Agent, no Accept); a server
/// set on telling them apart still can (connection details, timing), which
/// docs/SECURITY.md already lists as a known weakness.
fn page_headers(path: &str) -> Vec<(String, String)> {
    let accept = if path.ends_with(".html") || !path.contains('.') {
        "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"
    } else if path.ends_with(".css") {
        "text/css,*/*;q=0.1"
    } else {
        "*/*"
    };
    vec![
        (
            "user-agent".into(),
            "Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36".into(),
        ),
        ("accept".into(), accept.into()),
        ("accept-language".into(), "en-US,en;q=0.9".into()),
    ]
}

fn path_part(s: &str) -> Result<&str> {
    if !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        Ok(s)
    } else {
        Err(SyncError::Invalid("bad name".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_safe_addresses_are_opened() {
        let srv = "https://hosting.example.org";
        for ok in [
            "https://hosting.example.org/v1/archive/abc",
            "https://sandbox-customer-portal.paddle.com/cpl_1",
            "https://buy.paddle.com/checkout?_ptxn=txn_1",
        ] {
            assert!(check_open_url(ok, srv).is_ok(), "{ok}");
        }
        for bad in [
            "javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "http://hosting.example.org/x",
            "https://evil.example/x",
            "https://buy.paddle.com.evil.example/x",
            "https://user@buy.paddle.com/x",
            "https://buy.paddle.com:8443/x",
            "https://93.184.216.34/x",
            "file:///etc/passwd",
        ] {
            assert!(check_open_url(bad, srv).is_err(), "{bad}");
        }
        // A local test server's own addresses (plain HTTP on this machine).
        assert!(
            check_open_url(
                "http://127.0.0.1:9/a/test-checkout#month",
                "http://127.0.0.1:9"
            )
            .is_ok()
        );
    }
}
