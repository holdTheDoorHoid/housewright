//! Matrix: `PUT /_matrix/client/v3/rooms/{room}/send/m.room.message/{txn}`
//! with the access token as `Authorization: Bearer`. The transaction id is
//! derived from the message's key, so a retry the homeserver already
//! received is not posted twice.

use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::*;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Matrix {
    /// https://matrix.org, or your own.
    pub homeserver: String,
    pub access_token: String,
    /// The room's internal id: !abc123:example.org (Room settings ›
    /// Advanced).
    pub room_id: String,
}

impl Channel for Matrix {
    fn service(&self) -> Service {
        Service::Matrix
    }

    fn check(&self) -> Result<Vec<String>, String> {
        need(&self.homeserver, "homeserver address")?;
        let c = check_server(&self.homeserver)?;
        plain_token(&self.access_token, "access token", 16, 512)?;
        need(&self.room_id, "room id")?;
        let ok = self.room_id.starts_with('!')
            && self.room_id.len() <= 255
            && self
                .room_id
                .split_once(':')
                .is_some_and(|(a, b)| a.len() > 1 && !b.is_empty())
            && !self.room_id.chars().any(char::is_whitespace);
        if !ok {
            return Err("The room id starts with ! and has a : (for example !abc123:matrix.org). It is under Room settings › Advanced.".into());
        }
        Ok(c.warning.into_iter().collect())
    }

    fn build(&self, m: &Message) -> Request {
        let Ok(base) = check_server(&self.homeserver).map(|c| c.url) else {
            // Checked by `request` first.
            return Request::json(Service::Matrix, "PUT", String::new(), json!({}));
        };
        let txn: String = Sha256::digest(m.key.as_bytes())[..16]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Request::json(
            Service::Matrix,
            "PUT",
            join(
                &base,
                &format!(
                    "/_matrix/client/v3/rooms/{}/send/m.room.message/hw{txn}",
                    segment(&self.room_id)
                ),
            ),
            // No mentions at all, so "@room" in a title pings nobody.
            json!({"msgtype": "m.text", "body": m.text(), "m.mentions": {}}),
        )
        .header("Authorization", format!("Bearer {}", self.access_token))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    #[test]
    fn request_shape() {
        let x = Matrix {
            homeserver: "https://matrix.example.org".into(),
            access_token: "syt_abcdefghijklmnopqrstuvwxyz".into(),
            room_id: "!AbC123:example.org".into(),
        };
        assert!(x.check().unwrap().is_empty());
        let r = x.request(&msg()).unwrap();
        assert_eq!(r.method, "PUT");
        assert!(r.url.starts_with(
            "https://matrix.example.org/_matrix/client/v3/rooms/%21AbC123%3Aexample.org/send/m.room.message/hw"
        ));
        // The same message, the same transaction id (a retry is not doubled).
        assert_eq!(r.url, x.request(&msg()).unwrap().url);
        let mut other = msg();
        other.key = "another".into();
        assert_ne!(r.url, x.request(&other).unwrap().url);
        assert_eq!(
            header(&r, "authorization"),
            Some("Bearer syt_abcdefghijklmnopqrstuvwxyz")
        );
        assert_eq!(json(&r)["msgtype"], "m.text");
        assert_eq!(json(&r)["m.mentions"], serde_json::json!({}));
        let mut bad = x.clone();
        bad.room_id = "#house:example.org".into();
        assert!(bad.check().is_err());
    }
}
