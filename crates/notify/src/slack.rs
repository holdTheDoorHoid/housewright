//! Slack: an incoming webhook (api.slack.com/apps › Incoming Webhooks).
//! `&`, `<` and `>` are escaped as Slack asks, so a title cannot make a
//! link or an @channel mention.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::*;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slack {
    /// https://hooks.slack.com/services/T…/B…/…
    pub webhook_url: String,
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

impl Channel for Slack {
    fn service(&self) -> Service {
        Service::Slack
    }

    fn check(&self) -> Result<Vec<String>, String> {
        need(&self.webhook_url, "webhook link")?;
        let c = check_url(&self.webhook_url, false)?;
        let path = c.url.path();
        if c.url.host_str() != Some("hooks.slack.com")
            || !(path.starts_with("/services/")
                || path.starts_with("/triggers/")
                || path.starts_with("/workflows/"))
        {
            return Err(
                "That is not a Slack webhook link. It starts with https://hooks.slack.com/".into(),
            );
        }
        Ok(vec![])
    }

    fn build(&self, m: &Message) -> Request {
        Request::json(
            Service::Slack,
            "POST",
            // The parsed form (scheme and host lower-cased), the one checked.
            check_url(&self.webhook_url, false)
                .map(|c| c.url.to_string())
                .unwrap_or_default(),
            json!({"text": escape(&m.text())}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    #[test]
    fn request_shape() {
        let s = Slack {
            webhook_url: "https://hooks.slack.com/services/T0/B0/xyz".into(),
        };
        assert!(s.check().is_ok());
        let mut m = msg();
        m.title = "<!channel> R&D".into();
        let j = json(&s.request(&m).unwrap());
        assert!(
            j["text"]
                .as_str()
                .unwrap()
                .starts_with("&lt;!channel&gt; R&amp;D")
        );
        assert!(
            Slack {
                webhook_url: "https://hooks.example.com/services/x".into()
            }
            .check()
            .is_err()
        );
    }
}
