//! What this device remembers about sync, kept in the `sync_state` table
//! of its own database (D-95). Never exported, never synced.
//!
//! Keys at rest (review SH-1): the secret values ([`SECRET_KEYS`]: the
//! device secret, the household key chain and the hosting sign-in) are
//! sealed with XChaCha20-Poly1305 under the device-local key the platform
//! hands the store ([`DeviceKey`]), which never leaves the device and is
//! never in a backup. A copy of the database restored on another phone
//! therefore holds no working identity: [`settle_device_key`] notices,
//! drops the sealed values and the sync settings (the household's data
//! stays), and leaves a plain notice. Builds without a device-local key
//! (the web build, the Home Assistant bridge, the CLI) keep these values
//! base64-encoded as before, protected only by the platform's app-private
//! storage.

use std::collections::BTreeMap;

use housewright_core::store::{DeviceKey, Store};
use housewright_crypto::batch::SealedBatch;
use housewright_crypto::encoding::{b64, unb64};
use housewright_crypto::primitives::{open, seal, transcript};
use housewright_crypto::roster::{DeviceRole, RosterBody, SignedRoster, verify_chain};
use housewright_crypto::{DeviceId, DeviceSecret, KeyChain, SpaceId};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{Result, SyncError};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncConfig {
    pub server: String,
    pub space: SpaceId,
    pub device: DeviceId,
    pub member: String,
    pub role: DeviceRole,
}

/// A sealed batch saved before sending, and the last local op it covers.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Pending {
    pub batch: SealedBatch,
    pub upto: i64,
    /// When this batch re-seals one made under an older epoch (L4): the
    /// original, in case the server already has it.
    #[serde(default)]
    pub replaces: Option<SealedBatch>,
}

/// The newest batch accepted from a device: its number and hash (D-99).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Head {
    pub seq: u64,
    pub hash: String,
}

impl Head {
    pub fn start() -> Self {
        Head {
            seq: 0,
            hash: housewright_crypto::batch::ZERO_HASH.to_string(),
        }
    }
}

/// Something about the household's devices changed (M3): shown on every
/// device until dismissed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notice {
    pub at_ms: u64,
    pub text: String,
}

/// For the interface.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncStatus {
    pub last_sync_ms: Option<u64>,
    pub last_error: Option<String>,
    pub last_error_code: Option<String>,
    /// Server time minus this device's time, when it is more than a minute.
    pub clock_offset_ms: Option<i64>,
    pub clock_ahead: bool,
    pub removed: bool,
    /// Batches refused by the checks (bad signature, unknown device, ...).
    pub rejected_batches: u64,
    /// Operations refused by the clock guard.
    pub refused_future_ops: u64,
    pub recovery_confirmed: bool,
    /// Changes to the household's devices made from other devices.
    #[serde(default)]
    pub notices: Vec<Notice>,
    /// The newest roster version another device's batch named (D-103).
    #[serde(default)]
    pub newest_roster_seen: u64,
    /// The newest claimed version the person said OK to (they keep
    /// sending despite it; D-112).
    #[serde(default)]
    pub roster_acknowledged: u64,
    /// Devices whose roster claims paused sending, until the person acts;
    /// and those the person said OK to, which never pause it again (Q1).
    #[serde(default)]
    pub pausing_signers: Vec<DeviceId>,
    #[serde(default)]
    pub acknowledged_signers: Vec<DeviceId>,
    /// Waiting for an owner's device to give a restored server back the
    /// household's newer keys (D-114).
    #[serde(default)]
    pub waiting_for_repair: bool,
    /// Two devices were shown different histories by the server.
    #[serde(default)]
    pub fork: bool,
    /// Batches too large to fetch, skipped (D-100).
    #[serde(default)]
    pub skipped_too_large: u64,
    /// Local changes too large to send, kept on this device only.
    #[serde(default)]
    pub unsent_too_large: u64,
    /// Devices whose changes have a gap the server cannot fill, by device
    /// name: their later changes wait here until it is filled (D-107).
    #[serde(default)]
    pub missing_from: Vec<String>,
    /// Batches whose roster claim could not be checked (a sign of a
    /// tampering device; never stops anything, D-106).
    #[serde(default)]
    pub bad_claims: u64,
}

