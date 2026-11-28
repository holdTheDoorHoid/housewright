//! Report links and job links (Phase 12, D-180). The full design, with
//! what the server can see, is in `docs/SECURITY.md` ("Report and job
//! links").
//!
//! A link is 32 random bytes, `S`, carried only in the URL fragment
//! (`https://server/l/#<base64url(S)>`), which browsers never send to the
//! server. The page that opens it has no app and no account; it runs in any
//! browser with nothing but Web Crypto, so every construction here uses
//! primitives Web Crypto has: SHA-256, HMAC-SHA256, HKDF-SHA256, ECDH on
//! P-256 and AES-256-GCM. The page's copy is
//! `crates/server/page/link-crypto.js`; the two are checked against each
//! other by `app/src/lib/link-crypto.test.ts` (fixed vectors made here) and
//! end to end by `app/tests/links.spec.ts`.
//!
//! ```text
//! link_id      = SHA-256(T("housewright/v1/link/id", S))[..16]
//! k(label)     = HKDF-SHA256(ikm = S, salt = link_id, info = label)
//! server_token = k("housewright/v1/link/server-token")   server keeps SHA-256(server_token)
//! content_key  = k("housewright/v1/link/content")        the manifest (what the page shows)
//! auth_key     = k("housewright/v1/link/auth")           proves a submission came from the link
//!
//! manifest  = "HWM1" ‖ n(12) ‖ AES-256-GCM(content_key, n, json, T("housewright/v1/link/manifest", link_id))
//!
//! submission (to the household's link key pk, P-256, whose private half
//! only household devices hold):
//!   e = fresh P-256 key; z = ECDH(e, pk).x
//!   k = HKDF-SHA256(ikm = z, salt = link_id, info = T("housewright/v1/link/submit", report_id, e_pub, pk))
//!   ct  = AES-256-GCM(k, n, pad(json, 4096), T("housewright/v1/link/submission", link_id, report_id, e_pub))
//!   tag = HMAC-SHA256(auth_key, T("housewright/v1/link/submission-tag", link_id, report_id, e_pub, n, ct))
//!   wire = "HWS1" ‖ e_pub(65) ‖ n(12) ‖ tag(32) ‖ ct
//!
//! replies (household to sender), from the sender's random reply secret R
//! sent inside the submission:
//!   rk(label)    = HKDF-SHA256(ikm = R, salt = link_id ‖ report_id, info = label)
//!   report_token = rk("housewright/v1/link/report-token")  server keeps SHA-256(report_token)
//!   reply_key    = rk("housewright/v1/link/reply")
//!   reply = "HWR1" ‖ n(12) ‖ AES-256-GCM(reply_key, n, json, T("housewright/v1/link/reply", link_id, report_id, reply_id))
//! ```
//!
//! `T` is [`transcript`]. Every key is used for one purpose; every AEAD
//! nonce is 96 random bits under a key that encrypts at most a handful of
//! messages (one per submission; a link's manifest a few times; a report's
//! replies a few dozen), far below AES-GCM's random-nonce limits.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use p256::elliptic_curve::sec1::ToSec1Point as _;
use p256::{PublicKey, SecretKey};
use zeroize::Zeroizing;

use crate::encoding::{b64, hex, unb64, unb64_array, unhex_array};
use crate::primitives::{
    derive_key, hmac_sha256, pad, random, random_secret, sha256, transcript, unpad,
};
use crate::{CryptoError, Result};

pub const MANIFEST_MAGIC: &[u8; 4] = b"HWM1";
pub const SUBMISSION_MAGIC: &[u8; 4] = b"HWS1";
pub const REPLY_MAGIC: &[u8; 4] = b"HWR1";
const GCM_NONCE: usize = 12;
const PK_LEN: usize = 65;
/// Submissions are padded to this before encryption.
pub const SUBMISSION_BLOCK: usize = 4096;

/// The link secret and everything derived from it.
pub struct LinkSecret {
    s: Zeroizing<[u8; 32]>,
    pub id: [u8; 16],
}

