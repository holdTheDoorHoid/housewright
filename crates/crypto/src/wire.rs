//! The sync protocol's JSON bodies, shared by the client and the server so
//! the two cannot drift apart. Paths are listed in `docs/SECURITY.md`.

use serde::{Deserialize, Serialize};

use crate::batch::SealedBatch;
use crate::keys::b64_vec;
use crate::roster::{DeviceRole, SignedRoster};
use crate::wrap::KeyEnvelope;
use crate::{DeviceId, DevicePublic, SpaceId};

/// Error body: `{"error": {"code", "message", "server_time_ms"?}}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub error: ErrorInfo,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorInfo {
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_time_ms: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Health {
    pub ok: bool,
    pub version: String,
    pub time_ms: u64,
    pub registration_open: bool,
    /// Present only on a hosted server (Phase 11): who sells it and what
    /// it costs, for the app's sign-up screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hosting: Option<HostingInfo>,
}

/// `POST /v1/spaces`, signed by the founding device.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CreateSpace {
    pub space: SpaceId,
    pub roster: SignedRoster,
    /// One for the founder, one for the recovery identity.
    pub envelopes: Vec<KeyEnvelope>,
    #[serde(with = "b64_vec")]
    pub anchor: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registration_token: Option<String>,
}

/// `GET /v1/s/{space}/roster?after=N`
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RosterList {
    pub rosters: Vec<SignedRoster>,
}

/// `POST /v1/s/{space}/roster`: a new roster version (add a device,
/// remove devices and rotate, replace the recovery key). Owners only.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UpdateRoster {
    pub roster: SignedRoster,
    /// Envelopes at the new roster's epoch: for every new device, and when
    /// the epoch changes, for every device in the roster.
    pub envelopes: Vec<KeyEnvelope>,
    /// A new anchor (only when the recovery identity changes).
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_b64")]
    pub anchor: Option<Vec<u8>>,
    /// Close this invitation (pairing finished).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invitation: Option<String>,
    /// A version the server lost (it was restored from a backup), sent
    /// again by an owner's device (D-107, D-114).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub restore: bool,
}

/// `GET /v1/s/{space}/keys`: the caller's envelopes, every epoch.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct KeyList {
    pub envelopes: Vec<KeyEnvelope>,
}

/// `POST /v1/s/{space}/ops`
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PushOps {
    pub batches: Vec<SealedBatch>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Accepted {
    pub batch_id: String,
    pub seq: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PushResult {
    pub accepted: Vec<Accepted>,
}

/// One stored batch, as pulled.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pulled {
    pub seq: u64,
    /// When the server received it (its own clock): the clock guard's
    /// reference, the same for every receiver (D-93).
    pub received_ms: u64,
    /// Absent when the stored batch is larger than the server will send
    /// (`oversize`); the client skips it and says so (D-100).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch: Option<SealedBatch>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub oversize: bool,
    /// With `oversize`: whose batch it was, and its number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<crate::DeviceId>,
    #[serde(default)]
    pub device_seq: u64,
}

/// `GET /v1/s/{space}/ops?after=S&limit=L`
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PullOps {
    pub batches: Vec<Pulled>,
    pub more: bool,
    /// The server's newest batch number for the household: a device whose
    /// cursor is past it is talking to a server restored from a backup
    /// (D-107).
    #[serde(default)]
    pub head: u64,
    /// The server's newest roster version.
    #[serde(default)]
    pub roster_version: u64,
}

/// `GET /v1/s/{space}/chain/{device}/{seq}`: one batch of a device, by its
/// own number (to fill a gap in its chain, D-107).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OneBatch {
    pub batch: Pulled,
}

/// `GET /v1/s/{space}/chain/{device}`: the newest number the server holds
/// for a device (to re-send after a restore).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChainHead {
    pub seq: u64,
    /// Numbers below `seq` the server does not hold (it lost them), at
    /// most 1000: the device sends them again (D-107).
    #[serde(default)]
    pub missing: Vec<u64>,
}

/// `POST /v1/s/{space}/blobs/missing`
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BlobNames {
    pub names: Vec<String>,
}

/// `GET /v1/s/{space}/devices`: what the server knows about each device.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeviceSeen {
    pub id: DeviceId,
    pub role: DeviceRole,
    pub added_ms: u64,
    pub last_seen_ms: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeviceList {
    pub devices: Vec<DeviceSeen>,
}

