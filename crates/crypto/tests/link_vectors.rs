//! Fixed link vectors shared with the browser's copy of the link
//! cryptography (`crates/server/page/link-crypto.js`, checked by
//! `app/src/lib/link-crypto.test.ts`). The file is made once by this test
//! (or again with `HW_WRITE_LINK_VECTORS=1`); every run checks that Rust
//! still opens it, so the two sides cannot drift apart silently.

use housewright_crypto::encoding::{b64, unb64};
use housewright_crypto::link::{LinkKey, LinkSecret, ReplySecret, id16, new_id16};
use serde_json::{Value, json};

const PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/link-vectors.json"
);

fn make() -> Value {
    let s = LinkSecret::generate().unwrap();
    let key = LinkKey::generate().unwrap();
    let pk = key.public().bytes();
    let manifest = br#"{"v":1,"kind":"report","title":"12 Oak Street","areas":["Kitchen"],"pk":"x","expires_ms":1}"#;
    let rid = new_id16().unwrap();
    let sub = br#"{"v":1,"kind":"report","text":"The tap drips","reply":"r"}"#;
    let reply = ReplySecret::generate().unwrap();
    let reply_id = new_id16().unwrap();
    let rmsg = br#"{"v":1,"at_ms":1,"status":"seen","status_label":"Seen","text":"On our way"}"#;
    json!({
        "token": s.token(),
        "id_hex": s.id_hex(),
        "server_token": s.server_token(),
        "manifest": b64(&s.seal_manifest(manifest).unwrap()),
        "manifest_plain": String::from_utf8(manifest.to_vec()).unwrap(),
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
    assert_eq!(
        s.open_manifest(&unb64(&t("manifest")).unwrap()).unwrap(),
        t("manifest_plain").as_bytes()
    );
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
