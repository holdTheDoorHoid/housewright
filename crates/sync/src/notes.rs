//! Sealed notes for one household device (D-343), and the household's
//! devices as this device last saw them, without asking the server.

use housewright_core::store::Store;
use housewright_crypto::DeviceId;
use housewright_crypto::note::{SealedNote, open_note, seal_note};
use housewright_crypto::roster::DeviceRole;
use zeroize::Zeroizing;

use crate::client::label_text;
use crate::state::State;
use crate::{Result, SyncError};

/// A device in the household's latest roster known here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownDevice {
    pub id: String,
    pub name: String,
    /// The member id it acts as.
    pub member: String,
    pub role: DeviceRole,
    pub this_device: bool,
}

/// The household's devices (not the recovery identity), from the roster
/// this device holds. No network. Empty when sync is not set up.
pub fn known_devices(store: &Store) -> Result<Vec<KnownDevice>> {
    let st = match State::load(store) {
        Ok(s) => s,
        Err(SyncError::NotSetUp) => return Ok(vec![]),
        Err(e) => return Err(e),
    };
    let latest = st.latest();
    Ok(latest
        .devices
        .iter()
        .filter(|e| e.role != DeviceRole::Recovery)
        .map(|e| KnownDevice {
            id: e.device.id.to_string(),
            name: label_text(&st.chain, latest.space, e.device.id, &e.label)
                .unwrap_or_else(|| "A device".into()),
            member: e.member.clone(),
            role: e.role,
            this_device: e.device.id == st.config.device,
        })
        .collect())
}

/// This device's id in the household, if sync is set up.
pub fn this_device(store: &Store) -> Result<Option<String>> {
    match State::load(store) {
        Ok(s) => Ok(Some(s.config.device.to_string())),
        Err(SyncError::NotSetUp) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Seal `plaintext` to the household device `device` (lowercase hex id),
/// which must be in the latest roster.
pub fn seal_for_device(
    store: &Store,
    device: &str,
    context: &[u8],
    plaintext: &[u8],
) -> Result<SealedNote> {
    let st = State::load(store)?;
    let id: DeviceId = device
        .parse()
        .map_err(|_| SyncError::Invalid("that is not a device in this household".into()))?;
    let latest = st.latest();
    let e = latest
        .find(id)
        .filter(|e| e.role != DeviceRole::Recovery)
        .ok_or_else(|| SyncError::Invalid("that device is no longer in this household".into()))?;
    Ok(seal_note(latest.space, &e.device, context, plaintext)?)
}

/// Open a note sealed to this device.
pub fn open_for_this_device(
    store: &Store,
    context: &[u8],
    note: &SealedNote,
) -> Result<Zeroizing<Vec<u8>>> {
    let st = State::load(store)?;
    Ok(open_note(&st.secret, st.latest().space, context, note)?)
}
