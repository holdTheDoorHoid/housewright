//! Sealed notes: a small secret sealed to one household device, so it can
//! travel in synced data that every device holds while only that device
//! can open it (D-343: the settings of a "reminders to other apps"
//! channel, sealed to the device that sends).
//!
//! HPKE (RFC 9180), base mode, the suite of [`crate::wrap`]:
//! DHKEM(X25519, HKDF-SHA256) / HKDF-SHA256 / ChaCha20-Poly1305,
//! single-shot.
//!
//! * `info = transcript("housewright/v1/note-info", space, recipient id,
//!   recipient X25519 key, context)`
//! * `aad  = transcript("housewright/v1/note-aad", context)`
//!
//! `context` names what the note is for (a channel's id), so a note
//! cannot be moved to another record and still open. A note is not signed:
//! who wrote it is the synced record's author, whose batch is signed and
//! checked like every other change.

use hpke::aead::ChaCha20Poly1305;
use hpke::kdf::HkdfSha256;
use hpke::kem::X25519HkdfSha256;
use hpke::{Deserializable, Kem, OpModeR, OpModeS, Serializable};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::keys::b64_vec;
use crate::primitives::transcript;
use crate::{CryptoError, DeviceId, DevicePublic, DeviceSecret, Result, SpaceId};

/// The most a note may hold (a channel's settings are well under 2 KB).
pub const NOTE_MAX: usize = 8 * 1024;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealedNote {
    pub recipient: DeviceId,
    #[serde(with = "b64_vec")]
    pub enc: Vec<u8>,
    #[serde(with = "b64_vec")]
    pub ct: Vec<u8>,
}

impl std::fmt::Debug for SealedNote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "SealedNote(for {}, {} bytes)",
            self.recipient,
            self.ct.len()
        )
    }
}

fn info(space: SpaceId, recipient: &DevicePublic, context: &[u8]) -> Vec<u8> {
    transcript(
        "housewright/v1/note-info",
        &[&space.0, &recipient.id.0, &recipient.dh, context],
    )
}

fn aad(context: &[u8]) -> Vec<u8> {
    transcript("housewright/v1/note-aad", &[context])
}

/// Seal `plaintext` so that only `recipient` can open it.
pub fn seal_note(
    space: SpaceId,
    recipient: &DevicePublic,
    context: &[u8],
    plaintext: &[u8],
) -> Result<SealedNote> {
    if plaintext.len() > NOTE_MAX {
        return Err(CryptoError::Malformed("note too large".into()));
    }
    recipient.check()?;
    let pk = recipient.hpke_public()?;
    let (enc, ct) = hpke::single_shot_seal::<ChaCha20Poly1305, HkdfSha256, X25519HkdfSha256>(
        &OpModeS::Base,
        &pk,
        &info(space, recipient, context),
        plaintext,
        &aad(context),
    )
    .map_err(|_| CryptoError::Malformed("could not seal the note".into()))?;
    Ok(SealedNote {
        recipient: recipient.id,
        enc: enc.to_bytes().to_vec(),
        ct,
    })
}

/// Open a note sealed to this device.
pub fn open_note(
    me: &DeviceSecret,
    space: SpaceId,
    context: &[u8],
    note: &SealedNote,
) -> Result<Zeroizing<Vec<u8>>> {
    let mine = me.public();
    if note.recipient != mine.id {
        return Err(CryptoError::Rejected("note is for another device".into()));
    }
    if note.ct.len() > NOTE_MAX + 64 {
        return Err(CryptoError::Malformed("note too large".into()));
    }
    let (sk, _) = me.hpke_keypair();
    let enc = <X25519HkdfSha256 as Kem>::EncappedKey::from_bytes(&note.enc)
        .map_err(|_| CryptoError::Malformed("bad note".into()))?;
    hpke::single_shot_open::<ChaCha20Poly1305, HkdfSha256, X25519HkdfSha256>(
        &OpModeR::Base,
        &sk,
        &enc,
        &info(space, &mine, context),
        &note.ct,
        &aad(context),
    )
    .map(Zeroizing::new)
    .map_err(|_| CryptoError::Decrypt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_recipient_opens_it_and_only_in_its_place() {
        let bridge = DeviceSecret::generate().unwrap();
        let phone = DeviceSecret::generate().unwrap();
        let space = SpaceId::random().unwrap();
        let n = seal_note(space, &bridge.public(), b"channel-1", b"bot token").unwrap();
        assert_eq!(
            &open_note(&bridge, space, b"channel-1", &n).unwrap()[..],
            b"bot token"
        );
        // Another device, even one in the household, cannot open it.
        assert!(open_note(&phone, space, b"channel-1", &n).is_err());
        let mut to_phone = n.clone();
        to_phone.recipient = phone.id();
        assert!(open_note(&phone, space, b"channel-1", &to_phone).is_err());
        // Moved to another record or household: does not open.
        assert_eq!(
            open_note(&bridge, space, b"channel-2", &n).unwrap_err(),
            CryptoError::Decrypt
        );
        let other = SpaceId::random().unwrap();
        assert!(open_note(&bridge, other, b"channel-1", &n).is_err());
        // Changed: does not open.
        let mut bad = n.clone();
        bad.ct[0] ^= 1;
        assert!(open_note(&bridge, space, b"channel-1", &bad).is_err());
        // The debug form shows no bytes.
        assert!(!format!("{n:?}").contains("bot"));
        assert!(seal_note(space, &bridge.public(), b"c", &vec![0; NOTE_MAX + 1]).is_err());
    }
}
