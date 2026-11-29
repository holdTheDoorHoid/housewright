//! Web Push (Phase 11, D-215): message encryption (RFC 8291, `aes128gcm`
//! from RFC 8188) and the server's VAPID identity (RFC 8292).
//!
//! Built from the same audited-family primitives as the rest of
//! Housewright (`p256`, `hkdf`, `hmac`, `aes-gcm`); there is no web push
//! crate without an OpenSSL dependency. The encryption is checked against
//! RFC 8291's own example (Appendix A) in the tests below.
//!
//! The contentless option sends no payload at all (an empty body), so the
//! push service and this server's message carry nothing but "something is
//! due"; the service worker shows that sentence by itself.

use std::path::Path;

use aes_gcm::Aes128Gcm;
use aes_gcm::aead::{Aead, KeyInit, Payload};
use hkdf::Hkdf;
use housewright_crypto::encoding::{b64, unb64};
use p256::elliptic_curve::sec1::ToSec1Point as _;
use p256::{PublicKey, SecretKey};
use sha2::Sha256;

/// Record size written in the header (one record is ever used).
const RS: u32 = 4096;
/// Largest plaintext we send (a title and a little JSON).
pub const MAX_PAYLOAD: usize = 2048;

/// The server's VAPID key: an ECDSA P-256 key kept in the data folder
/// (`vapid-key`, 32 raw bytes, readable only by the server's user).
pub struct Vapid {
    secret: SecretKey,
    /// The uncompressed public key, base64url: what browsers subscribe with.
    pub public_b64: String,
}

impl Vapid {
    pub fn load_or_create(data_dir: &Path) -> Result<Self, String> {
        let p = data_dir.join("vapid-key");
        let secret = match std::fs::read(&p) {
            Ok(b) => SecretKey::from_slice(&b).map_err(|_| "vapid-key is damaged".to_string())?,
            Err(_) => {
                let k = random_secret()?;
                std::fs::write(&p, k.to_bytes()).map_err(|e| format!("vapid-key: {e}"))?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
                }
                k
            }
        };
        let public_b64 = b64(secret.public_key().to_sec1_point(false).as_bytes());
        Ok(Vapid { secret, public_b64 })
    }

    /// `Authorization: vapid t=<JWT>, k=<public key>` for one push service.
    pub fn authorization(
        &self,
        endpoint: &str,
        now_ms: u64,
        contact: &str,
    ) -> Result<String, String> {
        let u = url_origin(endpoint).ok_or("bad push endpoint")?;
        let header = b64(br#"{"typ":"JWT","alg":"ES256"}"#);
        let claims = serde_json::json!({
            "aud": u,
            "exp": now_ms / 1000 + 12 * 3600,
            "sub": format!("mailto:{contact}"),
        });
        let claims = b64(claims.to_string().as_bytes());
        let input = format!("{header}.{claims}");
        let sk = p256::ecdsa::SigningKey::from(&self.secret);
        let sig: p256::ecdsa::Signature =
            p256::ecdsa::signature::Signer::sign(&sk, input.as_bytes());
        Ok(format!(
            "vapid t={input}.{}, k={}",
            b64(&sig.to_bytes()),
            self.public_b64
        ))
    }
}

fn url_origin(endpoint: &str) -> Option<String> {
    // The parsed origin (review M1), never a split of the text.
    let u = url::Url::parse(endpoint).ok()?;
    (u.scheme() == "https" && u.host_str().is_some()).then(|| u.origin().ascii_serialization())
}

fn random_secret() -> Result<SecretKey, String> {
    for _ in 0..64 {
        let b = housewright_crypto::primitives::random_secret::<32>().map_err(|e| e.to_string())?;
        if let Ok(k) = SecretKey::from_slice(b.as_ref()) {
            return Ok(k);
        }
    }
    Err("random number generator failed".into())
}

/// Check a subscription's keys: an uncompressed P-256 point and a 16-byte
/// authentication secret.
pub fn check_keys(p256dh: &str, auth: &str) -> bool {
    let ok_point = unb64(p256dh)
        .ok()
        .is_some_and(|b| b.len() == 65 && b[0] == 4 && PublicKey::from_sec1_bytes(&b).is_ok());
    let ok_auth = unb64(auth).ok().is_some_and(|b| b.len() == 16);
    ok_point && ok_auth
}

