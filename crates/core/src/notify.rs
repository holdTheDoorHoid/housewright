//! Reminders to other apps (D-341 to D-352): a channel sends one person's
//! reminders to a push or chat service, from one household device chosen
//! for it (the sender, D-342).
//!
//! The record syncs, so every device can show it, but what makes it work
//! (the token, webhook link, topic or chat) is sealed to the sender
//! (`sealed`, a `housewright_crypto::note::SealedNote` as JSON): every
//! other device, the sync server, an export or a backup holds only
//! ciphertext. `status` is written only by the sender; the app writes
//! everything else, so the two never overwrite each other (fields merge
//! one by one).

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::ids::{MemberId, NotifyChannelId};
use crate::model::Flagged;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NotifyChannel {
    pub id: NotifyChannelId,
    /// Whose reminders it sends (P8: reminders go to a task's owner).
    pub person: MemberId,
    /// `ntfy`, `gotify`, `telegram`, `discord`, `slack`, `matrix`,
    /// `pushover` or `webhook`.
    pub service: String,
    /// The person's own name for it ("Family Discord").
    pub label: String,
    /// "A Housewright job is due" instead of the task (D-345).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_details: bool,
    /// The household device that sends (its id in the roster, hex).
    pub sender: String,
    /// When `sender` was last chosen: a newly chosen sender sends nothing
    /// planned before this (D-342).
    pub sender_since: Timestamp,
    /// The service's settings, sealed to `sender`. Always flagged
    /// sensitive (D-41), though it is ciphertext only the sender opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sealed: Option<Flagged<serde_json::Value>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
    pub created_by: MemberId,
    pub created_at: Timestamp,
    /// "Send a test": asked at this time; the sender answers in `status`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test_asked: Option<Timestamp>,
    /// Written by the sender only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ChannelStatus>,
}
crate::entity!(NotifyChannel, NotifyChannel);

/// What the sender last said. Never a token, address or service answer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelStatus {
    /// The device that wrote it; a status from an earlier sender is not
    /// shown.
    pub device: String,
    /// When something last went (updated at most every 12 hours).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_sent: Option<Timestamp>,
    /// What is wrong, in plain words, while it lasts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_since: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test: Option<TestOutcome>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestOutcome {
    /// The `test_asked` this answers.
    pub asked: Timestamp,
    pub at: Timestamp,
    pub ok: bool,
    pub words: String,
}