pub(crate) struct State {
    pub config: SyncConfig,
    pub secret: DeviceSecret,
    pub chain: KeyChain,
    pub rosters: Vec<SignedRoster>,
    pub bodies: Vec<RosterBody>,
    pub cursor: u64,
    /// Local ops up to here are sealed into saved batches.
    pub push_cursor: i64,
    /// The newest of this device's batches the server acknowledged, and the
    /// local op it covers (D-107). Sealed batches are kept (`sent:<seq>`)
    /// so they can be sent again to a server restored from a backup.
    pub acked_seq: u64,
    pub acked_upto: i64,
    pub next_device_seq: u64,
    pub heads: BTreeMap<DeviceId, Head>,
    /// The hash of this device's own newest sealed batch.
    pub own_head: String,
    pub status: SyncStatus,
}

fn get<T: for<'de> Deserialize<'de>>(store: &Store, key: &str) -> Result<Option<T>> {
    match store.sync_get(key)? {
        Some(v) => serde_json::from_str(&v)
            .map(Some)
            .map_err(|e| SyncError::Invalid(format!("sync state '{key}' is damaged: {e}"))),
        None => Ok(None),
    }
}

fn put<T: Serialize>(v: &T) -> String {
    serde_json::to_string(v).expect("sync state serialises")
}

pub(crate) fn is_set_up(store: &Store) -> Result<bool> {
    Ok(store.sync_get("config")?.is_some())
}

pub(crate) fn load_status(store: &Store) -> Result<SyncStatus> {
    Ok(get(store, "status")?.unwrap_or_default())
}

pub(crate) fn save_status(store: &Store, s: &SyncStatus) -> Result<()> {
    store.sync_set("status", &put(s))?;
    Ok(())
}

// -- secrets at rest (review SH-1) -------------------------------------------

/// Sync-state values that are secrets or capabilities: the device's
/// signing and key-agreement seeds, the household's key chain, the
/// hosting sign-in (a bearer session) and a sign-in still being finished
/// (its poll secret). Everything else in `sync_state` is either public
/// (settings, the signed device list, counters, hashes) or already sealed
/// under the household's keys (saved batches).
pub const SECRET_KEYS: &[&str] = &[
    "device_secret",
    "chain",
    "hosting:session",
    "hosting:pending",
];

/// How a sealed value starts; anything else is the old plain form.
const SEALED: &str = "hwdk1:";
const SEALED_LABEL: &str = "housewright/sync-state/device-key/v1";

/// Left behind when a copy from another device was found (the sync
/// settings themselves are gone): which server it used, for the notice.
const MOVED_KEY: &str = "moved_copy";

pub const KEY_WAITING_WORDS: &str = "Sync is paused on this device until it can open its own secure key storage. This usually clears once the phone has been unlocked. Everything here keeps working.";
pub const MOVED_COPY_WORDS: &str = "This phone's copy came from a backup or another phone. Your home's records are all here. To sync again, add this phone as a new device from a phone that is already syncing.";

/// What [`settle_device_key`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKeyOutcome {
    /// No key, or nothing to change.
    Nothing,
    /// This many plain values from an earlier build were sealed.
    Sealed(usize),
    /// The values were sealed by another device's key: they were removed
    /// and sync is off here.
    MovedCopy,
}

/// The note left when a copy from another device was found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovedCopy {
    pub at_ms: u64,
    /// The server the other device synced with, when it was known.
    pub server: Option<String>,
}

fn ad(name: &str) -> Vec<u8> {
    transcript(SEALED_LABEL, &[name.as_bytes()])
}

fn is_sealed(v: &str) -> bool {
    v.starts_with(SEALED)
}

enum Opened {
    Plain(Zeroizing<String>),
    /// Sealed, and no key now: leave it alone.
    Waiting,
    /// Sealed under another key (or damaged): a copy from elsewhere.
    WrongKey,
}

