//! Fixed link vectors shared with the browser's copy of the link
//! cryptography (`crates/server/page/link-crypto.js`, checked by
//! `app/src/lib/link-crypto.test.ts`). The file is made once by this test
//! (or again with `HW_WRITE_LINK_VECTORS=1`); every run checks that Rust
//! still opens it, so the two sides cannot drift apart silently.
//!
//! It also holds forged manifests (review CR-2, CR-3) that both sides must
//! refuse: one signed by another key, one with the household's key but a
//! lower version, one whose `pk` was changed after signing, and one whose
//! signature is the valid high-`s` twin.

use housewright_crypto::encoding::{b64, unb64};
use housewright_crypto::link::{
    LinkKey, LinkSecret, LinkSigningKey, LinkVerifyingKey, ReplySecret, id16, new_id16,
};
use serde_json::{Value, json};

const PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/link-vectors.json"
);

/// The P-256 group order, big-endian.
const ORDER: [u8; 32] = [
    0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0xbc, 0xe6, 0xfa, 0xad, 0xa7, 0x17, 0x9e, 0x84, 0xf3, 0xb9, 0xca, 0xc2, 0xfc, 0x63, 0x25, 0x51,
];

fn inner(vk: &[u8], version: u64, sig: &[u8], json: &[u8]) -> Vec<u8> {
    [vk, &version.to_be_bytes(), sig, json].concat()
}

/// `r ‖ (n - s)`: the same signature with the other `s`.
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

fn sig_message(link_id: &[u8; 16], version: u64, json: &[u8]) -> Vec<u8> {
    housewright_crypto::primitives::transcript(
        "housewright/v1/link/manifest-sig",
        &[link_id, &version.to_be_bytes(), json],
    )
}

fn make() -> Value {
    let s = LinkSecret::generate().unwrap();
    let key = LinkKey::generate().unwrap();
    let sk = LinkSigningKey::generate().unwrap();
    let pk = key.public().bytes();
    let manifest_s = format!(
        r#"{{"v":1,"kind":"report","title":"12 Oak Street","areas":["Kitchen"],"emergency":[["Landlord","215-555-0100"]],"pk":"{}","expires_ms":1}}"#,
        key.public().to_b64()
    );
    let manifest = manifest_s.as_bytes();
    let version = 5u64;
    // Forgeries: a hostile link holder with the server's help.
    let mallory = LinkKey::generate().unwrap();
    let mallory_sk = LinkSigningKey::generate().unwrap();
    let altered = manifest_s.replace(&key.public().to_b64(), &mallory.public().to_b64());
    let sig = sk.sign(&sig_message(&s.id, version, manifest));
    let vk = sk.public().bytes();
    let rid = new_id16().unwrap();
    let sub = br#"{"v":1,"kind":"report","text":"The tap drips","reply":"r"}"#;
    let reply = ReplySecret::generate().unwrap();
    let reply_id = new_id16().unwrap();
    let rmsg = br#"{"v":1,"at_ms":1,"status":"seen","status_label":"Seen","text":"On our way"}"#;
    json!({
        "token": s.token(),
        "id_hex": s.id_hex(),
        "server_token": s.server_token(),
        "fragment": s.fragment(&sk.public()),
        "manifest": b64(&s.seal_manifest(&sk, version, manifest).unwrap()),
        "manifest_plain": manifest_s,
        "manifest_version": version,
        "signing_public": b64(&vk),
        "manifest_newer": b64(&s.seal_manifest(&sk, version + 1, manifest).unwrap()),
        "forged_other_key": b64(&s.seal_manifest(&mallory_sk, version + 1, altered.as_bytes()).unwrap()),
        "forged_lower_version": b64(&s.seal_manifest(&sk, version - 1, manifest).unwrap()),
        "forged_altered_pk": b64(&s.seal_manifest_layer(&inner(&vk, version, &sig, altered.as_bytes())).unwrap()),
        "forged_high_s": b64(&s.seal_manifest_layer(&inner(&vk, version, &high_s(&sig), manifest)).unwrap()),
        "pk": key.public().to_b64(),
        "jwk": {"kty": "EC", "crv": "P-256", "d": key.to_b64(), "x": b64(&pk[1..33]), "y": b64(&pk[33..65])},
        "report_id": rid,
        "submission": b64(&s.seal_submission(&key.public(), &id16(&rid).unwrap(), sub).unwrap()),
        "submission_plain": String::from_utf8(sub.to_vec()).unwrap(),
        "reply_secret": reply.to_b64(),
        "report_token": reply.report_token(&s.id, &id16(&rid).unwrap()),
        "report_token_hash": reply.report_token_hash(&s.id, &id16(&rid).unwrap()),
        "reply_id": reply_id,
        "reply": b64(&reply.seal_reply(&s.id, &id16(&rid).unwrap(), &id16(&reply_id).unwrap(), rmsg).unwrap()),
        "reply_plain": String::from_utf8(rmsg.to_vec()).unwrap(),
    })
}

#[test]
fn the_shared_vectors_open_in_rust() {
    if std::env::var_os("HW_WRITE_LINK_VECTORS").is_some() || !std::path::Path::new(PATH).exists() {
        std::fs::write(PATH, serde_json::to_string_pretty(&make()).unwrap() + "\n").unwrap();
    }
    let v: Value = serde_json::from_str(&std::fs::read_to_string(PATH).unwrap()).unwrap();
    let t = |k: &str| v[k].as_str().unwrap().to_string();
    let s = LinkSecret::from_token(&t("token")).unwrap();
    assert_eq!(s.id_hex(), t("id_hex"));
    assert_eq!(s.server_token(), t("server_token"));
    let (s2, fp) = LinkSecret::from_fragment(&t("fragment")).unwrap();
    assert_eq!(s2.id, s.id);
    let vk = LinkVerifyingKey::from_bytes(&unb64(&t("signing_public")).unwrap()).unwrap();
    assert_eq!(vk.fingerprint(), fp);
    let open = |k: &str| s.open_manifest(&fp, &unb64(&t(k)).unwrap());
    let version = v["manifest_version"].as_u64().unwrap();
    assert_eq!(
        open("manifest").unwrap(),
        (version, t("manifest_plain").into_bytes())
    );
    assert_eq!(open("manifest_newer").unwrap().0, version + 1);
    // The forgeries: refused by the signature check.
    assert!(open("forged_other_key").is_err());
    assert!(open("forged_altered_pk").is_err());
    assert!(open("forged_high_s").is_err());
    // A genuine older one opens; the version is what the page compares.
    assert_eq!(open("forged_lower_version").unwrap().0, version - 1);
    let key = LinkKey::from_b64(v["jwk"]["d"].as_str().unwrap()).unwrap();
    assert_eq!(key.public().to_b64(), t("pk"));
    let rid = id16(&t("report_id")).unwrap();
    assert_eq!(
        s.open_submission(&key, &rid, &unb64(&t("submission")).unwrap())
            .unwrap(),
        t("submission_plain").as_bytes()
    );
    let r = ReplySecret::from_b64(&t("reply_secret")).unwrap();
    assert_eq!(r.report_token(&s.id, &rid), t("report_token"));
    assert_eq!(
        r.open_reply(
            &s.id,
            &rid,
            &id16(&t("reply_id")).unwrap(),
            &unb64(&t("reply")).unwrap()
        )
        .unwrap(),
        t("reply_plain").as_bytes()
    );
}