/// `POST /v1/s/{space}/invitations` (owners).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CreateInvitation {
    pub id: String,
    #[serde(with = "b64_vec")]
    pub offer: Vec<u8>,
    pub expires_ms: u64,
}

/// `GET /v1/invitations/{id}` (anyone with the id; rate limited).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InvitationView {
    #[serde(with = "b64_vec")]
    pub offer: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_b64")]
    pub reveal: Option<Vec<u8>>,
    /// open, joined, revealed, accepted, aborted, expired
    pub state: String,
}

/// `POST /v1/invitations/{id}/join`
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct JoinRequest {
    #[serde(with = "b64_vec")]
    pub request: Vec<u8>,
}

/// `POST /v1/invitations/{id}/confirm`: the new device says the numbers
/// match (sealed with the pairing code, D-102).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct JoinConfirm {
    #[serde(with = "b64_vec")]
    pub confirm: Vec<u8>,
}

/// `GET /v1/s/{space}/invitations/{id}` (owners).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InvitationState {
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_b64")]
    pub request: Option<Vec<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_b64")]
    pub confirm: Option<Vec<u8>>,
}

/// `POST /v1/s/{space}/invitations/{id}/reveal` (owners).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reveal {
    #[serde(with = "b64_vec")]
    pub reveal: Vec<u8>,
}

/// `GET /v1/recovery`, signed by the recovery identity.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RecoveryView {
    pub space: SpaceId,
    #[serde(with = "b64_vec")]
    pub anchor: Vec<u8>,
}

/// Inside the sealed offer (never seen by the server).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Offer {
    pub space: SpaceId,
    pub inviter: DevicePublic,
    pub role: DeviceRole,
    /// The member the new device will act as.
    pub member: String,
    pub genesis: String,
    pub roster_version: u64,
    /// `SHA-256` commitment to the inviter's safety-number value (hex).
    pub commit: String,
    pub household_name: String,
    pub expires_ms: u64,
    /// The id of the household record the new device should adopt, so a
    /// second household record planted by a member cannot steer it
    /// (review finding CO-1). Absent in offers from older test builds;
    /// the new device then falls back to choosing by merge order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub household: Option<String>,
}

/// What a sealed batch holds: the author's newest roster version, signed
/// (so devices notice a roster the server is hiding from them), then the
/// operations.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BatchBody {
    /// The author's newest signed roster versions, oldest first (at most
    /// eight; D-106, revised D-112). A receiver believes a newer version
    /// only if these link to its own verified chain.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rosters: Vec<SignedRoster>,
    pub ops: serde_json::Value,
}

/// Inside the sealed join request.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Joiner {
    pub device: DevicePublic,
    pub label: String,
}

pub mod opt_b64 {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(v: &Option<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
        match v {
            Some(b) => s.serialize_str(&crate::encoding::b64(b)),
            None => s.serialize_none(),
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<u8>>, D::Error> {
        let o: Option<String> = Option::deserialize(d)?;
        o.map(|s| crate::encoding::unb64(&s).map_err(serde::de::Error::custom))
            .transpose()
    }
}

// -- report and job links (Phase 12, D-180) ---------------------------------
// Bodies are base64url without padding; ids are 32 lowercase hex.

/// `POST /v1/s/{space}/links`, signed by an owner's or member's device.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CreateLink {
    pub id: String,
    /// `report` or `job` (the server only uses it for limits).
    pub kind: String,
    pub token_hash: String,
    pub expires_ms: u64,
    pub manifest: String,
}

/// `PUT /v1/s/{space}/links/{id}`: a new manifest and expiry.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UpdateLink {
    pub expires_ms: u64,
    pub manifest: String,
}

/// `GET /v1/l/{id}` (with `hw-link-token`): what the link's page opens.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LinkView {
    pub kind: String,
    pub expires_ms: u64,
    pub manifest: String,
}

/// `POST /v1/l/{id}/reports` (with `hw-link-token`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SubmitReport {
    pub report_id: String,
    /// SHA-256 of the sender's report token, to read replies later.
    pub report_token_hash: String,
    pub body: String,
}

/// One submission, as a household device fetches it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InboxItem {
    pub seq: u64,
    pub link_id: String,
    pub report_id: String,
    pub received_ms: u64,
    pub body: String,
}