fn open_value(store: &Store, name: &str, stored: &str) -> Opened {
    let Some(body) = stored.strip_prefix(SEALED) else {
        return Opened::Plain(Zeroizing::new(stored.to_string()));
    };
    let Some(key) = store.device_key().key() else {
        return Opened::Waiting;
    };
    let Ok(data) = unb64(body) else {
        return Opened::WrongKey;
    };
    match open(key, &data, &ad(name)) {
        Ok(p) => {
            let p = Zeroizing::new(p);
            match std::str::from_utf8(&p) {
                Ok(t) => Opened::Plain(Zeroizing::new(t.to_string())),
                Err(_) => Opened::WrongKey,
            }
        }
        Err(_) => Opened::WrongKey,
    }
}

/// The stored form of a secret: sealed when the platform gave a key,
/// plain (as earlier builds kept it) otherwise.
fn seal_value(store: &Store, name: &str, plain: &str) -> Result<String> {
    match store.device_key().key() {
        Some(key) => Ok(format!(
            "{SEALED}{}",
            b64(&seal(key, plain.as_bytes(), &ad(name))?)
        )),
        None => Ok(plain.to_string()),
    }
}

/// Read a secret sync-state value. A sealed value with no key now is
/// `KeyWaiting`; under another device's key, `MovedCopy`. Nothing is
/// changed either way.
pub fn get_secret(store: &Store, name: &str) -> Result<Option<Zeroizing<String>>> {
    let Some(v) = store.sync_get(name)?.map(Zeroizing::new) else {
        return Ok(None);
    };
    match open_value(store, name, &v) {
        Opened::Plain(p) => Ok(Some(p)),
        Opened::Waiting => Err(SyncError::KeyWaiting),
        Opened::WrongKey => Err(SyncError::MovedCopy),
    }
}

/// Write a secret sync-state value (sealed when there is a key).
pub fn put_secret(store: &Store, name: &str, plain: &str) -> Result<()> {
    let v = Zeroizing::new(seal_value(store, name, plain)?);
    store.sync_set(name, &v)?;
    Ok(())
}