impl LinkSecret {
    pub fn generate() -> Result<Self> {
        Ok(Self::from_bytes(*random_secret::<32>()?))
    }

    pub fn from_bytes(s: [u8; 32]) -> Self {
        let d = sha256(&transcript("housewright/v1/link/id", &[&s]));
        let mut id = [0u8; 16];
        id.copy_from_slice(&d[..16]);
        Self {
            s: Zeroizing::new(s),
            id,
        }
    }

    /// From the URL fragment (base64url, no padding).
    pub fn from_token(token: &str) -> Result<Self> {
        Ok(Self::from_bytes(unb64_array::<32>(token.trim())?))
    }

    /// What goes after `#` in the link.
    pub fn token(&self) -> String {
        b64(self.s.as_ref())
    }

    /// The link's id on the server, as 32 hex characters.
    pub fn id_hex(&self) -> String {
        hex(&self.id)
    }

    fn k(&self, label: &str) -> Zeroizing<[u8; 32]> {
        derive_key(self.s.as_ref(), &self.id, label.as_bytes())
    }

    /// Sent by the link's page in the `hw-link-token` header.
    pub fn server_token(&self) -> String {
        b64(self.k("housewright/v1/link/server-token").as_ref())
    }

    /// What the server stores to check [`LinkSecret::server_token`].
    pub fn server_token_hash(&self) -> String {
        b64(&sha256(self.k("housewright/v1/link/server-token").as_ref()))
    }

    pub fn seal_manifest(&self, json: &[u8]) -> Result<Vec<u8>> {
        let key = self.k("housewright/v1/link/content");
        let aad = transcript("housewright/v1/link/manifest", &[&self.id]);
        let nonce = random::<GCM_NONCE>()?;
        let mut out = MANIFEST_MAGIC.to_vec();
        out.extend_from_slice(&nonce);
        out.extend(gcm_seal(&key, &nonce, json, &aad)?);
        Ok(out)
    }

    pub fn open_manifest(&self, wire: &[u8]) -> Result<Vec<u8>> {
        let rest = wire
            .strip_prefix(MANIFEST_MAGIC.as_slice())
            .ok_or(CryptoError::Decrypt)?;
        if rest.len() < GCM_NONCE + 16 {
            return Err(CryptoError::Decrypt);
        }
        let (nonce, ct) = rest.split_at(GCM_NONCE);
        let key = self.k("housewright/v1/link/content");
        let aad = transcript("housewright/v1/link/manifest", &[&self.id]);
        gcm_open(&key, nonce, ct, &aad)
    }

    fn submission_tag(
        &self,
        report_id: &[u8; 16],
        e_pub: &[u8],
        nonce: &[u8],
        ct: &[u8],
    ) -> [u8; 32] {
        let key = self.k("housewright/v1/link/auth");
        hmac_sha256(
            key.as_ref(),
            &transcript(
                "housewright/v1/link/submission-tag",
                &[&self.id, report_id, e_pub, nonce, ct],
            ),
        )
    }