/// `GET /v1/s/{space}/links/inbox?after=N`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Inbox {
    pub items: Vec<InboxItem>,
    pub more: bool,
}

/// `POST /v1/s/{space}/links/{id}/replies`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PostReply {
    pub report_id: String,
    pub reply_id: String,
    pub body: String,
}

/// One reply, as the sender's page reads it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReplyItem {
    pub reply_id: String,
    pub received_ms: u64,
    pub body: String,
}

/// `GET /v1/l/{id}/reports/{report}` (with both tokens).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReplyList {
    pub replies: Vec<ReplyItem>,
}

// -- Housewright hosting (Phase 11, D-195 to D-220) --------------------------
//
// Account requests carry a session token (`authorization: Bearer ...`);
// household requests are device-signed like sync. Nothing here is
// end-to-end encrypted: it is the part of hosting the operator can read,
// listed in docs/SECURITY.md ("Hosting: what the operator sees").

/// What a hosted server says about itself in `/v1/health`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostingInfo {
    /// The seller of record's name (a placeholder until go-live).
    pub seller: String,
    pub trial_days: u32,
    pub trial_gb: u64,
    pub paid_gb: u64,
    pub block_gb: u64,
    pub read_only_days: u32,
    /// Prices as people read them ("$5 a month").
    pub prices: Vec<PriceInfo>,
    pub caps: Caps,
    /// The web push key (VAPID, base64url), when push is offered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub push_key: Option<String>,
    pub privacy_url: String,
    pub terms_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PriceInfo {
    /// `month`, `year`, `block`, `texts`, `labels`.
    pub id: String,
    pub label: String,
}

/// Monthly allowances included with a plan (D-200).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Caps {
    pub texts: u32,
    pub labels: u32,
    pub trial_texts: u32,
    pub trial_labels: u32,
    /// What one top-up adds.
    pub texts_topup: u32,
    pub labels_topup: u32,
}

/// `POST /v1/account/signin`. The answer is the same whether or not an
/// account exists for the address.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SigninStart {
    pub email: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SigninStarted {
    pub signin: String,
    /// Kept by the app; needed to poll or to type the code.
    pub poll_secret: String,
    /// A number to show on this device; the person types it on the page
    /// the e-mail opens, which proves the sign-in is theirs (D-225).
    pub match_number: String,
    pub expires_ms: u64,
}

/// `POST /v1/account/signin/poll` and, with `code`, `/signin/code`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SigninPoll {
    pub signin: String,
    pub poll_secret: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SigninState {
    /// `waiting`, `done`, `expired`.
    pub state: String,
    /// Given once, when `done`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
}

/// `POST /v1/account/signin/look` and `/signin/cancel`, from the page the
/// e-mail opens.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SigninToken {
    pub token: String,
}

/// The link is still waiting (the number to type is on the device that
/// asked; it is never shown by the server to the e-mail's reader).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SigninLook {
    pub pending: bool,
}

/// `POST /v1/account/signin/confirm`: the token and the number the person
/// typed from their device.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SigninConfirm {
    pub token: String,
    pub match_number: String,
}

/// A household's plan, as every one of its devices may see it
/// (`GET /v1/s/{space}/hosting`) and the payer sees it (`GET /v1/account`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanView {
    /// `none` (account without a household yet), `trial`, `active`,
    /// `past_due`, `read_only`, `deleted`.
    pub state: String,
    /// `month` or `year`, once paid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trial_ends_ms: Option<u64>,
    /// When a paid plan will end because it was cancelled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only_since_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_at_ms: Option<u64>,
    pub used_bytes: u64,
    pub quota_bytes: u64,
    pub blocks: u32,
    pub usage: UsageView,
    /// Extras switched on for the household.
    pub extras: Vec<String>,
}

/// This month's included allowances and what is left.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct UsageView {
    pub month: String,
    pub texts_used: u32,
    pub texts_cap: u32,
    pub texts_topup_left: u32,
    pub labels_used: u32,
    pub labels_cap: u32,
    pub labels_topup_left: u32,
    /// True when a text reminder went by e-mail or push instead this month.
    pub texts_fell_back: bool,
    /// The first day of next month (UTC), when the allowances reset.
    pub resets_ms: u64,
}

/// `GET /v1/account`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AccountView {
    pub email: String,
    pub plan: PlanView,
    /// True when this account's household is set up on a device.
    pub household_ready: bool,
}

