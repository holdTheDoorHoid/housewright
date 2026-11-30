//! Pushover: `POST /1/messages.json` with the app token and user key in
//! the body (never the address).

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::*;

pub const API: &str = "https://api.pushover.net";

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pushover {
    /// Your user key (top of the Pushover dashboard).
    pub user_key: String,
    /// An application's API token (Your Applications › Create).
    pub app_token: String,
    /// Tests only: another API address. Never read from settings.
    #[serde(skip)]
    pub api: Option<String>,
}

fn key_ok(k: &str) -> bool {
    k.len() == 30 && k.bytes().all(|b| b.is_ascii_alphanumeric())
}

impl Channel for Pushover {
    fn service(&self) -> Service {
        Service::Pushover
    }

    fn check(&self) -> Result<Vec<String>, String> {
        need(&self.user_key, "user key")?;
        if !key_ok(&self.user_key) {
            return Err("A Pushover user key is 30 letters and digits.".into());
        }
        need(&self.app_token, "app token")?;
        if !key_ok(&self.app_token) {
            return Err("A Pushover app token is 30 letters and digits.".into());
        }
        Ok(vec![])
    }

    fn build(&self, m: &Message) -> Request {
        let (title, message) = m.clipped();
        let message = if message.is_empty() {
            title.clone()
        } else {
            message
        };
        Request::json(
            Service::Pushover,
            "POST",
            format!("{}/1/messages.json", self.api.as_deref().unwrap_or(API)),
            json!({"token": self.app_token, "user": self.user_key, "title": title, "message": message}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    #[test]
    fn request_shape() {
        let p = Pushover {
            user_key: "u".repeat(30),
            app_token: "a".repeat(30),
            api: None,
        };
        assert!(p.check().is_ok());
        let r = p.request(&msg()).unwrap();
        assert_eq!(r.url, "https://api.pushover.net/1/messages.json");
        let j = json(&r);
        assert_eq!(j["user"], "u".repeat(30));
        assert_eq!(j["token"], "a".repeat(30));
        assert_eq!(j["title"], "Test the smoke alarms");
        let short = Pushover {
            user_key: "x".into(),
            app_token: "a".repeat(30),
            api: None,
        };
        assert!(short.check().is_err());
    }
}
