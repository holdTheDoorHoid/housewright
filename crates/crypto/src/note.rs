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
//!   recipient X25519 key, sealer id, context)`
//! * `aad  = transcript("housewright/v1/note-aad", sealer id, context)`
//!
//! HPKE base mode does not say who sealed a note, so the sealing device
//! signs it (as with key envelopes): `Ed25519(sealer,
//! transcript("housewright/v1/note-sig", space, recipient id, sealer id,
//! context, enc, ct))`. The recipient checks the signature with the
//! sealer's key from the roster and then decides whether that device may
//! have set it up (D-343). `context` names what the note is for (a channel
//! with its person and service), so a note cannot be moved to another
//! record, or the record pointed at another person, and still open.

use hpke::aead::ChaCha20Poly1305;
use hpke::kdf::HkdfSha256;
use hpke::kem::X25519HkdfSha256;
use hpke::{Deserializable, Kem, OpModeR, OpModeS, Serializable};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::keys::{b64_64, b64_vec};
use crate::primitives::transcript;
use crate::{CryptoError, DeviceId, DevicePublic, DeviceSecret, Result, SpaceId};

/// The most a note may hold (a channel's settings are well under 2 KB).
pub const NOTE_MAX: usize = 8 * 1024;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealedNote {
    pub recipient: DeviceId,
    /// The device that sealed (and signed) it.
    pub sealer: DeviceId,
    #[serde(with = "b64_vec")]
    pub enc: Vec<u8>,
    #[serde(with = "b64_vec")]
    pub ct: Vec<u8>,
    #[serde(with = "b64_64")]
    pub sig: [u8; 64],
}

impl std::fmt::Debug for SealedNote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "SealedNote(from {} for {}, {} bytes)",
            self.sealer,
            self.recipient,
            self.ct.len()
        )
    }
}

fn info(space: SpaceId, recipient: &DevicePublic, sealer: DeviceId, context: &[u8]) -> Vec<u8> {
    transcript(
        "housewright/v1/note-info",
        &[&space.0, &recipient.id.0, &recipient.dh, &sealer.0, context],
    )
}

fn aad(sealer: DeviceId, context: &[u8]) -> Vec<u8> {
    transcript("housewright/v1/note-aad", &[&sealer.0, context])
}

fn sig_input(space: SpaceId, n: &SealedNote, context: &[u8]) -> Vec<u8> {
    transcript(
        "housewright/v1/note-sig",
        &[
            &space.0,
            &n.recipient.0,
            &n.sealer.0,
            context,
            &n.enc,
            &n.ct,
        ],
    )
}

/// Seal `plaintext` so that only `recipient` can open it, signed by
/// `sealer` (this device).
pub fn seal_note(
    sealer: &DeviceSecret,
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
    let sealer_id = sealer.id();
    let (enc, ct) = hpke::single_shot_seal::<ChaCha20Poly1305, HkdfSha256, X25519HkdfSha256>(
        &OpModeS::Base,
        &pk,
        &info(space, recipient, sealer_id, context),
        plaintext,
        &aad(sealer_id, context),
    )
    .map_err(|_| CryptoError::Malformed("could not seal the note".into()))?;
    let mut n = SealedNote {
        recipient: recipient.id,
        sealer: sealer_id,
        enc: enc.to_bytes().to_vec(),
        ct,
        sig: [0; 64],
    };
    n.sig = sealer.sign(&sig_input(space, &n, context));
    Ok(n)
}

/// Check the sealer's signature (with its key from the roster) and open a
/// note sealed to this device.
pub fn open_note(
    me: &DeviceSecret,
    space: SpaceId,
    context: &[u8],
    note: &SealedNote,
    sealer: &DevicePublic,
) -> Result<Zeroizing<Vec<u8>>> {
    if sealer.id != note.sealer {
        return Err(CryptoError::Rejected("note sealer mismatch".into()));
    }
    sealer.verify(&sig_input(space, note, context), &note.sig)?;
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
        &info(space, &mine, note.sealer, context),
        &note.ct,
        &aad(note.sealer, context),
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
        let other = DeviceSecret::generate().unwrap();
        let space = SpaceId::random().unwrap();
        let n = seal_note(&phone, space, &bridge.public(), b"channel-1", b"bot token").unwrap();
        assert_eq!(n.sealer, phone.id());
        assert_eq!(
            &open_note(&bridge, space, b"channel-1", &n, &phone.public()).unwrap()[..],
            b"bot token"
        );
        // Another device, even one in the household, cannot open it.
        assert!(open_note(&phone, space, b"channel-1", &n, &phone.public()).is_err());
        // Moved to another record or household: does not open.
        assert!(open_note(&bridge, space, b"channel-2", &n, &phone.public()).is_err());
        let elsewhere = SpaceId::random().unwrap();
        assert!(open_note(&bridge, elsewhere, b"channel-1", &n, &phone.public()).is_err());
        // Changed: does not open.
        let mut bad = n.clone();
        bad.ct[0] ^= 1;
        assert!(open_note(&bridge, space, b"channel-1", &bad, &phone.public()).is_err());
        // Claimed to be from another device: its key does not verify.
        let mut claimed = n.clone();
        claimed.sealer = other.id();
        assert_eq!(
            open_note(&bridge, space, b"channel-1", &claimed, &other.public()).unwrap_err(),
            CryptoError::Signature
        );
        assert!(open_note(&bridge, space, b"channel-1", &n, &other.public()).is_err());
        // Re-signed by another device without re-sealing: the HPKE info
        // names the sealer, so it does not open.
        let mut resigned = n.clone();
        resigned.sealer = other.id();
        resigned.sig = other.sign(&sig_input(space, &resigned, b"channel-1"));
        assert_eq!(
            open_note(&bridge, space, b"channel-1", &resigned, &other.public()).unwrap_err(),
            CryptoError::Decrypt
        );
        // The debug form shows no bytes.
        assert!(!format!("{n:?}").contains("bot"));
        assert!(
            seal_note(
                &phone,
                space,
                &bridge.public(),
                b"c",
                &vec![0; NOTE_MAX + 1]
            )
            .is_err()
        );
    }
}