/// Sync is set up here, its keys are sealed, and the platform could not
/// give the key this time.
pub(crate) fn waiting_for_key(store: &Store) -> Result<bool> {
    if store.device_key().key().is_some() || !is_set_up(store)? {
        return Ok(false);
    }
    for name in ["device_secret", "chain"] {
        if store.sync_get(name)?.is_some_and(|v| is_sealed(&v)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The note about a copy from another device, until dismissed.
pub fn moved_copy(store: &Store) -> Result<Option<MovedCopy>> {
    get(store, MOVED_KEY)
}

pub(crate) fn dismiss_moved_copy(store: &Store) -> Result<()> {
    store.sync_remove(MOVED_KEY)?;
    Ok(())
}

/// Run once the platform has handed the store its device-local key (and
/// again whenever it hands one over): seal what an earlier build left
/// plain, or, when the sealed values do not open with this key, treat the
/// database as a copy from another device.
///
/// Without a key (`NotUsed`, `NotNow`) nothing is read or changed: only a
/// key that is really there and really does not open the values may lead
/// to removing them (review SH-1, point 5).
pub fn settle_device_key(store: &Store) -> Result<DeviceKeyOutcome> {
    let DeviceKey::Key(_) = store.device_key() else {
        return Ok(DeviceKeyOutcome::Nothing);
    };
    let mut plain: Vec<(&str, Zeroizing<String>)> = Vec::new();
    let mut wrong = false;
    for name in SECRET_KEYS {
        let Some(v) = store.sync_get(name)?.map(Zeroizing::new) else {
            continue;
        };
        match open_value(store, name, &v) {
            Opened::Plain(p) if !is_sealed(&v) => plain.push((name, p)),
            Opened::Plain(_) => {}
            Opened::WrongKey => wrong = true,
            Opened::Waiting => unreachable!("a key is set"),
        }
    }
    if wrong {
        // The household's data stays; this device keeps no identity and
        // no sync settings, so nothing half-works. The note says which
        // server it was, when the settings were readable.
        let server = get::<SyncConfig>(store, "config")
            .ok()
            .flatten()
            .map(|c| c.server);
        let had_sync = store.sync_get("config")?.is_some();
        crate::client::forget_state(store)?;
        if had_sync {
            store.sync_set(
                MOVED_KEY,
                &put(&MovedCopy {
                    at_ms: store.now().as_millisecond().max(0) as u64,
                    server,
                }),
            )?;
        }
        return Ok(DeviceKeyOutcome::MovedCopy);
    }
    if plain.is_empty() {
        return Ok(DeviceKeyOutcome::Nothing);
    }
    // An earlier build's plain values: seal them in one transaction, with
    // the old bytes zeroed in the file (`secure_delete`) and pushed out of
    // the write-ahead log.
    let sealed: Vec<(&str, Zeroizing<String>)> = plain
        .iter()
        .map(|(n, p)| Ok((*n, Zeroizing::new(seal_value(store, n, p)?))))
        .collect::<Result<_>>()?;
    let pairs: Vec<(&str, &str)> = sealed.iter().map(|(n, v)| (*n, v.as_str())).collect();
    store.sync_set_many(&pairs)?;
    store.sync_scrub();
    Ok(DeviceKeyOutcome::Sealed(sealed.len()))
}

impl State {
    pub fn load(store: &Store) -> Result<State> {
        let config: SyncConfig = get(store, "config")?.ok_or(SyncError::NotSetUp)?;
        let secret_b64 = get_secret(store, "device_secret")?.ok_or(SyncError::NotSetUp)?;
        let secret = DeviceSecret::from_bytes(&Zeroizing::new(unb64(&secret_b64)?))?;
        let chain_b64 = get_secret(store, "chain")?.ok_or(SyncError::NotSetUp)?;
        let chain = KeyChain::from_bytes(&Zeroizing::new(unb64(&chain_b64)?))?;
        let rosters: Vec<SignedRoster> = get(store, "rosters")?.ok_or(SyncError::NotSetUp)?;
        // Re-check what we stored: a damaged or edited file is refused.
        let bodies = verify_chain(&rosters)?;
        Ok(State {
            config,
            secret,
            chain,
            rosters,
            bodies,
            cursor: get(store, "cursor")?.unwrap_or(0),
            push_cursor: get(store, "push_cursor")?.unwrap_or(0),
            next_device_seq: get(store, "next_device_seq")?.unwrap_or(1),
            acked_seq: get(store, "acked_seq")?.unwrap_or(0),
            acked_upto: get(store, "acked_upto")?.unwrap_or(0),
            heads: get(store, "heads")?.unwrap_or_default(),
            own_head: get(store, "own_head")?
                .unwrap_or_else(|| housewright_crypto::batch::ZERO_HASH.to_string()),
            status: load_status(store)?,
        })
    }

    pub fn latest(&self) -> &RosterBody {
        self.bodies.last().expect("a verified chain is never empty")
    }

    /// Write everything (one transaction).
    pub fn save(&self, store: &Store) -> Result<()> {
        let secret = Zeroizing::new(seal_value(
            store,
            "device_secret",
            &Zeroizing::new(b64(&self.secret.to_bytes())),
        )?);
        let chain = Zeroizing::new(seal_value(
            store,
            "chain",
            &Zeroizing::new(b64(&self.chain.to_bytes())),
        )?);
        let config = put(&self.config);
        let rosters = put(&self.rosters);
        let cursor = put(&self.cursor);
        let push_cursor = put(&self.push_cursor);
        let next = put(&self.next_device_seq);
        let acked_seq = put(&self.acked_seq);
        let acked_upto = put(&self.acked_upto);
        let heads = put(&self.heads);
        let own_head = put(&self.own_head);
        let status = put(&self.status);
        store.sync_set_many(&[
            ("config", &config),
            ("device_secret", &secret),
            ("chain", &chain),
            ("rosters", &rosters),
            ("cursor", &cursor),
            ("push_cursor", &push_cursor),
            ("next_device_seq", &next),
            ("acked_seq", &acked_seq),
            ("acked_upto", &acked_upto),
            ("heads", &heads),
            ("own_head", &own_head),
            ("status", &status),
        ])?;
        Ok(())
    }
}
