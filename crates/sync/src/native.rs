//! A blocking HTTP transport for native builds (Android, desktop, tests),
//! with rustls and the Mozilla root certificates (webpki-roots).

use std::time::Duration;

use crate::{HttpRequest, HttpResponse, Transport};

pub struct UreqTransport {
    agent: ureq::Agent,
}

impl Default for UreqTransport {
    fn default() -> Self {
        Self::with_timeout(Duration::from_secs(60))
    }
}

impl UreqTransport {
    /// With a shorter limit per request (the Home Assistant bridge, which
    /// must not keep Home Assistant waiting on an unreachable server).
    pub fn with_timeout(timeout: Duration) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .http_status_as_error(false)
            // Never follow a redirect (review SY-6): ureq would carry the
            // signed request's headers to wherever the server points, plain
            // http:// included. A 3xx comes back as an answer and is
            // refused as an error by the client.
            .max_redirects(0)
            .build()
            .into();
        Self { agent }
    }
}

impl Transport for UreqTransport {
    fn send(&mut self, req: HttpRequest) -> Result<HttpResponse, String> {
        self.send_limited(req, crate::limits::PUBLIC)
    }

    /// Stops reading at `max_bytes` (review SY-9), so a server cannot make
    /// the app hold more than that in memory for one answer.
    fn send_limited(&mut self, req: HttpRequest, max_bytes: usize) -> Result<HttpResponse, String> {
        self.send_within(req, max_bytes, None)
    }

    /// With `timeout`, this one request gets that long in all (connecting,
    /// sending, the answer and its body) instead of the agent's own limit;
    /// every other setting (no redirects, statuses as answers) stays.
    fn send_within(
        &mut self,
        req: HttpRequest,
        max_bytes: usize,
        timeout: Option<Duration>,
    ) -> Result<HttpResponse, String> {
        // https:// only, or plain http:// to this device (review SY-6), so
        // nothing of a request can travel unprotected over a network.
        if !crate::transport_url_ok(&req.url) {
            return Err(
                "the app only connects over https:// (plain http:// only to this same device)"
                    .into(),
            );
        }
        let mut b = ureq::http::Request::builder()
            .method(req.method.as_str())
            .uri(&req.url);
        for (k, v) in &req.headers {
            b = b.header(k, v);
        }
        let mut request = b.body(req.body).map_err(|e| e.to_string())?;
        if let Some(t) = timeout {
            request = self
                .agent
                .configure_request(request)
                .timeout_global(Some(t))
                .build();
        }
        let mut res = self.agent.run(request).map_err(|e| e.to_string())?;
        let status = res.status().as_u16();
        let headers = res
            .headers()
            .iter()
            .filter_map(|(k, v)| v.to_str().ok().map(|v| (k.to_string(), v.to_string())))
            .collect();
        let body = res
            .body_mut()
            .with_config()
            .limit(max_bytes as u64)
            .read_to_vec()
            .map_err(|e| match e {
                ureq::Error::BodyExceedsLimit(_) => crate::limits::too_large(max_bytes),
                e => e.to_string(),
            })?;
        Ok(HttpResponse {
            status,
            headers,
            body,
        })
    }
}
