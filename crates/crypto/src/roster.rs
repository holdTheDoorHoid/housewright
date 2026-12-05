//! The roster: the signed list of devices in a household (D-92).
//!
//! The server must not decide who is in the household: if it could, it
//! could slip its own key in and be sent the household key at the next
//! rotation. So the device list is a hash chain of signed versions:
//!
//! * Version 1 (genesis) is signed by the founding owner device and lists
//!   it and the recovery identity, at epoch 0.
//! * Version n+1 names the hash of version n, and must be signed by a
//!   device that version n lists as an owner (or the recovery identity).
//! * Entries never change once added, except that an owner may mark a
//!   member's device as the household's Home Assistant bridge, or take the
//!   mark away ([`RosterEntry::bridge`], [`bridge_marks`]; D-364, D-365).
//!   A removed device moves to
//!   `removed`, with the highest batch number its remover had seen from
//!   it; removing anyone forces a new epoch.
//! * Every client checks every step ([`verify_next`]); the server checks
//!   too, but nobody relies on it.
//!
//! A new device trusts the chain because the version that adds it is
//! signed by the device it paired with (whose key arrived inside the
//! pairing exchange), and the offer named the genesis hash. A restoring
//! device trusts it because the anchor sealed with the recovery key names
//! the genesis hash ([`crate::recovery`]).
//!
//! Device names are household data, so each entry's label is encrypted
//! under the label key of the epoch in which the device was added.
//! Everything else in the roster (ids, public keys, member ids, roles) is
//! visible to the server; it needs most of it anyway.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::encoding::{hex, is_hex};
use crate::keys::{Purpose, b64_64, b64_vec};
use crate::primitives::{open, seal, sha256, transcript};
use crate::{CryptoError, DeviceId, DevicePublic, DeviceSecret, KeyChain, Result, SpaceId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceRole {
    Owner,
    Member,
    Limited,
    /// The identity derived from the printed recovery key.
    Recovery,
}

impl DeviceRole {
    /// May add and remove devices and rotate keys.
    pub fn can_manage(self) -> bool {
        matches!(self, DeviceRole::Owner | DeviceRole::Recovery)
    }
    pub fn as_str(self) -> &'static str {
        match self {
            DeviceRole::Owner => "owner",
            DeviceRole::Member => "member",
            DeviceRole::Limited => "limited",
            DeviceRole::Recovery => "recovery",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "owner" => DeviceRole::Owner,
            "member" => DeviceRole::Member,
            "limited" => DeviceRole::Limited,
            "recovery" => DeviceRole::Recovery,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterEntry {
    pub device: DevicePublic,
    /// The household member (a member id in the data) this device acts as.
    pub member: String,
    pub role: DeviceRole,
    pub added_in: u64,
    /// The device's name, sealed (see [`seal_label`]).
    #[serde(with = "b64_vec")]
    pub label: Vec<u8>,
    /// An owner says this device is the household's Home Assistant bridge
    /// (D-364): set when an owner pairs one, or later by an owner's device
    /// for one paired before; an owner may take it away again (D-365).
    /// Only a member's device can be one. Left out when false, so older
    /// devices and servers read the roster as before. What a version's
    /// marks mean depends on [`RosterBody::bridge_marks`]; read them with
    /// [`bridge_marks`]. The mark is not part of an entry's identity when
    /// versions are compared (an older device drops it).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bridge: bool,
}

impl RosterEntry {
    /// The same entry, the bridge mark aside (an older device drops it).
    pub fn same_as(&self, other: &RosterEntry) -> bool {
        self.device == other.device
            && self.member == other.member
            && self.role == other.role
            && self.added_in == other.added_in
            && self.label == other.label
    }
}

impl RemovedEntry {
    fn same_as(&self, other: &RemovedEntry) -> bool {
        self.entry.same_as(&other.entry)
            && self.removed_in == other.removed_in
            && self.last_seq == other.last_seq
            && self.last_hash == other.last_hash
    }
}

/// Which devices of a verified chain are the household's Home Assistant
/// bridge (D-364, D-365), read version by version. A version with
/// [`RosterBody::bridge_marks`] (written by a device that knows marks can
/// be taken away) states every mark: the bridges are exactly the devices
/// it marks. A version without it (an older device's) can only add a mark
/// for a device no earlier version marked: a device that knows only D-364
/// copies the marks it was given and adds one only for such a device; a
/// device older still drops them all. So an older device can neither drop
/// a mark nor bring back one an owner took away. Every version is signed by an owner (or the
/// recovery identity): the marks are the owners' word, never a member's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BridgeMarks {
    /// Marked now (and still in the household).
    pub current: std::collections::BTreeSet<DeviceId>,
    /// Marked in any version.
    pub ever: std::collections::BTreeSet<DeviceId>,
}

impl BridgeMarks {
    pub fn is_bridge(&self, id: DeviceId) -> bool {
        self.current.contains(&id)
    }
    /// Marked once, and an owner took the mark away since.
    pub fn revoked(&self, id: DeviceId) -> bool {
        self.ever.contains(&id) && !self.current.contains(&id)
    }
}

pub fn bridge_marks(bodies: &[RosterBody]) -> BridgeMarks {
    let mut m = BridgeMarks::default();
    for b in bodies {
        let marked: std::collections::BTreeSet<DeviceId> = b
            .devices
            .iter()
            .filter(|e| e.bridge && e.role == DeviceRole::Member)
            .map(|e| e.device.id)
            .collect();
        if b.bridge_marks {
            m.current = marked.clone();
        } else {
            // An older device's version adds only a device never marked
            // before: it cannot bring back a mark an owner took away.
            m.current
                .extend(marked.iter().filter(|id| !m.ever.contains(id)).copied());
        }
        m.ever.extend(marked);
    }
    if let Some(last) = bodies.last() {
        m.current.retain(|id| last.find(*id).is_some());
    }
    m
}

/// Whether `id` is the household's bridge now ([`bridge_marks`]).
pub fn bridge_in_chain(bodies: &[RosterBody], id: DeviceId) -> bool {
    bridge_marks(bodies).is_bridge(id)
}

/// Make `next` (a successor of the last of `bodies`) state every mark
/// (D-365): devices already in the household keep the marks they have
/// now, whatever the previous version (perhaps an older device's) says;
/// devices added in `next` keep what the caller set. Call before changing
/// a mark on purpose, and before signing any version.
pub fn state_marks(bodies: &[RosterBody], next: &mut RosterBody) {
    let marks = bridge_marks(bodies);
    let before = bodies.last();
    for e in next.devices.iter_mut() {
        if before.is_some_and(|b| b.find(e.device.id).is_some()) {
            e.bridge = marks.is_bridge(e.device.id);
        }
    }
    next.bridge_marks = true;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovedEntry {
    pub entry: RosterEntry,
    pub removed_in: u64,
    /// Batches from this device numbered above this are refused by everyone.
    pub last_seq: u64,
    /// The hash of its batch number `last_seq` (64 zeros if none): the end
    /// of its batch chain. Only batches on the chain that ends here are
    /// accepted from it, so it cannot write anything new (D-99).
    pub last_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterBody {
    pub v: u8,
    pub space: SpaceId,
    pub version: u64,
    pub epoch: u32,
    /// Hash of the previous signed version (hex); 64 zeros for genesis.
    pub prev: String,
    /// Hash of the genesis version (hex); empty in genesis itself.
    pub genesis: String,
    /// Sorted by device id.
    pub devices: Vec<RosterEntry>,
    pub removed: Vec<RemovedEntry>,
    pub made_ms: u64,
    /// Genesis only (D-110): how many of the founding device's first
    /// batches carry the household's history from before sync, and the
    /// hash of the last of them. Only those batches may hold operations in
    /// other members' names.
    #[serde(default)]
    pub history_batches: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub history_head: String,
    /// This version states every bridge mark, so a mark missing here was
    /// taken away (D-365). Written by every device that knows it; left out
    /// when false, and unknown to older devices, whose versions can then
    /// only add marks ([`bridge_marks`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bridge_marks: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedRoster {
    /// The exact JSON bytes that were signed.
    #[serde(with = "b64_vec")]
    pub body: Vec<u8>,
    pub signer: DeviceId,
    #[serde(with = "b64_64")]
    pub sig: [u8; 64],
    /// A second signature by the recovery identity of the previous
    /// version, needed to remove an owner's device or replace the recovery
    /// key (D-101): the person must type the recovery key.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_sig")]
    pub cosig: Option<[u8; 64]>,
}

mod opt_sig {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(v: &Option<[u8; 64]>, s: S) -> Result<S::Ok, S::Error> {
        match v {
            Some(b) => s.serialize_str(&crate::encoding::b64(b)),
            None => s.serialize_none(),
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<[u8; 64]>, D::Error> {
        let o: Option<String> = Option::deserialize(d)?;
        o.map(|s| crate::encoding::unb64_array(&s).map_err(serde::de::Error::custom))
            .transpose()
    }
}

const ZERO_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

fn bad(msg: &str) -> CryptoError {
    CryptoError::Rejected(format!("roster: {msg}"))
}

impl SignedRoster {
    pub fn sign(body: &RosterBody, signer: &DeviceSecret) -> Result<Self> {
        let bytes = serde_json::to_vec(body).map_err(|e| CryptoError::Malformed(e.to_string()))?;
        let sig = signer.sign(&transcript("housewright/v1/roster-sig", &[&bytes]));
        Ok(Self {
            body: bytes,
            signer: signer.id(),
            sig,
            cosig: None,
        })
    }

    /// Add the recovery identity's second signature (D-101).
    pub fn cosign(&mut self, recovery: &DeviceSecret) {
        self.cosig = Some(recovery.sign(&transcript("housewright/v1/roster-cosig", &[&self.body])));
    }

    pub fn parse(&self) -> Result<RosterBody> {
        serde_json::from_slice(&self.body).map_err(|e| CryptoError::Malformed(e.to_string()))
    }

    /// `SHA-256(transcript("housewright/v1/roster-hash", body, signer, sig, cosig or empty))`, hex.
    pub fn hash(&self) -> String {
        let cosig: &[u8] = match &self.cosig {
            Some(c) => c,
            None => &[],
        };
        hex(&sha256(&transcript(
            "housewright/v1/roster-hash",
            &[&self.body, &self.signer.0, &self.sig, cosig],
        )))
    }

    /// Check the main signature against a given device's key.
    pub fn check_sig(&self, signer: &DevicePublic) -> Result<()> {
        signer.verify(
            &transcript("housewright/v1/roster-sig", &[&self.body]),
            &self.sig,
        )
    }
}

impl RosterBody {
    pub fn find(&self, id: DeviceId) -> Option<&RosterEntry> {
        self.devices.iter().find(|e| e.device.id == id)
    }

    pub fn find_removed(&self, id: DeviceId) -> Option<&RemovedEntry> {
        self.removed.iter().find(|e| e.entry.device.id == id)
    }

    pub fn recovery(&self) -> Option<&RosterEntry> {
        self.devices.iter().find(|e| e.role == DeviceRole::Recovery)
    }

    /// A copy for the next version: same everything, version + 1, linked.
    pub fn successor(&self, signed: &SignedRoster, made_ms: u64) -> RosterBody {
        let mut n = self.clone();
        n.version += 1;
        n.history_batches = 0;
        n.history_head = String::new();
        n.prev = signed.hash();
        if self.version == 1 {
            n.genesis = signed.hash();
        }
        n.made_ms = made_ms;
        n
    }

    pub fn sort(&mut self) {
        self.devices.sort_by_key(|e| e.device.id);
        self.removed.sort_by_key(|e| e.entry.device.id);
    }
}

fn check_devices(b: &RosterBody) -> Result<()> {
    if b.v != 1 {
        return Err(bad("unknown format"));
    }
    let mut last: Option<DeviceId> = None;
    for e in &b.devices {
        e.device.check()?;
        if last.is_some_and(|l| l >= e.device.id) {
            return Err(bad("devices not sorted or repeated"));
        }
        last = Some(e.device.id);
        if e.bridge && e.role != DeviceRole::Member {
            return Err(bad("only a member's device can be a bridge"));
        }
    }
    // Removed devices are sorted too, with no device twice: a second,
    // different record for the same device would make every later version
    // impossible to check, and freeze the household.
    let mut last: Option<DeviceId> = None;
    for r in &b.removed {
        if last.is_some_and(|l| l >= r.entry.device.id) {
            return Err(bad("removed devices not sorted or repeated"));
        }
        last = Some(r.entry.device.id);
    }
    if b.devices
        .iter()
        .filter(|e| e.role == DeviceRole::Recovery)
        .count()
        != 1
    {
        return Err(bad("needs exactly one recovery identity"));
    }
    if !b.devices.iter().any(|e| e.role == DeviceRole::Owner) {
        return Err(bad("needs at least one owner device"));
    }
    if b.removed
        .iter()
        .any(|r| b.find(r.entry.device.id).is_some())
    {
        return Err(bad("a device is both listed and removed"));
    }
    Ok(())
}

/// Check the first version.
pub fn verify_genesis(s: &SignedRoster) -> Result<RosterBody> {
    let b = s.parse()?;
    if b.version != 1
        || b.epoch != 0
        || b.prev != ZERO_HASH
        || !b.genesis.is_empty()
        || (b.history_batches == 0) != b.history_head.is_empty()
        || (!b.history_head.is_empty() && !is_hex(&b.history_head, 32))
    {
        return Err(bad("not a valid first version"));
    }
    if !b.removed.is_empty() || b.devices.iter().any(|e| e.added_in != 1) {
        return Err(bad("not a valid first version"));
    }
    check_devices(&b)?;
    // Nothing in a first version needs the recovery key's confirmation;
    // a second signature here could only change the version's hash.
    if s.cosig.is_some() {
        return Err(bad("unexpected second signature"));
    }
    let signer = b
        .find(s.signer)
        .filter(|e| e.role == DeviceRole::Owner)
        .ok_or_else(|| bad("first version not signed by its owner"))?;
    s.check_sig(&signer.device)?;
    Ok(b)
}

/// Check that `next` is a valid successor of `prev`.
pub fn verify_next(
    prev_signed: &SignedRoster,
    prev: &RosterBody,
    next: &SignedRoster,
) -> Result<RosterBody> {
    let n = next.parse()?;
    if n.space != prev.space
        || n.version != prev.version + 1
        || n.history_batches != 0
        || !n.history_head.is_empty()
    {
        return Err(bad("out of sequence"));
    }
    if n.prev != prev_signed.hash() {
        return Err(bad("does not follow the previous version"));
    }
    let genesis = if prev.version == 1 {
        prev_signed.hash()
    } else {
        prev.genesis.clone()
    };
    if n.genesis != genesis {
        return Err(bad("wrong household history"));
    }
    let signer = prev
        .find(next.signer)
        .filter(|e| e.role.can_manage())
        .ok_or_else(|| bad("not signed by an owner"))?;
    next.check_sig(&signer.device)?;
    check_devices(&n)?;
    if n.removed.iter().any(|r| !is_hex(&r.last_hash, 32)) {
        return Err(bad("bad removal record"));
    }

    let old: BTreeMap<DeviceId, &RemovedEntry> = prev
        .removed
        .iter()
        .map(|r| (r.entry.device.id, r))
        .collect();
    for r in &prev.removed {
        if !n
            .find_removed(r.entry.device.id)
            .is_some_and(|x| x.same_as(r))
        {
            return Err(bad("a removal was undone or changed"));
        }
    }
    let mut newly_removed = 0;
    for r in &n.removed {
        if old.contains_key(&r.entry.device.id) {
            continue;
        }
        if !prev
            .find(r.entry.device.id)
            .is_some_and(|e| e.same_as(&r.entry))
            || r.removed_in != n.version
        {
            return Err(bad("removed a device that was not there"));
        }
        newly_removed += 1;
    }
    // Every earlier removal is still there unchanged, so the list must be
    // exactly the old one plus the devices removed now.
    if old.len() != prev.removed.len() || n.removed.len() != prev.removed.len() + newly_removed {
        return Err(bad("a removal was repeated"));
    }
    for e in &prev.devices {
        let kept = n.find(e.device.id);
        let gone = n.find_removed(e.device.id).is_some();
        match (kept, gone) {
            // The bridge mark may be added by an owner (D-364), or dropped
            // by an older device that does not know it.
            (Some(k), false) if k.same_as(e) => {}
            (None, true) => {}
            _ => return Err(bad("an existing device was changed")),
        }
    }
    for e in &n.devices {
        if prev.find(e.device.id).is_none()
            && (e.added_in != n.version || old.contains_key(&e.device.id))
        {
            return Err(bad("bad new device"));
        }
    }
    // D-101: the recovery identity may only add devices; removing an
    // owner's device or the recovery identity needs the recovery key's
    // second signature.
    let removed_now: Vec<&RemovedEntry> = n
        .removed
        .iter()
        .filter(|r| !old.contains_key(&r.entry.device.id))
        .collect();
    if signer.role == DeviceRole::Recovery
        && (!removed_now.is_empty()
            || n.recovery().map(|r| r.device.id) != prev.recovery().map(|r| r.device.id))
    {
        return Err(bad("the recovery key can only add a device"));
    }
    if removed_now
        .iter()
        .any(|r| matches!(r.entry.role, DeviceRole::Owner | DeviceRole::Recovery))
    {
        let rec = prev.recovery().ok_or_else(|| bad("no recovery identity"))?;
        let cosig = next
            .cosig
            .ok_or_else(|| bad("removing an owner's device needs the recovery key"))?;
        rec.device
            .verify(
                &transcript("housewright/v1/roster-cosig", &[&next.body]),
                &cosig,
            )
            .map_err(|_| bad("the recovery key's confirmation did not verify"))?;
    } else if next.cosig.is_some() {
        // A second signature is part of the version's hash, so one that no
        // rule asked for would let anyone (a server, say) make a second
        // copy of an honest version with a different hash.
        return Err(bad("unexpected second signature"));
    }
    let epoch_ok = if newly_removed > 0 {
        n.epoch == prev.epoch + 1
    } else {
        n.epoch == prev.epoch || n.epoch == prev.epoch + 1
    };
    if !epoch_ok {
        return Err(bad("removing a device must start a new epoch"));
    }
    Ok(n)
}

/// Check a whole chain from genesis; returns every body.
pub fn verify_chain(chain: &[SignedRoster]) -> Result<Vec<RosterBody>> {
    let first = chain.first().ok_or_else(|| bad("empty"))?;
    let mut bodies = vec![verify_genesis(first)?];
    for w in chain.windows(2) {
        let prev = bodies.last().expect("non-empty");
        let next = verify_next(&w[0], prev, &w[1])?;
        bodies.push(next);
    }
    Ok(bodies)
}

/// A device name sealed for the roster: `u32be(epoch) || nonce || ct`.
pub fn seal_label(
    chain: &KeyChain,
    space: SpaceId,
    device: DeviceId,
    name: &str,
) -> Result<Vec<u8>> {
    let epoch = chain.current_epoch();
    let key = chain.key(space, epoch, Purpose::Labels)?;
    let mut out = epoch.to_be_bytes().to_vec();
    out.extend(seal(
        &key,
        name.as_bytes(),
        &transcript("housewright/v1/label", &[&device.0]),
    )?);
    Ok(out)
}

pub fn open_label(
    chain: &KeyChain,
    space: SpaceId,
    device: DeviceId,
    label: &[u8],
) -> Result<String> {
    if label.len() < 4 {
        return Err(CryptoError::Decrypt);
    }
    let epoch = u32::from_be_bytes(label[..4].try_into().expect("4 bytes"));
    let key = chain.key(space, epoch, Purpose::Labels)?;
    let pt = open(
        &key,
        &label[4..],
        &transcript("housewright/v1/label", &[&device.0]),
    )?;
    String::from_utf8(pt).map_err(|_| CryptoError::Malformed("label is not text".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn entry(d: &DeviceSecret, role: DeviceRole, v: u64) -> RosterEntry {
        RosterEntry {
            device: d.public(),
            member: "m1".into(),
            role,
            added_in: v,
            label: vec![0; 4],
            bridge: false,
        }
    }

    fn genesis(
        owner: &DeviceSecret,
        rec: &DeviceSecret,
        space: SpaceId,
    ) -> (SignedRoster, RosterBody) {
        let mut b = RosterBody {
            v: 1,
            space,
            version: 1,
            epoch: 0,
            prev: ZERO_HASH.into(),
            genesis: String::new(),
            devices: vec![
                entry(owner, DeviceRole::Owner, 1),
                entry(rec, DeviceRole::Recovery, 1),
            ],
            removed: vec![],
            made_ms: 1,
            history_batches: 0,
            history_head: String::new(),
            bridge_marks: false,
        };
        b.sort();
        let s = SignedRoster::sign(&b, owner).unwrap();
        (s, b)
    }

    #[test]
    fn chain_add_and_remove() {
        let owner = DeviceSecret::generate().unwrap();
        let rec = DeviceSecret::generate().unwrap();
        let phone = DeviceSecret::generate().unwrap();
        let space = SpaceId::random().unwrap();
        let (g, gb) = genesis(&owner, &rec, space);
        assert_eq!(verify_genesis(&g).unwrap(), gb);

        // Add a member's phone.
        let mut b2 = gb.successor(&g, 2);
        b2.devices.push(entry(&phone, DeviceRole::Member, 2));
        b2.sort();
        let s2 = SignedRoster::sign(&b2, &owner).unwrap();
        verify_next(&g, &gb, &s2).unwrap();
        // The member cannot sign the next version.
        let mut b3 = b2.successor(&s2, 3);
        let e = b3
            .devices
            .iter()
            .position(|e| e.device.id == phone.id())
            .unwrap();
        let removed = b3.devices.remove(e);
        b3.removed.push(RemovedEntry {
            entry: removed,
            removed_in: 3,
            last_seq: 7,
            last_hash: ZERO_HASH.into(),
        });
        b3.epoch = 1;
        let by_member = SignedRoster::sign(&b3, &phone).unwrap();
        assert!(verify_next(&s2, &b2, &by_member).is_err());
        let s3 = SignedRoster::sign(&b3, &owner).unwrap();
        verify_next(&s2, &b2, &s3).unwrap();
        // Removal without a new epoch is refused.
        let mut b3x = b3.clone();
        b3x.epoch = 0;
        let s3x = SignedRoster::sign(&b3x, &owner).unwrap();
        assert!(verify_next(&s2, &b2, &s3x).is_err());
        let bodies = verify_chain(&[g.clone(), s2.clone(), s3.clone()]).unwrap();
        assert_eq!(bodies.len(), 3);
        assert_eq!(bodies[2].genesis, g.hash());
        // A rolled-back or reordered chain fails.
        assert!(verify_chain(&[g.clone(), s3.clone()]).is_err());
        // Re-adding a removed device is refused.
        let mut b4 = b3.successor(&s3, 4);
        b4.devices.push(entry(&phone, DeviceRole::Member, 4));
        b4.sort();
        let s4 = SignedRoster::sign(&b4, &owner).unwrap();
        assert!(verify_next(&s3, &b3, &s4).is_err());
    }

    #[test]
    fn an_owner_marks_the_bridge_and_an_older_device_may_drop_the_mark() {
        let owner = DeviceSecret::generate().unwrap();
        let rec = DeviceSecret::generate().unwrap();
        let ha = DeviceSecret::generate().unwrap();
        let phone = DeviceSecret::generate().unwrap();
        let space = SpaceId::random().unwrap();
        let (g, gb) = genesis(&owner, &rec, space);
        // Paired before the roster could say so: not marked.
        let mut b2 = gb.successor(&g, 2);
        b2.devices.push(entry(&ha, DeviceRole::Member, 2));
        b2.devices.push(entry(&phone, DeviceRole::Member, 2));
        b2.sort();
        let s2 = SignedRoster::sign(&b2, &owner).unwrap();
        verify_next(&g, &gb, &s2).unwrap();
        // An owner marks it later.
        let mut b3 = b2.successor(&s2, 3);
        b3.devices
            .iter_mut()
            .find(|e| e.device.id == ha.id())
            .unwrap()
            .bridge = true;
        let s3 = SignedRoster::sign(&b3, &owner).unwrap();
        verify_next(&s2, &b2, &s3).unwrap();
        // The mark is left out of the JSON when false.
        assert!(
            !String::from_utf8(s2.body.clone())
                .unwrap()
                .contains("bridge")
        );
        assert!(
            String::from_utf8(s3.body.clone())
                .unwrap()
                .contains("\"bridge\":true")
        );
        // A member cannot sign the mark onto their own phone.
        let mut b3m = b2.successor(&s2, 3);
        b3m.devices
            .iter_mut()
            .find(|e| e.device.id == phone.id())
            .unwrap()
            .bridge = true;
        assert!(verify_next(&s2, &b2, &SignedRoster::sign(&b3m, &phone).unwrap()).is_err());
        // Only a member's device can be one.
        let mut b3o = b2.successor(&s2, 3);
        b3o.devices
            .iter_mut()
            .find(|e| e.device.id == owner.id())
            .unwrap()
            .bridge = true;
        assert!(verify_next(&s2, &b2, &SignedRoster::sign(&b3o, &owner).unwrap()).is_err());
        // An older device writes the next version without the mark, and
        // removes the bridge without it: both still verify, and the chain
        // still says it was the bridge.
        let mut b4 = b3.successor(&s3, 4);
        for e in b4.devices.iter_mut() {
            e.bridge = false;
        }
        let s4 = SignedRoster::sign(&b4, &owner).unwrap();
        verify_next(&s3, &b3, &s4).unwrap();
        let bodies = verify_chain(&[g.clone(), s2.clone(), s3.clone(), s4.clone()]).unwrap();
        assert!(bridge_in_chain(&bodies, ha.id()));
        assert!(!bridge_in_chain(&bodies, phone.id()));
        assert!(!bridge_in_chain(&bodies[..2], ha.id()));
        // Anything else about an entry still may not change.
        let mut b4x = b3.successor(&s3, 4);
        b4x.devices
            .iter_mut()
            .find(|e| e.device.id == ha.id())
            .unwrap()
            .member = "m2".into();
        assert!(verify_next(&s3, &b3, &SignedRoster::sign(&b4x, &owner).unwrap()).is_err());
    }

    #[test]
    fn an_owner_takes_a_mark_away_and_an_older_device_cannot_bring_it_back() {
        let owner = DeviceSecret::generate().unwrap();
        let rec = DeviceSecret::generate().unwrap();
        let ha = DeviceSecret::generate().unwrap();
        let tablet = DeviceSecret::generate().unwrap();
        let space = SpaceId::random().unwrap();
        let (g, gb) = genesis(&owner, &rec, space);
        let mut chain = vec![g.clone()];
        let mut bodies = vec![gb.clone()];
        let push = |chain: &mut Vec<SignedRoster>,
                    bodies: &mut Vec<RosterBody>,
                    b: RosterBody,
                    by: &DeviceSecret|
         -> Result<()> {
            let s = SignedRoster::sign(&b, by).unwrap();
            let n = verify_next(chain.last().unwrap(), bodies.last().unwrap(), &s)?;
            chain.push(s);
            bodies.push(n);
            Ok(())
        };
        let set = |b: &mut RosterBody, d: &DeviceSecret, on: bool| {
            b.devices
                .iter_mut()
                .find(|e| e.device.id == d.id())
                .unwrap()
                .bridge = on;
        };
        // Both paired; both marked by a D-364 device (no `bridge_marks`).
        let mut b = gb.successor(&g, 2);
        let mut e = entry(&ha, DeviceRole::Member, 2);
        e.bridge = true;
        b.devices.push(e);
        let mut e = entry(&tablet, DeviceRole::Member, 2);
        e.bridge = true;
        b.devices.push(e);
        b.sort();
        push(&mut chain, &mut bodies, b, &owner).unwrap();
        assert!(bridge_in_chain(&bodies, tablet.id()));

        // A member's device cannot take a mark away (it cannot sign).
        let mut b = bodies.last().unwrap().successor(chain.last().unwrap(), 3);
        state_marks(&bodies, &mut b);
        set(&mut b, &tablet, false);
        assert!(push(&mut chain.clone(), &mut bodies.clone(), b.clone(), &tablet).is_err());
        // An owner takes the tablet's mark away.
        push(&mut chain, &mut bodies, b, &owner).unwrap();
        let m = bridge_marks(&bodies);
        assert!(m.is_bridge(ha.id()) && !m.is_bridge(tablet.id()));
        assert!(m.revoked(tablet.id()) && !m.revoked(ha.id()));

        // An older device's version without `bridge_marks`: whether it
        // copies the marks, drops them all, or marks the tablet again, the
        // tablet stays unmarked and the bridge stays marked.
        for again in [false, true] {
            let mut ch = chain.clone();
            let mut bs = bodies.clone();
            let mut b = bs.last().unwrap().successor(ch.last().unwrap(), 4);
            b.bridge_marks = false;
            for e in b.devices.iter_mut() {
                e.bridge = false;
            }
            set(&mut b, &tablet, again);
            push(&mut ch, &mut bs, b, &owner).unwrap();
            let m = bridge_marks(&bs);
            assert!(m.is_bridge(ha.id()), "again={again}");
            assert!(!m.is_bridge(tablet.id()), "again={again}");
        }
        // Only a version that states every mark can mark it again.
        let mut b = bodies.last().unwrap().successor(chain.last().unwrap(), 4);
        state_marks(&bodies, &mut b);
        set(&mut b, &tablet, true);
        assert!(push(&mut chain.clone(), &mut bodies.clone(), b.clone(), &tablet).is_err());
        push(&mut chain, &mut bodies, b, &owner).unwrap();
        assert!(bridge_in_chain(&bodies, tablet.id()));
        // `state_marks` brings marks an older version left out back into
        // the next version, and keeps a new device's own.
        let mut b = bodies.last().unwrap().successor(chain.last().unwrap(), 5);
        b.bridge_marks = false;
        for e in b.devices.iter_mut() {
            e.bridge = false;
        }
        push(&mut chain, &mut bodies, b, &owner).unwrap();
        let fresh = DeviceSecret::generate().unwrap();
        let mut b = bodies.last().unwrap().successor(chain.last().unwrap(), 6);
        let mut e = entry(&fresh, DeviceRole::Member, b.version);
        e.bridge = true;
        b.devices.push(e);
        b.sort();
        state_marks(&bodies, &mut b);
        assert!(b.bridge_marks);
        assert!(b.find(ha.id()).unwrap().bridge && b.find(tablet.id()).unwrap().bridge);
        assert!(b.find(fresh.id()).unwrap().bridge);
        push(&mut chain, &mut bodies, b, &owner).unwrap();
        assert!(verify_chain(&chain).is_ok());
    }

    #[test]
    fn removing_an_owner_needs_the_recovery_key_and_recovery_only_adds() {
        let owner = DeviceSecret::generate().unwrap();
        let other = DeviceSecret::generate().unwrap();
        let rec = DeviceSecret::generate().unwrap();
        let space = SpaceId::random().unwrap();
        let mut gb = RosterBody {
            v: 1,
            space,
            version: 1,
            epoch: 0,
            prev: ZERO_HASH.into(),
            genesis: String::new(),
            devices: vec![
                entry(&owner, DeviceRole::Owner, 1),
                entry(&other, DeviceRole::Owner, 1),
                entry(&rec, DeviceRole::Recovery, 1),
            ],
            removed: vec![],
            made_ms: 1,
            history_batches: 0,
            history_head: String::new(),
            bridge_marks: false,
        };
        gb.sort();
        let g = SignedRoster::sign(&gb, &owner).unwrap();
        let mut b2 = gb.successor(&g, 2);
        let i = b2
            .devices
            .iter()
            .position(|e| e.device.id == other.id())
            .unwrap();
        let e = b2.devices.remove(i);
        b2.removed.push(RemovedEntry {
            entry: e,
            removed_in: 2,
            last_seq: 0,
            last_hash: ZERO_HASH.into(),
        });
        b2.epoch = 1;
        // A stolen phone alone cannot remove the other owner device.
        let mut s2 = SignedRoster::sign(&b2, &owner).unwrap();
        assert!(verify_next(&g, &gb, &s2).is_err());
        // With the recovery key's second signature it can.
        s2.cosign(&rec);
        verify_next(&g, &gb, &s2).unwrap();
        // A wrong second signature fails.
        let mut s2x = SignedRoster::sign(&b2, &owner).unwrap();
        s2x.cosign(&other);
        assert!(verify_next(&g, &gb, &s2x).is_err());
        // The recovery identity itself may not remove anyone, even co-signed.
        let mut s2r = SignedRoster::sign(&b2, &rec).unwrap();
        s2r.cosign(&rec);
        assert!(verify_next(&g, &gb, &s2r).is_err());
        // But it may add a device (a restore).
        let fresh = DeviceSecret::generate().unwrap();
        let mut b3 = gb.successor(&g, 2);
        b3.devices.push(entry(&fresh, DeviceRole::Owner, 2));
        b3.sort();
        verify_next(&g, &gb, &SignedRoster::sign(&b3, &rec).unwrap()).unwrap();
    }

    #[test]
    fn a_server_cannot_insert_a_device() {
        let owner = DeviceSecret::generate().unwrap();
        let rec = DeviceSecret::generate().unwrap();
        let evil = DeviceSecret::generate().unwrap();
        let space = SpaceId::random().unwrap();
        let (g, gb) = genesis(&owner, &rec, space);
        let mut b2 = gb.successor(&g, 2);
        b2.devices.push(entry(&evil, DeviceRole::Owner, 2));
        b2.sort();
        // Signed by the intruder itself.
        let s2 = SignedRoster::sign(&b2, &evil).unwrap();
        assert!(verify_next(&g, &gb, &s2).is_err());
        // Or the body changed after the owner signed.
        let honest = SignedRoster::sign(&gb.successor(&g, 2), &owner).unwrap();
        let mut forged = honest.clone();
        forged.body = serde_json::to_vec(&b2).unwrap();
        assert!(verify_next(&g, &gb, &forged).is_err());
        // A different genesis (fake history) signed by the intruder.
        let (fake, _) = genesis(&evil, &rec, space);
        assert_ne!(fake.hash(), g.hash());
    }

    /// Version 2 of a household with an owner, a recovery identity and two
    /// members, where version 2 removes `gone`.
    fn removed_one(
        owner: &DeviceSecret,
        rec: &DeviceSecret,
        gone: &DeviceSecret,
        stays: &DeviceSecret,
    ) -> (SignedRoster, RosterBody) {
        let space = SpaceId::random().unwrap();
        let mut gb = RosterBody {
            v: 1,
            space,
            version: 1,
            epoch: 0,
            prev: ZERO_HASH.into(),
            genesis: String::new(),
            devices: vec![
                entry(owner, DeviceRole::Owner, 1),
                entry(rec, DeviceRole::Recovery, 1),
                entry(gone, DeviceRole::Member, 1),
                entry(stays, DeviceRole::Member, 1),
            ],
            removed: vec![],
            made_ms: 1,
            history_batches: 0,
            history_head: String::new(),
            bridge_marks: false,
        };
        gb.sort();
        let g = SignedRoster::sign(&gb, owner).unwrap();
        let mut b2 = gb.successor(&g, 2);
        let i = b2
            .devices
            .iter()
            .position(|e| e.device.id == gone.id())
            .unwrap();
        let e = b2.devices.remove(i);
        b2.removed.push(RemovedEntry {
            entry: e,
            removed_in: 2,
            last_seq: 5,
            last_hash: ZERO_HASH.into(),
        });
        b2.epoch = 1;
        b2.sort();
        let s2 = SignedRoster::sign(&b2, owner).unwrap();
        verify_next(&g, &gb, &s2).unwrap();
        (s2, b2)
    }

    /// CR-1: a second, different removal record for a device that is
    /// already removed would make every later version impossible to
    /// check, freezing the household. It must be refused.
    #[test]
    fn a_repeated_removal_is_refused() {
        let owner = DeviceSecret::generate().unwrap();
        let rec = DeviceSecret::generate().unwrap();
        let gone = DeviceSecret::generate().unwrap();
        let stays = DeviceSecret::generate().unwrap();
        let (s2, b2) = removed_one(&owner, &rec, &gone, &stays);

        // Appended after the original.
        let mut b3 = b2.successor(&s2, 3);
        let mut copy = b3.removed[0].clone();
        copy.last_seq = 999;
        copy.last_hash = "ab".repeat(32);
        b3.removed.push(copy.clone());
        let s3 = SignedRoster::sign(&b3, &owner).unwrap();
        assert!(verify_next(&s2, &b2, &s3).is_err());

        // Or before it.
        let mut b3 = b2.successor(&s2, 3);
        b3.removed.insert(0, copy.clone());
        let s3 = SignedRoster::sign(&b3, &owner).unwrap();
        assert!(verify_next(&s2, &b2, &s3).is_err());

        // An exact copy is refused too.
        let mut b3 = b2.successor(&s2, 3);
        let same = b3.removed[0].clone();
        b3.removed.push(same);
        let s3 = SignedRoster::sign(&b3, &owner).unwrap();
        assert!(verify_next(&s2, &b2, &s3).is_err());

        // Removing a device twice in the same version is refused.
        let mut b3 = b2.successor(&s2, 3);
        let i = b3
            .devices
            .iter()
            .position(|e| e.device.id == stays.id())
            .unwrap();
        let e = b3.devices.remove(i);
        let r = RemovedEntry {
            entry: e,
            removed_in: 3,
            last_seq: 1,
            last_hash: ZERO_HASH.into(),
        };
        let mut r2 = r.clone();
        r2.last_seq = 2;
        b3.removed.push(r);
        b3.removed.push(r2);
        b3.epoch = 2;
        b3.sort();
        let s3 = SignedRoster::sign(&b3, &owner).unwrap();
        assert!(verify_next(&s2, &b2, &s3).is_err());
    }

    /// An honest chain that removes devices one after another, and two at
    /// once, still verifies.
    #[test]
    fn honest_removals_still_verify() {
        let owner = DeviceSecret::generate().unwrap();
        let rec = DeviceSecret::generate().unwrap();
        let gone = DeviceSecret::generate().unwrap();
        let stays = DeviceSecret::generate().unwrap();
        let (s2, b2) = removed_one(&owner, &rec, &gone, &stays);
        // v3 adds two members.
        let x = DeviceSecret::generate().unwrap();
        let y = DeviceSecret::generate().unwrap();
        let mut b3 = b2.successor(&s2, 3);
        b3.devices.push(entry(&x, DeviceRole::Member, 3));
        b3.devices.push(entry(&y, DeviceRole::Limited, 3));
        b3.sort();
        let s3 = SignedRoster::sign(&b3, &owner).unwrap();
        let b3 = verify_next(&s2, &b2, &s3).unwrap();
        // v4 removes three at once.
        let mut b4 = b3.successor(&s3, 4);
        for d in [&stays, &x, &y] {
            let i = b4
                .devices
                .iter()
                .position(|e| e.device.id == d.id())
                .unwrap();
            let e = b4.devices.remove(i);
            b4.removed.push(RemovedEntry {
                entry: e,
                removed_in: 4,
                last_seq: 3,
                last_hash: "0f".repeat(32),
            });
        }
        b4.epoch = 2;
        b4.sort();
        let s4 = SignedRoster::sign(&b4, &owner).unwrap();
        let b4 = verify_next(&s3, &b3, &s4).unwrap();
        assert_eq!(b4.removed.len(), 4);
        // v5 changes nothing; still fine.
        let b5 = b4.successor(&s4, 5);
        let s5 = SignedRoster::sign(&b5, &owner).unwrap();
        verify_next(&s4, &b4, &s5).unwrap();
        // An unsorted removed list is refused.
        let mut b5x = b4.successor(&s4, 5);
        b5x.removed.reverse();
        let s5x = SignedRoster::sign(&b5x, &owner).unwrap();
        assert!(verify_next(&s4, &b4, &s5x).is_err());
    }

    /// CR-4: a second signature where none is needed is refused, so nobody
    /// (a server, say) can attach one and change a version's hash.
    #[test]
    fn an_unneeded_cosignature_is_refused() {
        let owner = DeviceSecret::generate().unwrap();
        let rec = DeviceSecret::generate().unwrap();
        let phone = DeviceSecret::generate().unwrap();
        let space = SpaceId::random().unwrap();
        let (g, gb) = genesis(&owner, &rec, space);
        // Genesis with junk, or even a real recovery signature, attached.
        let mut gx = g.clone();
        gx.cosig = Some([7; 64]);
        assert!(verify_genesis(&gx).is_err());
        gx.cosign(&rec);
        assert!(verify_genesis(&gx).is_err());
        // Adding a member needs no second signature.
        let mut b2 = gb.successor(&g, 2);
        b2.devices.push(entry(&phone, DeviceRole::Member, 2));
        b2.sort();
        let s2 = SignedRoster::sign(&b2, &owner).unwrap();
        verify_next(&g, &gb, &s2).unwrap();
        let mut s2x = s2.clone();
        s2x.cosig = Some([7; 64]);
        assert!(verify_next(&g, &gb, &s2x).is_err());
        s2x.cosign(&rec);
        assert!(verify_next(&g, &gb, &s2x).is_err());
        // Nor does removing a member.
        let mut b3 = b2.successor(&s2, 3);
        b3.devices.retain(|e| e.device.id != phone.id());
        b3.removed.push(RemovedEntry {
            entry: entry(&phone, DeviceRole::Member, 2),
            removed_in: 3,
            last_seq: 0,
            last_hash: ZERO_HASH.into(),
        });
        b3.epoch = 1;
        let mut s3 = SignedRoster::sign(&b3, &owner).unwrap();
        verify_next(&s2, &b2, &s3).unwrap();
        s3.cosign(&rec);
        assert!(verify_next(&s2, &b2, &s3).is_err());
    }

    /// CR-5: hashes in the roster are lowercase hex, one spelling only.
    #[test]
    fn roster_hashes_are_strict_lowercase_hex() {
        let owner = DeviceSecret::generate().unwrap();
        let rec = DeviceSecret::generate().unwrap();
        let gone = DeviceSecret::generate().unwrap();
        let stays = DeviceSecret::generate().unwrap();
        let (s2, b2) = removed_one(&owner, &rec, &gone, &stays);
        let mut b3 = b2.successor(&s2, 3);
        b3.devices.retain(|e| e.device.id != stays.id());
        b3.removed.push(RemovedEntry {
            entry: entry(&stays, DeviceRole::Member, 1),
            removed_in: 3,
            last_seq: 4,
            last_hash: "0A".repeat(32),
        });
        b3.epoch = 2;
        b3.sort();
        let s3 = SignedRoster::sign(&b3, &owner).unwrap();
        assert!(verify_next(&s2, &b2, &s3).is_err());
        let i = b3
            .removed
            .iter()
            .position(|r| r.entry.device.id == stays.id())
            .unwrap();
        b3.removed[i].last_hash = format!("+a{}", "0a".repeat(31));
        let s3 = SignedRoster::sign(&b3, &owner).unwrap();
        assert!(verify_next(&s2, &b2, &s3).is_err());
        b3.removed[i].last_hash = "0a".repeat(32);
        let s3 = SignedRoster::sign(&b3, &owner).unwrap();
        verify_next(&s2, &b2, &s3).unwrap();

        // The genesis history head too.
        let space = SpaceId::random().unwrap();
        let (_, mut gb) = genesis(&owner, &rec, space);
        gb.history_batches = 2;
        gb.history_head = "AB".repeat(32);
        assert!(verify_genesis(&SignedRoster::sign(&gb, &owner).unwrap()).is_err());
        gb.history_head = "ab".repeat(31);
        assert!(verify_genesis(&SignedRoster::sign(&gb, &owner).unwrap()).is_err());
        gb.history_head = "ab".repeat(32);
        verify_genesis(&SignedRoster::sign(&gb, &owner).unwrap()).unwrap();
    }

    #[test]
    fn labels_are_sealed() {
        let c = KeyChain::generate().unwrap();
        let s = SpaceId::random().unwrap();
        let d = DeviceSecret::generate().unwrap().id();
        let l = seal_label(&c, s, d, "Sam's phone").unwrap();
        assert_eq!(open_label(&c, s, d, &l).unwrap(), "Sam's phone");
        let other = DeviceSecret::generate().unwrap().id();
        assert!(open_label(&c, s, other, &l).is_err());
    }
}
