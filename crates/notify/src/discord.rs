//! Discord: a channel webhook (Server Settings › Integrations ›
//! Webhooks). Plain content with every mention switched off, so a task
//! called "@everyone" pings nobody.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::*;

const HOSTS: [&str; 4] = [
    "discord.com",
    "discordapp.com",
    "ptb.discord.com",
    "canary.discord.com",
];

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Discord {
    /// https://discord.com/api/webhooks/<id>/<token>
    pub webhook_url: String,
}

impl Channel for Discord {
    fn service(&self) -> Service {
        Service::Discord
    }

    fn check(&self) -> Result<Vec<String>, String> {
        need(&self.webhook_url, "webhook link")?;
        let c = check_url(&self.webhook_url, false)?;
        let host_ok = c.url.host_str().is_some_and(|h| HOSTS.contains(&h));
        if !host_ok || !c.url.path().starts_with("/api/webhooks/") {
            return Err("That is not a Discord webhook link. It starts with https://discord.com/api/webhooks/".into());
        }
        Ok(vec![])
    }

    fn build(&self, m: &Message) -> Request {
        Request::json(
            Service::Discord,
            "POST",
            // The parsed form (scheme and host lower-cased), the one checked.
            check_url(&self.webhook_url, false)
                .map(|c| c.url.to_string())
                .unwrap_or_default(),
            json!({
                "username": "Housewright",
                "content": m.text(),
                "allowed_mentions": {"parse": []},
            }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    #[test]
    fn request_shape() {
        let d = Discord {
            webhook_url: "https://discord.com/api/webhooks/123/abcDEF".into(),
        };
        assert!(d.check().is_ok());
        let mut m = msg();
        m.title = "@everyone clean the gutters".into();
        let r = d.request(&m).unwrap();
        assert_eq!(r.url, "https://discord.com/api/webhooks/123/abcDEF");
        let j = json(&r);
        assert_eq!(j["allowed_mentions"]["parse"], serde_json::json!([]));
        assert!(
            j["content"]
                .as_str()
                .unwrap()
                .starts_with("@everyone clean")
        );
        assert_eq!(j["username"], "Housewright");
        for bad in [
            "https://evil.example/api/webhooks/1/2",
            "http://discord.com/api/webhooks/1/2",
            "https://discord.com/channels/1",
        ] {
            assert!(
                Discord {
                    webhook_url: bad.into()
                }
                .check()
                .is_err(),
                "{bad}"
            );
        }
    }
}