    /// What a link's page does: encrypt a submission to the link's key.
    /// (The page has its own copy in JavaScript; this one is for tests and
    /// tools.)
    pub fn seal_submission(
        &self,
        pk: &LinkPublic,
        report_id: &[u8; 16],
        json: &[u8],
    ) -> Result<Vec<u8>> {
        let e = random_scalar()?;
        let e_pub = e.public_key().to_sec1_point(false).as_bytes().to_vec();
        let z = p256::ecdh::diffie_hellman(e.to_nonzero_scalar(), pk.0.as_affine());
        let k = submit_key(
            z.raw_secret_bytes(),
            &self.id,
            report_id,
            &e_pub,
            &pk.bytes(),
        );
        let nonce = random::<GCM_NONCE>()?;
        let aad = transcript(
            "housewright/v1/link/submission",
            &[&self.id, report_id, &e_pub],
        );
        let ct = gcm_seal(&k, &nonce, &pad(json, SUBMISSION_BLOCK), &aad)?;
        let tag = self.submission_tag(report_id, &e_pub, &nonce, &ct);
        let mut out = SUBMISSION_MAGIC.to_vec();
        out.extend_from_slice(&e_pub);
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&tag);
        out.extend(ct);
        Ok(out)
    }

    /// What a household device does: check the tag (made with the link
    /// secret, so the server cannot forge a submission) and decrypt with
    /// the link's private key (so someone who has only the link cannot read
    /// what others sent).
    pub fn open_submission(
        &self,
        key: &LinkKey,
        report_id: &[u8; 16],
        wire: &[u8],
    ) -> Result<Vec<u8>> {
        let rest = wire
            .strip_prefix(SUBMISSION_MAGIC.as_slice())
            .ok_or(CryptoError::Decrypt)?;
        if rest.len() < PK_LEN + GCM_NONCE + 32 + 16 {
            return Err(CryptoError::Decrypt);
        }
        let (e_pub, rest) = rest.split_at(PK_LEN);
        let (nonce, rest) = rest.split_at(GCM_NONCE);
        let (tag, ct) = rest.split_at(32);
        let want = self.submission_tag(report_id, e_pub, nonce, ct);
        if !bool::from(subtle::ConstantTimeEq::ct_eq(&want[..], tag)) {
            return Err(CryptoError::Signature);
        }
        let e = PublicKey::from_sec1_bytes(e_pub).map_err(|_| CryptoError::Decrypt)?;
        let z = p256::ecdh::diffie_hellman(key.0.to_nonzero_scalar(), e.as_affine());
        let k = submit_key(
            z.raw_secret_bytes(),
            &self.id,
            report_id,
            e_pub,
            &key.public().bytes(),
        );
        let aad = transcript(
            "housewright/v1/link/submission",
            &[&self.id, report_id, e_pub],
        );
        unpad(&gcm_open(&k, nonce, ct, &aad)?)
    }
}

fn submit_key(
    z: &[u8],
    link_id: &[u8; 16],
    report_id: &[u8; 16],
    e_pub: &[u8],
    pk: &[u8],
) -> Zeroizing<[u8; 32]> {
    derive_key(
        z,
        link_id,
        &transcript("housewright/v1/link/submit", &[report_id, e_pub, pk]),
    )
}

fn random_scalar() -> Result<SecretKey> {
    // Rejection sampling: a 32-byte string is a valid scalar unless it is
    // zero or at least the group order (probability about 2^-32).
    for _ in 0..64 {
        let b = random_secret::<32>()?;
        if let Ok(k) = SecretKey::from_slice(b.as_ref()) {
            return Ok(k);
        }
    }
    Err(CryptoError::Rng)
}

fn gcm_seal(key: &[u8; 32], nonce: &[u8], msg: &[u8], aad: &[u8]) -> Result<Vec<u8>> {
    let c = Aes256Gcm::new(key.into());
    let n: &Nonce<_> = nonce.try_into().map_err(|_| CryptoError::Decrypt)?;
    c.encrypt(n, Payload { msg, aad })
        .map_err(|_| CryptoError::Malformed("message too long to encrypt".into()))
}

fn gcm_open(key: &[u8; 32], nonce: &[u8], ct: &[u8], aad: &[u8]) -> Result<Vec<u8>> {
    let c = Aes256Gcm::new(key.into());
    let n: &Nonce<_> = nonce.try_into().map_err(|_| CryptoError::Decrypt)?;
    c.decrypt(n, Payload { msg: ct, aad })
        .map_err(|_| CryptoError::Decrypt)
}

/// The link's private key, held only by household devices.
pub struct LinkKey(SecretKey);

impl LinkKey {
    pub fn generate() -> Result<Self> {
        Ok(Self(random_scalar()?))
    }
    pub fn from_b64(s: &str) -> Result<Self> {
        let b = Zeroizing::new(unb64(s.trim())?);
        SecretKey::from_slice(&b)
            .map(Self)
            .map_err(|_| CryptoError::Malformed("bad link key".into()))
    }
    pub fn to_b64(&self) -> String {
        let b = Zeroizing::new(self.0.to_bytes().to_vec());
        b64(&b)
    }
    pub fn public(&self) -> LinkPublic {
        LinkPublic(self.0.public_key())
    }
}