/// `POST /v1/account/household`: the one-time claim a device passes as
/// the registration token when it creates the household.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HouseholdClaim {
    pub claim: String,
}

/// `POST /v1/account/checkout` (`plan`: `month`, `year`, `texts`,
/// `labels`) and `/v1/account/blocks` (`blocks`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CheckoutRequest {
    #[serde(default)]
    pub plan: String,
    #[serde(default)]
    pub blocks: Option<u32>,
}

/// An address to open in the browser (checkout, billing portal, download).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OpenUrl {
    pub url: String,
}

/// `POST /v1/account/delete`: the account's e-mail typed again.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeleteAccount {
    pub email: String,
}

/// The version of the extras' disclosure screens (D-214): the app shows
/// them, the server accepts only this version. Bump both together
/// whenever an extra would share more.
pub const EXTRAS_DISCLOSURE_VERSION: u32 = 1;

/// `PUT /v1/s/{space}/extras/{extra}`: switch an extra on, naming the
/// version of the disclosure screen the owner saw.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtraOn {
    pub disclosure: u32,
}

/// `POST /v1/s/{space}/extras/destinations`: where this device's person
/// wants reminders. Exactly the disclosed fields, and nothing else is
/// accepted (`deny_unknown_fields`).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewDestination {
    /// `email`, `sms` or `push`.
    pub channel: String,
    /// The e-mail address or phone number (E.164), for e-mail and texts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// For push: the browser's subscription.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub push: Option<PushSubscription>,
    /// Send the task's title, or only "You have something due".
    pub include_title: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PushSubscription {
    pub endpoint: String,
    /// base64url, as the browser gives them.
    pub p256dh: String,
    pub auth: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DestinationCreated {
    pub id: String,
    /// A code was sent to the address and must be typed back.
    pub needs_code: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerifyDestination {
    pub code: String,
}

/// `GET /v1/s/{space}/extras/destinations`: this device's destinations.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DestinationList {
    pub destinations: Vec<DestinationView>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DestinationView {
    pub id: String,
    pub channel: String,
    /// The address, partly hidden (`j…@example.org`, `+1 •••• 0123`).
    pub shown: String,
    pub include_title: bool,
    pub verified: bool,
}

/// `PUT /v1/s/{space}/extras/destinations/{id}/reminders`: the whole
/// upcoming schedule for one destination, replacing what was there.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReminderSchedule {
    pub reminders: Vec<SharedReminder>,
}

/// One reminder: a due time and, only when the person chose it, a title.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SharedReminder {
    pub due_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// `POST /v1/s/{space}/extras/labels`: one photo.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LabelPhoto {
    /// `image/jpeg`, `image/png` or `image/webp`.
    pub media_type: String,
    /// base64url of the photo.
    pub image: String,
}

/// What the AI read: a draft the person confirms, never stored.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelDraft {
    #[serde(default)]
    pub brand: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub serial: Option<String>,
    /// What kind of thing it looks like ("water heater").
    #[serde(default)]
    pub kind: Option<String>,
    /// A date of manufacture, if printed (as written).
    #[serde(default)]
    pub manufactured: Option<String>,
    /// Anything else useful on the label (filter size, voltage), short.
    #[serde(default)]
    pub notes: Option<String>,
    /// `high`, `medium` or `low`.
    #[serde(default)]
    pub confidence: Option<String>,
}

/// `GET /v1/s/{space}/archive` ticket: a one-time address to download
/// the household's encrypted copy.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArchiveTicket {
    pub url: String,
    pub expires_ms: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DeviceSecret;

    #[test]
    fn an_offer_without_the_household_id_still_reads() {
        let offer = Offer {
            space: SpaceId::random().unwrap(),
            inviter: DeviceSecret::generate().unwrap().public(),
            role: DeviceRole::Member,
            member: "m".into(),
            genesis: "ab".repeat(32),
            roster_version: 3,
            commit: "cd".repeat(32),
            household_name: "Home".into(),
            expires_ms: 1,
            household: Some("h1".into()),
        };
        let mut v = serde_json::to_value(&offer).unwrap();
        assert_eq!(v["household"], "h1");
        v.as_object_mut().unwrap().remove("household");
        let old: Offer = serde_json::from_value(v).unwrap();
        assert_eq!(old.household, None);
        assert_eq!(old.household_name, "Home");
    }
}
