//! ntfy (ntfy.sh or self-hosted): JSON publish to the server's root,
//! `{"topic", "title", "message"}`, with an optional access token as
//! `Authorization: Bearer`. On ntfy.sh the topic name is the only lock,
//! so a short one is warned about.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::*;

pub const PUBLIC: &str = "https://ntfy.sh";

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ntfy {
    /// The server; ntfy.sh when left out.
    #[serde(default = "public")]
    pub server: String,
    pub topic: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

fn public() -> String {
    PUBLIC.into()
}

/// Topics shorter than this on a public server are easy to guess.
pub const GUESSABLE_BELOW: usize = 16;

impl Channel for Ntfy {
    fn service(&self) -> Service {
        Service::Ntfy
    }

    fn check(&self) -> Result<Vec<String>, String> {
        let c = check_server(&self.server)?;
        let mut w: Vec<String> = c.warning.into_iter().collect();
        need(&self.topic, "topic name")?;
        if self.topic.len() > 64
            || !self
                .topic
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err("A topic name is up to 64 letters, digits, - and _ (no spaces).".into());
        }
        if let Some(t) = &self.token {
            plain_token(t, "access token", 8, 256)?;
        }
        let public = c.url.host_str() == Some("ntfy.sh");
        if public && self.token.is_none() && self.topic.len() < GUESSABLE_BELOW {
            w.push(format!(
                "On ntfy.sh anyone who guesses the topic name can read these messages. Use a long, random name ({GUESSABLE_BELOW} characters or more)."
            ));
        }
        Ok(w)
    }

    fn build(&self, m: &Message) -> Request {
        // Checked by `request` first; never a fallback to ntfy.sh, which
        // would carry this person's token there.
        let url = check_server(&self.server)
            .map(|c| join(&c.url, "/"))
            .unwrap_or_default();
        let (title, message) = m.clipped();
        let r = Request::json(
            Service::Ntfy,
            "POST",
            url,
            json!({"topic": self.topic, "title": title, "message": message, "tags": ["house"]}),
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
        let n = Ntfy {
            server: "https://ntfy.example.org/".into(),
            topic: "hw_a8f3k2m9q7x1z5c4".into(),
            token: Some("tk_abcdefghijklmnop".into()),
        };
        assert!(n.check().unwrap().is_empty());
        let r = n.request(&msg()).unwrap();
        assert_eq!(r.method, "POST");
        assert_eq!(r.url, "https://ntfy.example.org/");
        assert_eq!(
            header(&r, "authorization"),
            Some("Bearer tk_abcdefghijklmnop")
        );
        let j = json(&r);
        assert_eq!(j["topic"], "hw_a8f3k2m9q7x1z5c4");
        assert_eq!(j["title"], "Test the smoke alarms");
        assert_eq!(j["message"], "Hallway. Press the button until it beeps.");
    }

    #[test]
    fn public_server_and_guessable_topics() {
        let s = Settings::parse(serde_json::json!({"service": "ntfy", "topic": "house"})).unwrap();
        let Settings::Ntfy(n) = &s else { panic!() };
        assert_eq!(n.server, PUBLIC);
        let w = n.check().unwrap();
        assert!(w[0].contains("guesses"), "{w:?}");
        assert!(header(&n.request(&msg()).unwrap(), "authorization").is_none());
        let bad = Ntfy {
            server: PUBLIC.into(),
            topic: "my topic".into(),
            token: None,
        };
        assert!(bad.check().is_err());
        let lan = Ntfy {
            server: "http://192.168.1.5:8080".into(),
            topic: "house".into(),
            token: None,
        };
        assert_eq!(lan.check().unwrap(), vec![PLAIN_HTTP_WARNING.to_string()]);
        // A bad server is an error, never a fallback to ntfy.sh with the
        // token.
        let bad_server = Ntfy {
            server: "ftp://ntfy.example.org".into(),
            topic: "house".into(),
            token: Some("tk_abcdefghij".into()),
        };
        assert!(bad_server.request(&msg()).is_err());
        let public_http = Ntfy {
            server: "http://ntfy.sh".into(),
            topic: "house".into(),
            token: None,
        };
        assert!(public_http.check().is_err());
    }
}