/// The link's public key (in the manifest).
pub struct LinkPublic(PublicKey);

impl LinkPublic {
    pub fn bytes(&self) -> Vec<u8> {
        self.0.to_sec1_point(false).as_bytes().to_vec()
    }
    pub fn to_b64(&self) -> String {
        b64(&self.bytes())
    }
    pub fn from_b64(s: &str) -> Result<Self> {
        let b = unb64(s.trim())?;
        if b.len() != PK_LEN {
            return Err(CryptoError::Malformed("bad link public key".into()));
        }
        PublicKey::from_sec1_bytes(&b)
            .map(Self)
            .map_err(|_| CryptoError::Malformed("bad link public key".into()))
    }
}

/// A report's reply secret, chosen by the sender's browser and sent inside
/// the submission.
pub struct ReplySecret {
    r: Zeroizing<[u8; 32]>,
}

impl ReplySecret {
    pub fn generate() -> Result<Self> {
        Ok(Self {
            r: random_secret::<32>()?,
        })
    }
    pub fn from_b64(s: &str) -> Result<Self> {
        Ok(Self {
            r: Zeroizing::new(unb64_array::<32>(s.trim())?),
        })
    }
    pub fn to_b64(&self) -> String {
        b64(self.r.as_ref())
    }

    fn k(&self, link_id: &[u8; 16], report_id: &[u8; 16], label: &str) -> Zeroizing<[u8; 32]> {
        let mut salt = link_id.to_vec();
        salt.extend_from_slice(report_id);
        derive_key(self.r.as_ref(), &salt, label.as_bytes())
    }

    /// Sent in the `hw-report-token` header to read replies.
    pub fn report_token(&self, link_id: &[u8; 16], report_id: &[u8; 16]) -> String {
        b64(self
            .k(link_id, report_id, "housewright/v1/link/report-token")
            .as_ref())
    }

    /// Sent with the submission; the server keeps it to check the token.
    pub fn report_token_hash(&self, link_id: &[u8; 16], report_id: &[u8; 16]) -> String {
        b64(&sha256(
            self.k(link_id, report_id, "housewright/v1/link/report-token")
                .as_ref(),
        ))
    }

    pub fn seal_reply(
        &self,
        link_id: &[u8; 16],
        report_id: &[u8; 16],
        reply_id: &[u8; 16],
        json: &[u8],
    ) -> Result<Vec<u8>> {
        let key = self.k(link_id, report_id, "housewright/v1/link/reply");
        let aad = transcript("housewright/v1/link/reply", &[link_id, report_id, reply_id]);
        let nonce = random::<GCM_NONCE>()?;
        let mut out = REPLY_MAGIC.to_vec();
        out.extend_from_slice(&nonce);
        out.extend(gcm_seal(&key, &nonce, json, &aad)?);
        Ok(out)
    }

    pub fn open_reply(
        &self,
        link_id: &[u8; 16],
        report_id: &[u8; 16],
        reply_id: &[u8; 16],
        wire: &[u8],
    ) -> Result<Vec<u8>> {
        let rest = wire
            .strip_prefix(REPLY_MAGIC.as_slice())
            .ok_or(CryptoError::Decrypt)?;
        if rest.len() < GCM_NONCE + 16 {
            return Err(CryptoError::Decrypt);
        }
        let (nonce, ct) = rest.split_at(GCM_NONCE);
        let key = self.k(link_id, report_id, "housewright/v1/link/reply");
        let aad = transcript("housewright/v1/link/reply", &[link_id, report_id, reply_id]);
        gcm_open(&key, nonce, ct, &aad)
    }
}

/// A 16-byte id from 32 hex characters (link, report and reply ids).
pub fn id16(s: &str) -> Result<[u8; 16]> {
    unhex_array::<16>(s)
}

/// A fresh random 16-byte id, as hex.
pub fn new_id16() -> Result<String> {
    Ok(hex(&random::<16>()?))
}