/// Encrypt one push message (RFC 8291 section 3.4).
pub fn encrypt(p256dh: &str, auth: &str, plaintext: &[u8]) -> Result<Vec<u8>, String> {
    let salt = housewright_crypto::primitives::random::<16>().map_err(|e| e.to_string())?;
    encrypt_with(p256dh, auth, plaintext, &random_secret()?, &salt)
}

/// [`encrypt`] with a given sender key and salt (for the RFC's test vector).
pub fn encrypt_with(
    p256dh: &str,
    auth: &str,
    plaintext: &[u8],
    as_secret: &SecretKey,
    salt: &[u8; 16],
) -> Result<Vec<u8>, String> {
    if plaintext.len() > MAX_PAYLOAD {
        return Err("push message too long".into());
    }
    let ua_public = unb64(p256dh).map_err(|_| "bad p256dh")?;
    let auth = unb64(auth).map_err(|_| "bad auth")?;
    let ua = PublicKey::from_sec1_bytes(&ua_public).map_err(|_| "bad p256dh")?;
    let as_public = as_secret
        .public_key()
        .to_sec1_point(false)
        .as_bytes()
        .to_vec();
    let shared = p256::ecdh::diffie_hellman(as_secret.to_nonzero_scalar(), ua.as_affine());
    // IKM = HKDF(salt = auth, ikm = ecdh, info = "WebPush: info\0" || ua || as)
    let mut key_info = b"WebPush: info\0".to_vec();
    key_info.extend_from_slice(&ua_public);
    key_info.extend_from_slice(&as_public);
    let hk = Hkdf::<Sha256>::new(Some(&auth), shared.raw_secret_bytes().as_ref());
    let mut ikm = [0u8; 32];
    hk.expand(&key_info, &mut ikm).map_err(|_| "hkdf")?;
    let hk = Hkdf::<Sha256>::new(Some(salt), &ikm);
    let mut cek = [0u8; 16];
    let mut nonce = [0u8; 12];
    hk.expand(b"Content-Encoding: aes128gcm\0", &mut cek)
        .map_err(|_| "hkdf")?;
    hk.expand(b"Content-Encoding: nonce\0", &mut nonce)
        .map_err(|_| "hkdf")?;
    let mut padded = plaintext.to_vec();
    padded.push(2); // the last (and only) record's delimiter
    let c = Aes128Gcm::new((&cek).into());
    let ct = c
        .encrypt(
            (&nonce).into(),
            Payload {
                msg: &padded,
                aad: b"",
            },
        )
        .map_err(|_| "encrypt")?;
    let mut out = Vec::with_capacity(16 + 4 + 1 + 65 + ct.len());
    out.extend_from_slice(salt);
    out.extend_from_slice(&RS.to_be_bytes());
    out.push(as_public.len() as u8);
    out.extend_from_slice(&as_public);
    out.extend_from_slice(&ct);
    Ok(out)
}

/// The browser's side (tests only): decrypt a message with the user
/// agent's private key.
#[cfg(test)]
pub fn decrypt(ua_secret: &SecretKey, auth: &[u8], body: &[u8]) -> Result<Vec<u8>, String> {
    let salt = &body[..16];
    let idlen = body[20] as usize;
    let as_public = &body[21..21 + idlen];
    let ct = &body[21 + idlen..];
    let ua_public = ua_secret
        .public_key()
        .to_sec1_point(false)
        .as_bytes()
        .to_vec();
    let asp = PublicKey::from_sec1_bytes(as_public).map_err(|_| "bad key")?;
    let shared = p256::ecdh::diffie_hellman(ua_secret.to_nonzero_scalar(), asp.as_affine());
    let mut key_info = b"WebPush: info\0".to_vec();
    key_info.extend_from_slice(&ua_public);
    key_info.extend_from_slice(as_public);
    let hk = Hkdf::<Sha256>::new(Some(auth), shared.raw_secret_bytes().as_ref());
    let mut ikm = [0u8; 32];
    hk.expand(&key_info, &mut ikm).map_err(|_| "hkdf")?;
    let hk = Hkdf::<Sha256>::new(Some(salt), &ikm);
    let mut cek = [0u8; 16];
    let mut nonce = [0u8; 12];
    hk.expand(b"Content-Encoding: aes128gcm\0", &mut cek)
        .map_err(|_| "hkdf")?;
    hk.expand(b"Content-Encoding: nonce\0", &mut nonce)
        .map_err(|_| "hkdf")?;
    let c = Aes128Gcm::new((&cek).into());
    let mut pt = c
        .decrypt((&nonce).into(), Payload { msg: ct, aad: b"" })
        .map_err(|_| "decrypt")?;
    while pt.last() == Some(&0) {
        pt.pop();
    }
    if pt.pop() != Some(2) {
        return Err("bad padding".into());
    }
    Ok(pt)
}

