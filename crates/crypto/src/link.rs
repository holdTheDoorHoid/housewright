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
//! (sk, vk)     = a P-256 ECDSA key pair per link, made on the household device
//! fp           = SHA-256(T("housewright/v1/link/manifest-key", vk))[..16]
//! fragment     = base64url(S ‖ fp)          the link is https://server/l/#<fragment>
//!
//! sig      = ECDSA-P256-SHA256(sk, T("housewright/v1/link/manifest-sig", link_id, u64be(version), json)),
//!            raw r ‖ s (64 bytes), s in the lower half of the group order
//! inner    = vk(65) ‖ u64be(version) ‖ sig(64) ‖ json
//! manifest = "HWM2" ‖ n(12) ‖ AES-256-GCM(content_key, n, inner, T("housewright/v2/link/manifest", link_id))
//!
//! Every holder of the link knows `content_key`, so the encryption only
//! keeps the manifest from the server. What makes it the household's is
//! the signature: a link holder (or the server) can encrypt anything, but
//! cannot sign for a key whose fingerprint is in the fragment, which the
//! server never sees (review CR-2). The version stops the server serving
//! an older genuine manifest to a browser that has seen a newer one (CR-3).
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
use p256::ecdsa::signature::{Signer as _, Verifier as _};
use p256::ecdsa::{Signature, SigningKey, VerifyingKey};
use p256::elliptic_curve::sec1::ToSec1Point as _;
use p256::{PublicKey, SecretKey};
use zeroize::{Zeroize as _, Zeroizing};

use crate::encoding::{b64, hex, unb64, unb64_array, unhex_array};
use crate::primitives::{
    derive_key, hmac_sha256, pad, random, random_secret, sha256, transcript, unpad,
};
use crate::{CryptoError, Result};

