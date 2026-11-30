//! A generic JSON webhook, for n8n, Node-RED, Zapier-style services or
//! your own script. `POST <url>` with `Content-Type: application/json` and,
//! when a token is set, `Authorization: Bearer <token>`. The body
//! (version 1, D-347):
//!
//! ```json
//! {"source": "housewright", "version": 1, "kind": "due",
//!  "title": "...", "message": "...", "at": "2026-11-30T14:00:00Z",
//!  "key": "..."}
//! ```
//!
//! `kind` is `due`, `follow_up`, `rescheduled`, `notice` or `test`; `key`
//! is the same for a repeat of the same message, so a receiver can drop it.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::*;

pub const VERSION: u32 = 1;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Webhook {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

impl Channel for Webhook {
    fn service(&self) -> Service {
        Service::Webhook
    }

    fn check(&self) -> Result<Vec<String>, String> {
        need(&self.url, "address")?;
        let c = check_url(&self.url, true)?;
        if let Some(t) = &self.token {
            plain_token(t, "token", 8, 512)?;
        }
        Ok(c.warning.into_iter().collect())
    }

    fn build(&self, m: &Message) -> Request {
        let (title, message) = m.clipped();
        let r = Request::json(
            Service::Webhook,
            "POST",
            // The parsed form (scheme and host lower-cased), the one checked.
            check_url(&self.url, true)
                .map(|c| c.url.to_string())
                .unwrap_or_default(),
            json!({
                "source": "housewright",
                "version": VERSION,
                "kind": m.kind,
                "title": title,
                "message": message,
                "at": m.at,
                "key": m.key,
            }),
        );
        match &self.token {
            Some(t) => r.header("Authorization", format!("Bearer {t}")),
            None => r,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    #[test]
    fn request_shape() {
        let w = Webhook {
            url: "https://n8n.example.org/webhook/abc".into(),
            token: Some("s3cret-token".into()),
        };
        assert!(w.check().unwrap().is_empty());
        let mut m = msg();
        m.kind = MessageKind::FollowUp;
        let r = w.request(&m).unwrap();
        assert_eq!(r.url, "https://n8n.example.org/webhook/abc");
        assert_eq!(header(&r, "authorization"), Some("Bearer s3cret-token"));
        assert_eq!(
            json(&r),
            serde_json::json!({
                "source": "housewright", "version": 1, "kind": "follow_up",
                "title": "Test the smoke alarms",
                "message": "Hallway. Press the button until it beeps.",
                "at": "2026-11-30T14:00:00Z", "key": "task-1:due:1764511200000"
            })
        );
        let lan = Webhook {
            url: "http://192.168.1.20:1880/hw".into(),
            token: None,
        };
        assert_eq!(lan.check().unwrap(), vec![PLAIN_HTTP_WARNING.to_string()]);
        assert!(header(&lan.request(&m).unwrap(), "authorization").is_none());
        // The address sent to is the checked, parsed one.
        let upper = Webhook {
            url: "HTTP://10.0.0.5/Hook".into(),
            token: None,
        };
        assert_eq!(upper.request(&m).unwrap().url, "http://10.0.0.5/Hook");
        assert!(
            Webhook {
                url: "http://example.org/hook".into(),
                token: None
            }
            .check()
            .is_err()
        );
    }
}