#[cfg(test)]
mod tests {
    use super::*;

    // RFC 8291, Appendix A.
    const PLAINTEXT: &[u8] = b"When I grow up, I want to be a watermelon";
    const AS_PRIVATE: &str = "yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw";
    const UA_PRIVATE: &str = "q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94";
    const UA_PUBLIC: &str =
        "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
    const AUTH: &str = "BTBZMqHH6r4Tts7J_aSIgg";
    const SALT: &str = "DGv6ra1nlYgDCS1FRnbzlw";
    const BODY: &str = "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN";

    #[test]
    fn rfc8291_example() {
        let as_secret = SecretKey::from_slice(&unb64(AS_PRIVATE).unwrap()).unwrap();
        let salt: [u8; 16] = unb64(SALT).unwrap().try_into().unwrap();
        let body = encrypt_with(UA_PUBLIC, AUTH, PLAINTEXT, &as_secret, &salt).unwrap();
        assert_eq!(b64(&body), BODY);
        let ua = SecretKey::from_slice(&unb64(UA_PRIVATE).unwrap()).unwrap();
        assert_eq!(
            decrypt(&ua, &unb64(AUTH).unwrap(), &unb64(BODY).unwrap()).unwrap(),
            PLAINTEXT
        );
    }

    #[test]
    fn round_trip_and_keys() {
        let ua = random_secret().unwrap();
        let p = b64(ua.public_key().to_sec1_point(false).as_bytes());
        let auth = b64(&[9u8; 16]);
        assert!(check_keys(&p, &auth));
        assert!(!check_keys("AAAA", &auth));
        assert!(!check_keys(&p, "AAAA"));
        let body = encrypt(&p, &auth, b"{\"title\":\"Test the smoke alarms\"}").unwrap();
        assert_eq!(
            decrypt(&ua, &[9u8; 16], &body).unwrap(),
            b"{\"title\":\"Test the smoke alarms\"}"
        );
        assert!(encrypt(&p, &auth, &vec![0u8; MAX_PAYLOAD + 1]).is_err());
    }

    #[test]
    fn vapid_header_verifies() {
        let dir = std::env::temp_dir().join(format!("hw-vapid-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let v = Vapid::load_or_create(&dir).unwrap();
        let again = Vapid::load_or_create(&dir).unwrap();
        assert_eq!(v.public_b64, again.public_b64, "kept across restarts");
        let h = v
            .authorization(
                "https://fcm.googleapis.com/fcm/send/abc",
                1_800_000_000_000,
                "ops@example.org",
            )
            .unwrap();
        let t = h.strip_prefix("vapid t=").unwrap();
        let (jwt, k) = t.split_once(", k=").unwrap();
        assert_eq!(k, v.public_b64);
        let (input, sig) = jwt.rsplit_once('.').unwrap();
        let claims: serde_json::Value =
            serde_json::from_slice(&unb64(input.split('.').nth(1).unwrap()).unwrap()).unwrap();
        assert_eq!(claims["aud"], "https://fcm.googleapis.com");
        let vk = p256::ecdsa::VerifyingKey::from_sec1_bytes(&unb64(k).unwrap()).unwrap();
        let sig = p256::ecdsa::Signature::from_slice(&unb64(sig).unwrap()).unwrap();
        p256::ecdsa::signature::Verifier::verify(&vk, input.as_bytes(), &sig).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
