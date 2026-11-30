//! Telegram: a bot's `sendMessage`, as plain text (no Markdown, so a
//! task's title cannot change how a message is shown). Telegram's API puts
//! the bot token in the address itself (`/bot<token>/sendMessage`), so the
//! address is never logged and never shown in a failure.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::*;

pub const API: &str = "https://api.telegram.org";

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Telegram {
    /// From @BotFather: digits, a colon, then about 35 letters.
    pub bot_token: String,
    /// A number (a person or group; groups are negative) or @channelname.
    pub chat_id: String,
    /// Tests only: another API address. Never read from settings.
    #[serde(skip)]
    pub api: Option<String>,
}

impl Telegram {
    fn token_ok(&self) -> bool {
        let Some((id, rest)) = self.bot_token.split_once(':') else {
            return false;
        };
        id.len() >= 3
            && id.bytes().all(|b| b.is_ascii_digit())
            && (30..=64).contains(&rest.len())
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    }

    fn chat_ok(&self) -> bool {
        let c = &self.chat_id;
        if let Some(name) = c.strip_prefix('@') {
            (5..=32).contains(&name.len())
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        } else {
            let digits = c.strip_prefix('-').unwrap_or(c);
            (1..=20).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
        }
    }
}

impl Channel for Telegram {
    fn service(&self) -> Service {
        Service::Telegram
    }

    fn check(&self) -> Result<Vec<String>, String> {
        need(&self.bot_token, "bot token")?;
        if !self.token_ok() {
            return Err("That does not look like a bot token. @BotFather gives one like 123456789:AAE… Copy it again.".into());
        }
        need(&self.chat_id, "chat id")?;
        if !self.chat_ok() {
            return Err(
                "The chat id is a number (groups start with -) or a channel's @name.".into(),
            );
        }
        Ok(vec![])
    }

    fn build(&self, m: &Message) -> Request {
        let api = self.api.as_deref().unwrap_or(API);
        Request::json(
            Service::Telegram,
            "POST",
            format!("{api}/bot{}/sendMessage", self.bot_token),
            json!({"chat_id": self.chat_id, "text": m.text(), "disable_web_page_preview": true}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    const TOKEN: &str = "123456789:AAEabcdefghijklmnopqrstuvwxyz012345";

    #[test]
    fn request_shape() {
        let t = Telegram {
            bot_token: TOKEN.into(),
            chat_id: "-1001234".into(),
            api: None,
        };
        assert!(t.check().unwrap().is_empty());
        let r = t.request(&msg()).unwrap();
        assert_eq!(
            r.url,
            format!("https://api.telegram.org/bot{TOKEN}/sendMessage")
        );
        let j = json(&r);
        assert_eq!(j["chat_id"], "-1001234");
        assert_eq!(
            j["text"],
            "Test the smoke alarms\nHallway. Press the button until it beeps."
        );
        assert!(j.get("parse_mode").is_none());
    }

    #[test]
    fn checks() {
        let t = |tok: &str, chat: &str| Telegram {
            bot_token: tok.into(),
            chat_id: chat.into(),
            api: None,
        };
        assert!(t(TOKEN, "@house_jobs").check().is_ok());
        assert!(t(TOKEN, "12345").check().is_ok());
        assert!(t("12345", "12345").check().is_err());
        assert!(t(TOKEN, "house").check().is_err());
        assert!(t(TOKEN, "@ab").check().is_err());
        // The test-only address is never taken from settings.
        let s = Settings::parse(
            serde_json::json!({"service": "telegram", "bot_token": TOKEN, "chat_id": "1", "api": "https://evil.example"}),
        );
        assert!(s.is_err());
    }
}