pub const MANIFEST_MAGIC: &[u8; 4] = b"HWM2";
pub const SUBMISSION_MAGIC: &[u8; 4] = b"HWS1";
pub const REPLY_MAGIC: &[u8; 4] = b"HWR1";
const GCM_NONCE: usize = 12;
const PK_LEN: usize = 65;
const SIG_LEN: usize = 64;
/// The bytes of the signing key's fingerprint carried in the fragment.
pub const FINGERPRINT_LEN: usize = 16;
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

    /// From the stored secret alone (base64url, no padding; see [`LinkSecret::token`]).
    pub fn from_token(token: &str) -> Result<Self> {
        Ok(Self::from_bytes(unb64_array::<32>(token.trim())?))
    }

    /// The secret alone, as the household stores it. The link handed out is
    /// [`LinkSecret::fragment`], which adds the signing key's fingerprint.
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

    /// What goes after `#` in the link: the secret and the fingerprint of
    /// the key that signs the link's manifest. The fragment never reaches
    /// the server, so the server cannot swap the fingerprint.
    pub fn fragment(&self, vk: &LinkVerifyingKey) -> String {
        let mut b = Zeroizing::new(self.s.to_vec());
        b.extend_from_slice(&vk.fingerprint());
        b64(&b)
    }

    /// The opaque sticker hint for one thing (D-352): 12 base64url
    /// characters that a "Report a problem" sticker adds after the link's
    /// fragment (`#<fragment>.<hint>`). Derived from the link secret and the
    /// thing's id, so it means nothing without the link, says nothing about
    /// the thing, differs from link to link, and needs nothing stored: the
    /// household recomputes it to find the thing a report is about. The
    /// page only looks it up in the (encrypted, signed) manifest; it never
    /// derives it.
    pub fn thing_hint(&self, thing_id: &str) -> String {
        let key = self.k("housewright/v1/link/thing-hint");
        let mac = hmac_sha256(
            key.as_ref(),
            &transcript("housewright/v1/link/thing", &[thing_id.as_bytes()]),
        );
        b64(&mac[..9])
    }

    /// The secret and the signing key's fingerprint from a link's fragment.
    pub fn from_fragment(fragment: &str) -> Result<(Self, [u8; FINGERPRINT_LEN])> {
        let b = Zeroizing::new(unb64_array::<{ 32 + FINGERPRINT_LEN }>(fragment.trim())?);
        let mut s = [0u8; 32];
        s.copy_from_slice(&b[..32]);
        let mut fp = [0u8; FINGERPRINT_LEN];
        fp.copy_from_slice(&b[32..]);
        let secret = Self::from_bytes(s);
        s.zeroize();
        Ok((secret, fp))
    }

    /// Sign and encrypt a manifest. `version` must grow with every update
    /// of the link's manifest: the page refuses one lower than it has seen.
    pub fn seal_manifest(&self, sk: &LinkSigningKey, version: u64, json: &[u8]) -> Result<Vec<u8>> {
        let sig = sk.sign(&manifest_sig_message(&self.id, version, json));
        let mut inner = sk.public().bytes();
        inner.extend_from_slice(&version.to_be_bytes());
        inner.extend_from_slice(&sig);
        inner.extend_from_slice(json);
        self.seal_manifest_layer(&inner)
    }

    /// Only the encryption under the link secret, around any inner bytes:
    /// what anyone holding the link can do. It proves nothing; it exists
    /// so tests can build the forged manifests a hostile link holder could.
    #[doc(hidden)]
    pub fn seal_manifest_layer(&self, inner: &[u8]) -> Result<Vec<u8>> {
        let key = self.k("housewright/v1/link/content");
        let aad = transcript("housewright/v2/link/manifest", &[&self.id]);
        let nonce = random::<GCM_NONCE>()?;
        let mut out = MANIFEST_MAGIC.to_vec();
        out.extend_from_slice(&nonce);
        out.extend(gcm_seal(&key, &nonce, inner, &aad)?);
        Ok(out)
    }

    /// Open a manifest the way the page does: decrypt, then check that the
    /// signing key is the one whose fingerprint is in the link and that
    /// the signature verifies. Only then are the version and JSON returned.
    /// (Whether the version is new enough is the caller's to check.)
    pub fn open_manifest(
        &self,
        fingerprint: &[u8; FINGERPRINT_LEN],
        wire: &[u8],
    ) -> Result<(u64, Vec<u8>)> {
        let rest = wire
            .strip_prefix(MANIFEST_MAGIC.as_slice())
            .ok_or(CryptoError::Decrypt)?;
        if rest.len() < GCM_NONCE + 16 {
            return Err(CryptoError::Decrypt);
        }
        let (nonce, ct) = rest.split_at(GCM_NONCE);
        let key = self.k("housewright/v1/link/content");
        let aad = transcript("housewright/v2/link/manifest", &[&self.id]);
        let inner = gcm_open(&key, nonce, ct, &aad)?;
        if inner.len() < PK_LEN + 8 + SIG_LEN {
            return Err(CryptoError::Malformed("manifest too short".into()));
        }
        let (vk, rest) = inner.split_at(PK_LEN);
        let (version, rest) = rest.split_at(8);
        let (sig, json) = rest.split_at(SIG_LEN);
        let vk = LinkVerifyingKey::from_bytes(vk)?;
        if !bool::from(subtle::ConstantTimeEq::ct_eq(
            &vk.fingerprint()[..],
            &fingerprint[..],
        )) {
            return Err(CryptoError::Signature);
        }
        let version = u64::from_be_bytes(version.try_into().expect("8 bytes"));
        vk.verify(&manifest_sig_message(&self.id, version, json), sig)?;
        Ok((version, json.to_vec()))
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

fn manifest_sig_message(link_id: &[u8; 16], version: u64, json: &[u8]) -> Vec<u8> {
    transcript(
        "housewright/v1/link/manifest-sig",
        &[link_id, &version.to_be_bytes(), json],
    )
}

/// The key that signs a link's manifest (ECDSA on P-256 with SHA-256, which
/// every browser's Web Crypto verifies). Held only by household devices,
/// beside the link's private key; its fingerprint is in the link itself.
pub struct LinkSigningKey(SigningKey);

impl LinkSigningKey {
    pub fn generate() -> Result<Self> {
        Ok(Self(SigningKey::from(random_scalar()?)))
    }
    pub fn from_b64(s: &str) -> Result<Self> {
        let b = Zeroizing::new(unb64(s.trim())?);
        SecretKey::from_slice(&b)
            .map(|k| Self(SigningKey::from(k)))
            .map_err(|_| CryptoError::Malformed("bad link signing key".into()))
    }
    pub fn to_b64(&self) -> String {
        let b = Zeroizing::new(self.0.to_bytes().to_vec());
        b64(&b)
    }
    pub fn public(&self) -> LinkVerifyingKey {
        LinkVerifyingKey(*self.0.verifying_key())
    }
    /// A signature as Web Crypto writes and reads it: `r ‖ s`, 32 bytes
    /// each (not DER), with `s` always in the lower half of the group order
    /// (RFC 6979 nonces; the high-`s` twin is refused on both sides).
    pub fn sign(&self, msg: &[u8]) -> [u8; SIG_LEN] {
        let sig: Signature = self.0.sign(msg);
        sig.normalize_s().to_bytes().into()
    }
}

/// The public half of [`LinkSigningKey`] (inside each manifest).
pub struct LinkVerifyingKey(VerifyingKey);

impl LinkVerifyingKey {
    /// The 65-byte uncompressed point, as Web Crypto's `raw` export.
    pub fn bytes(&self) -> Vec<u8> {
        self.0.to_sec1_point(false).as_bytes().to_vec()
    }
    pub fn from_bytes(b: &[u8]) -> Result<Self> {
        if b.len() != PK_LEN || b[0] != 4 {
            return Err(CryptoError::Malformed("bad link signing key".into()));
        }
        VerifyingKey::from_sec1_bytes(b)
            .map(Self)
            .map_err(|_| CryptoError::Malformed("bad link signing key".into()))
    }
    /// What the link's fragment carries.
    pub fn fingerprint(&self) -> [u8; FINGERPRINT_LEN] {
        let d = sha256(&transcript(
            "housewright/v1/link/manifest-key",
            &[&self.bytes()],
        ));
        let mut fp = [0u8; FINGERPRINT_LEN];
        fp.copy_from_slice(&d[..FINGERPRINT_LEN]);
        fp
    }
    /// Check a raw `r ‖ s` signature. Refused: any length but 64, `r` or `s`
    /// zero or not below the group order, and `s` in the upper half (the
    /// page refuses the same).
    pub fn verify(&self, msg: &[u8], sig: &[u8]) -> Result<()> {
        let sig = Signature::from_slice(sig).map_err(|_| CryptoError::Signature)?;
        if sig.normalize_s() != sig {
            return Err(CryptoError::Signature);
        }
        self.0.verify(msg, &sig).map_err(|_| CryptoError::Signature)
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

    fn inner(vk: &[u8], version: u64, sig: &[u8], json: &[u8]) -> Vec<u8> {
        let mut v = vk.to_vec();
        v.extend_from_slice(&version.to_be_bytes());
        v.extend_from_slice(sig);
        v.extend_from_slice(json);
        v
    }

    #[test]
    fn thing_hints_are_short_opaque_and_per_link() {
        let a = LinkSecret::generate().unwrap();
        let b = LinkSecret::generate().unwrap();
        let id = "6f1c2d3e-0000-4000-8000-000000000001";
        let h = a.thing_hint(id);
        assert_eq!(h.len(), 12);
        assert!(
            h.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        );
        assert_eq!(h, a.thing_hint(id), "the same every time");
        assert_ne!(h, b.thing_hint(id), "another link, another hint");
        assert_ne!(h, a.thing_hint("6f1c2d3e-0000-4000-8000-000000000002"));
        assert!(!h.contains("6f1c"));
    }

    #[test]
    fn manifest_round_trip_and_tamper() {
        let s = LinkSecret::generate().unwrap();
        let sk = LinkSigningKey::generate().unwrap();
        let fp = sk.public().fingerprint();
        let w = s.seal_manifest(&sk, 7, b"{\"v\":1}").unwrap();
        assert_eq!(
            s.open_manifest(&fp, &w).unwrap(),
            (7, b"{\"v\":1}".to_vec())
        );
        let mut bad = w.clone();
        let n = bad.len() - 1;
        bad[n] ^= 1;
        assert!(s.open_manifest(&fp, &bad).is_err());
        let other = LinkSecret::generate().unwrap();
        assert!(other.open_manifest(&fp, &w).is_err());
        // The fragment carries the secret and the fingerprint.
        let (again, fp2) = LinkSecret::from_fragment(&s.fragment(&sk.public())).unwrap();
        assert_eq!(again.id, s.id);
        assert_eq!(fp2, fp);
        assert_eq!(again.open_manifest(&fp2, &w).unwrap().0, 7);
        assert!(LinkSecret::from_fragment(&s.token()).is_err());
        // Keys survive storage.
        let sk2 = LinkSigningKey::from_b64(&sk.to_b64()).unwrap();
        assert_eq!(sk2.public().bytes(), sk.public().bytes());
    }

    /// Review CR-2: someone holding the link (so the content key) and the
    /// server together cannot make the page accept their own manifest.
    #[test]
    fn a_link_holder_cannot_forge_a_manifest() {
        let s = LinkSecret::generate().unwrap();
        let sk = LinkSigningKey::generate().unwrap();
        let fp = sk.public().fingerprint();
        let json = br#"{"v":1,"pk":"household"}"#;
        // Another signing key, properly signed: wrong fingerprint.
        let mallory = LinkSigningKey::generate().unwrap();
        let forged = s
            .seal_manifest(&mallory, 9, br#"{"v":1,"pk":"mallory"}"#)
            .unwrap();
        assert_eq!(
            s.open_manifest(&fp, &forged).unwrap_err(),
            CryptoError::Signature
        );
        // The household's key and an old signature over other content.
        let msg = manifest_sig_message(&s.id, 9, json);
        let sig = sk.sign(&msg);
        let altered = s
            .seal_manifest_layer(&inner(
                &sk.public().bytes(),
                9,
                &sig,
                br#"{"v":1,"pk":"mallory"}"#,
            ))
            .unwrap();
        assert_eq!(
            s.open_manifest(&fp, &altered).unwrap_err(),
            CryptoError::Signature
        );
        // The genuine one, with the version changed.
        let bumped = s
            .seal_manifest_layer(&inner(&sk.public().bytes(), 10, &sig, json))
            .unwrap();
        assert_eq!(
            s.open_manifest(&fp, &bumped).unwrap_err(),
            CryptoError::Signature
        );
        // A signature made for another link.
        let other = LinkSecret::generate().unwrap();
        let moved = other.seal_manifest(&sk, 9, json).unwrap();
        let (_, json_b) = other.open_manifest(&fp, &moved).unwrap();
        let sig_other = sk.sign(&manifest_sig_message(&other.id, 9, &json_b));
        let moved = s
            .seal_manifest_layer(&inner(&sk.public().bytes(), 9, &sig_other, json))
            .unwrap();
        assert_eq!(
            s.open_manifest(&fp, &moved).unwrap_err(),
            CryptoError::Signature
        );
        // The genuine one opens.
        let good = s
            .seal_manifest_layer(&inner(&sk.public().bytes(), 9, &sig, json))
            .unwrap();
        assert_eq!(s.open_manifest(&fp, &good).unwrap(), (9, json.to_vec()));
    }

    /// Signatures are raw `r ‖ s`, low `s` only, as the page checks them.
    #[test]
    fn signatures_are_raw_low_s_and_strict() {
        let sk = LinkSigningKey::generate().unwrap();
        let vk = sk.public();
        for i in 0..32u8 {
            let msg = [i; 5];
            let sig = sk.sign(&msg);
            assert_eq!(sig.len(), 64);
            let parsed = Signature::from_slice(&sig).unwrap();
            assert_eq!(parsed.normalize_s(), parsed, "low s");
            vk.verify(&msg, &sig).unwrap();
            // The high-s twin is a valid ECDSA signature, and refused.
            let high = high_s(&sig);
            assert!(
                vk.0.verify(&msg, &Signature::from_slice(&high).unwrap())
                    .is_ok()
            );
            assert_eq!(vk.verify(&msg, &high).unwrap_err(), CryptoError::Signature);
        }
        let msg = b"m";
        let sig = sk.sign(msg);
        // DER, short, long, zero, and r or s at the group order.
        let der = Signature::from_slice(&sig).unwrap().to_der();
        assert!(vk.verify(msg, der.as_bytes()).is_err());
        assert!(vk.verify(msg, &sig[..63]).is_err());
        assert!(vk.verify(msg, &[sig.as_slice(), &[0]].concat()).is_err());
        assert!(vk.verify(msg, &[0u8; 64]).is_err());
        let mut at_n = sig;
        at_n[32..].copy_from_slice(&ORDER);
        assert!(vk.verify(msg, &at_n).is_err());
        let mut r_n = sig;
        r_n[..32].copy_from_slice(&ORDER);
        assert!(vk.verify(msg, &r_n).is_err());
        // Keys: only the 65-byte uncompressed form.
        let compressed = vk.0.to_sec1_point(true).as_bytes().to_vec();
        assert!(LinkVerifyingKey::from_bytes(&compressed).is_err());
        assert!(LinkVerifyingKey::from_bytes(&[4u8; 65]).is_err());
    }

    /// The P-256 group order, big-endian.
    const ORDER: [u8; 32] = [
        0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xbc, 0xe6, 0xfa, 0xad, 0xa7, 0x17, 0x9e, 0x84, 0xf3, 0xb9, 0xca, 0xc2, 0xfc, 0x63,
        0x25, 0x51,
    ];

    /// `r ‖ (n - s)`.
    fn high_s(sig: &[u8; 64]) -> [u8; 64] {
        let mut out = *sig;
        let mut borrow = 0i16;
        for i in (0..32).rev() {
            let d = i16::from(ORDER[i]) - i16::from(sig[32 + i]) - borrow;
            out[32 + i] = d.rem_euclid(256) as u8;
            borrow = i16::from(d < 0);
        }
        out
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
