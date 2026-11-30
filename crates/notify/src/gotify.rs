//! Gotify (self-hosted): `POST /message` with the app token in the
//! `X-Gotify-Key` header (not `?token=`, which servers log).

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::*;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gotify {
    pub server: String,
    /// An application token (Apps › Create application).
    pub token: String,
}

impl Channel for Gotify {
    fn service(&self) -> Service {
        Service::Gotify
    }

    fn check(&self) -> Result<Vec<String>, String> {
        need(&self.server, "server address")?;
        let c = check_server(&self.server)?;
        plain_token(&self.token, "app token", 8, 128)?;
        Ok(c.warning.into_iter().collect())
    }

    fn build(&self, m: &Message) -> Request {
        let base = check_server(&self.server)
            .map(|c| join(&c.url, "/message"))
            .unwrap_or_default();
        let (title, message) = m.clipped();
        Request::json(
            Service::Gotify,
            "POST",
            base,
            json!({"title": title, "message": message, "priority": 5}),
        )
        .header("X-Gotify-Key", self.token.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    #[test]
    fn request_shape() {
        let g = Gotify {
            server: "https://push.example.org/gotify/".into(),
            token: "AbCdEf123456".into(),
        };
        assert!(g.check().unwrap().is_empty());
        let r = g.request(&msg()).unwrap();
        assert_eq!(r.url, "https://push.example.org/gotify/message");
        assert_eq!(header(&r, "x-gotify-key"), Some("AbCdEf123456"));
        assert!(!r.url.contains("AbCdEf"));
        assert_eq!(json(&r)["priority"], 5);
        assert_eq!(json(&r)["title"], "Test the smoke alarms");
        assert!(
            Gotify {
                server: "".into(),
                token: "AbCdEf123456".into()
            }
            .check()
            .is_err()
        );
        assert!(
            Gotify {
                server: "https://x.org".into(),
                token: "a b".into()
            }
            .check()
            .is_err()
        );
    }
}