/// Check a bearer token against a stored hash, in constant time.
pub fn token_matches(token: &str, stored_hash: &str) -> bool {
    let Ok(t) = unb64(token.trim()) else {
        return false;
    };
    let Ok(h) = unb64(stored_hash) else {
        return false;
    };
    h.len() == 32 && bool::from(subtle::ConstantTimeEq::ct_eq(&sha256(&t)[..], &h[..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_round_trip_and_tamper() {
        let s = LinkSecret::generate().unwrap();
        let w = s.seal_manifest(b"{\"v\":1}").unwrap();
        assert_eq!(s.open_manifest(&w).unwrap(), b"{\"v\":1}");
        let mut bad = w.clone();
        let n = bad.len() - 1;
        bad[n] ^= 1;
        assert!(s.open_manifest(&bad).is_err());
        let other = LinkSecret::generate().unwrap();
        assert!(other.open_manifest(&w).is_err());
        let again = LinkSecret::from_token(&s.token()).unwrap();
        assert_eq!(again.id, s.id);
        assert_eq!(again.open_manifest(&w).unwrap(), b"{\"v\":1}");
    }

    #[test]
    fn submissions_need_the_private_key_and_the_link_secret() {
        let s = LinkSecret::generate().unwrap();
        let key = LinkKey::generate().unwrap();
        let rid = random::<16>().unwrap();
        let w = s.seal_submission(&key.public(), &rid, b"hello").unwrap();
        assert_eq!(s.open_submission(&key, &rid, &w).unwrap(), b"hello");
        // Moved to another report id.
        let rid2 = random::<16>().unwrap();
        assert!(s.open_submission(&key, &rid2, &w).is_err());
        // Wrong private key (someone with only the link).
        let other = LinkKey::generate().unwrap();
        assert!(s.open_submission(&other, &rid, &w).is_err());
        // Forged without the link secret: right key, wrong tag.
        let s2 = LinkSecret::generate().unwrap();
        let forged = s2.seal_submission(&key.public(), &rid, b"forged").unwrap();
        assert_eq!(
            s.open_submission(&key, &rid, &forged).unwrap_err(),
            CryptoError::Signature
        );
        // Any flipped byte fails.
        for i in [5, 70, 80, 100, w.len() - 1] {
            let mut bad = w.clone();
            bad[i] ^= 0x40;
            assert!(s.open_submission(&key, &rid, &bad).is_err(), "byte {i}");
        }
        assert_eq!(w.len() % 16, (4 + 65 + 12 + 32 + 16) % 16);
    }

    #[test]
    fn replies_and_tokens() {
        let s = LinkSecret::generate().unwrap();
        let r = ReplySecret::generate().unwrap();
        let rid = random::<16>().unwrap();
        let reply = random::<16>().unwrap();
        let w = r.seal_reply(&s.id, &rid, &reply, b"fixed").unwrap();
        assert_eq!(r.open_reply(&s.id, &rid, &reply, &w).unwrap(), b"fixed");
        assert!(
            r.open_reply(&s.id, &rid, &random::<16>().unwrap(), &w)
                .is_err()
        );
        assert!(token_matches(
            &r.report_token(&s.id, &rid),
            &r.report_token_hash(&s.id, &rid)
        ));
        assert!(!token_matches(
            &s.server_token(),
            &r.report_token_hash(&s.id, &rid)
        ));
        assert!(token_matches(&s.server_token(), &s.server_token_hash()));
        assert!(!token_matches("not base64!", &s.server_token_hash()));
    }

    #[test]
    fn keys_round_trip() {
        let k = LinkKey::generate().unwrap();
        let k2 = LinkKey::from_b64(&k.to_b64()).unwrap();
        assert_eq!(k.public().bytes(), k2.public().bytes());
        assert_eq!(k.public().bytes().len(), 65);
        assert!(LinkPublic::from_b64(&k.public().to_b64()).is_ok());
        assert!(LinkPublic::from_b64("AAAA").is_err());
    }
}
