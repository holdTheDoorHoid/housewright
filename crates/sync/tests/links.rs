//! Report and job links on the server (Phase 12, D-180): what the server
//! keeps (ciphertext only), who may do what, expiry and revocation,
//! quotas and sizes, and replies readable only with the report's token.

mod common;

use common::*;
use housewright_core::store::WallClock;
use housewright_crypto::encoding::{b64, unb64};
use housewright_crypto::link::{LinkKey, LinkSecret, LinkSigningKey, ReplySecret, id16, new_id16};
use housewright_crypto::wire::{CreateLink, Inbox, LinkView, PostReply, ReplyList};
use housewright_sync::{HttpRequest, HttpResponse};

const DAY: u64 = 24 * 3600 * 1000;

fn public(
    lab: &Lab,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> HttpResponse {
    let app = lab.app.lock().unwrap().clone();
    send_to(
        &lab.rt,
        &app,
        HttpRequest {
            method: method.into(),
            url: format!("{URL}{path}"),
            headers: headers
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .chain([("content-type".to_string(), "application/json".to_string())])
                .collect(),
            body,
        },
    )
    .unwrap()
}

struct TestLink {
    secret: LinkSecret,
    key: LinkKey,
    signing: LinkSigningKey,
}

fn owner(lab: &Lab) -> Device {
    let mut a = lab.device("Ana");
    a.init("Ana");
    a.setup();
    a
}

fn make_link(lab: &Lab, d: &mut Device, kind: &str, days: u64) -> TestLink {
    let secret = LinkSecret::generate().unwrap();
    let key = LinkKey::generate().unwrap();
    let manifest = format!(
        r#"{{"v":1,"kind":"{kind}","title":"12 Oak Street","areas":["Kitchen"],"pk":"{}","expires_ms":0}}"#,
        key.public().to_b64()
    );
    let signing = LinkSigningKey::generate().unwrap();
    let sealed = secret
        .seal_manifest(&signing, 1, manifest.as_bytes())
        .unwrap();
    d.client
        .link_create(
            &d.store,
            &CreateLink {
                id: secret.id_hex(),
                kind: kind.into(),
                token_hash: secret.server_token_hash(),
                expires_ms: lab.clock.now_ms() + days * DAY,
                manifest: b64(&sealed),
            },
        )
        .unwrap();
    TestLink {
        secret,
        key,
        signing,
    }
}

fn submission(l: &TestLink, text: &str, reply: &ReplySecret) -> (String, Vec<u8>) {
    let rid = new_id16().unwrap();
    let json = format!(
        r#"{{"v":1,"kind":"report","text":"{text}","name":"Zed Q. Tenant","contact":"555-0199-7788","reply":"{}"}}"#,
        reply.to_b64()
    );
    let wire = l
        .secret
        .seal_submission(&l.key.public(), &id16(&rid).unwrap(), json.as_bytes())
        .unwrap();
    let rid_b = id16(&rid).unwrap();
    let body = serde_json::json!({
        "report_id": rid,
        "report_token_hash": reply.report_token_hash(&l.secret.id, &rid_b),
        "body": b64(&wire),
    });
    (rid, serde_json::to_vec(&body).unwrap())
}

fn send(lab: &Lab, l: &TestLink, body: Vec<u8>) -> HttpResponse {
    let token = l.secret.server_token();
    public(
        lab,
        "POST",
        &format!("/v1/l/{}/reports", l.secret.id_hex()),
        &[("hw-link-token", &token)],
        body,
    )
}

fn view(lab: &Lab, l: &TestLink, token: &str) -> HttpResponse {
    public(
        lab,
        "GET",
        &format!("/v1/l/{}", l.secret.id_hex()),
        &[("hw-link-token", token)],
        vec![],
    )
}

#[test]
fn the_server_keeps_only_ciphertext_and_serves_only_link_holders() {
    let lab = Lab::new("links-plain");
    let mut a = owner(&lab);
    let l = make_link(&lab, &mut a, "report", 30);

    // The page opens the manifest with the token from the fragment.
    let r = view(&lab, &l, &l.secret.server_token());
    assert_eq!(r.status, 200);
    let v: LinkView = serde_json::from_slice(&r.body).unwrap();
    let (version, m) = l
        .secret
        .open_manifest(
            &l.signing.public().fingerprint(),
            &unb64(&v.manifest).unwrap(),
        )
        .unwrap();
    assert_eq!(version, 1);
    assert!(String::from_utf8(m).unwrap().contains("12 Oak Street"));
    // A wrong token and an unknown link look the same.
    let other = LinkSecret::generate().unwrap();
    assert_eq!(view(&lab, &l, &other.server_token()).status, 404);
    assert_eq!(view(&lab, &l, "").status, 404);
    let unknown = public(
        &lab,
        "GET",
        &format!("/v1/l/{}", other.id_hex()),
        &[("hw-link-token", &other.server_token())],
        vec![],
    );
    assert_eq!(unknown.status, 404);

    let reply = ReplySecret::generate().unwrap();
    let (rid, body) = submission(&l, "MARKER-TENANT-TEXT the sink leaks", &reply);
    assert_eq!(send(&lab, &l, body.clone()).status, 201);
    // The same report twice is refused, not stored twice.
    assert_eq!(send(&lab, &l, body).status, 409);

    // Only ciphertext on disk: no text, no name, no contact, no secret,
    // no server token, no manifest words.
    let disk = lab.server_bytes();
    let has = |needle: &str| disk.windows(needle.len()).any(|w| w == needle.as_bytes());
    for needle in [
        "MARKER-TENANT-TEXT",
        "Zed Q. Tenant",
        "555-0199-7788",
        "12 Oak Street",
        &l.secret.token(),
        &l.secret.fragment(&l.signing.public()),
        &l.secret.server_token(),
        &reply.to_b64(),
    ] {
        assert!(!has(needle), "server stored {needle}");
    }

    // The household fetches and opens it.
    let inbox: Inbox = a.client.link_inbox(&a.store, 0).unwrap();
    assert_eq!(inbox.items.len(), 1);
    let item = &inbox.items[0];
    assert_eq!(item.report_id, rid);
    let plain = l
        .secret
        .open_submission(&l.key, &id16(&rid).unwrap(), &unb64(&item.body).unwrap())
        .unwrap();
    assert!(
        String::from_utf8(plain)
            .unwrap()
            .contains("MARKER-TENANT-TEXT")
    );
    // Nothing after the cursor.
    assert!(
        a.client
            .link_inbox(&a.store, item.seq)
            .unwrap()
            .items
            .is_empty()
    );
}

#[test]
fn stopped_and_expired_links_are_refused() {
    let lab = Lab::new("links-revoke");
    let mut a = owner(&lab);
    let l = make_link(&lab, &mut a, "report", 30);
    let reply = ReplySecret::generate().unwrap();
    let (rid, body) = submission(&l, "before", &reply);
    assert_eq!(send(&lab, &l, body).status, 201);
    a.client.link_revoke(&a.store, &l.secret.id_hex()).unwrap();
    assert_eq!(view(&lab, &l, &l.secret.server_token()).status, 410);
    let (_, body) = submission(&l, "after", &reply);
    assert_eq!(send(&lab, &l, body).status, 410);
    let rt = reply.report_token(&l.secret.id, &id16(&rid).unwrap());
    let st = l.secret.server_token();
    let r = public(
        &lab,
        "GET",
        &format!("/v1/l/{}/reports/{rid}", l.secret.id_hex()),
        &[("hw-link-token", &st), ("hw-report-token", &rt)],
        vec![],
    );
    assert_eq!(r.status, 410);
    // The manifest is gone from the server at once.
    let n: i64 = lab
        .server_db()
        .query_row(
            "SELECT COUNT(*) FROM links WHERE manifest IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 0);
    // What arrived before is still there for the household.
    assert_eq!(a.client.link_inbox(&a.store, 0).unwrap().items.len(), 1);

    // Expiry.
    let l2 = make_link(&lab, &mut a, "report", 1);
    assert_eq!(view(&lab, &l2, &l2.secret.server_token()).status, 200);
    lab.clock.advance(DAY + 1000);
    a.clock.advance(0);
    assert_eq!(view(&lab, &l2, &l2.secret.server_token()).status, 410);
    let (_, body) = submission(&l2, "late", &reply);
    assert_eq!(send(&lab, &l2, body).status, 410);
    // A link cannot be made to run for more than 400 days.
    let s = LinkSecret::generate().unwrap();
    let e = a.client.link_create(
        &a.store,
        &CreateLink {
            id: s.id_hex(),
            kind: "report".into(),
            token_hash: s.server_token_hash(),
            expires_ms: lab.clock.now_ms() + 401 * DAY,
            manifest: b64(b"HWM1xxxxxxxxxxxxxxxxxxxxxxxxxxxx"),
        },
    );
    assert!(e.is_err());
}

#[test]
fn quotas_and_sizes_are_enforced() {
    let lab = Lab::new("links-quota");
    let mut a = owner(&lab);
    let l = make_link(&lab, &mut a, "report", 30);
    let reply = ReplySecret::generate().unwrap();
    for i in 0..10 {
        let (_, body) = submission(&l, &format!("report {i}"), &reply);
        assert_eq!(send(&lab, &l, body).status, 201, "report {i}");
    }
    // The eleventh straight away: the sender's address is over its limit.
    let (_, body) = submission(&l, "eleven", &reply);
    let r = send(&lab, &l, body.clone());
    assert_eq!(r.status, 429);
    assert!(String::from_utf8_lossy(&r.body).contains("rate_limited"));
    // A few minutes later the address may send again, but the link has
    // had its ten for the day.
    lab.clock.advance(5 * 60_000);
    let r = send(&lab, &l, body.clone());
    assert_eq!(r.status, 429);
    assert!(String::from_utf8_lossy(&r.body).contains("link_quota"));
    // The next day it takes reports again.
    lab.clock.advance(DAY);
    assert_eq!(send(&lab, &l, body).status, 201);

    // Too large, and not a submission at all.
    lab.clock.advance(60 * 60_000);
    let huge = serde_json::to_vec(&serde_json::json!({
        "report_id": new_id16().unwrap(),
        "report_token_hash": b64(&[0u8; 32]),
        "body": b64(&vec![7u8; 3_400_000]),
    }))
    .unwrap();
    assert_eq!(send(&lab, &l, huge).status, 413);
    let junk = serde_json::to_vec(&serde_json::json!({
        "report_id": new_id16().unwrap(),
        "report_token_hash": b64(&[0u8; 32]),
        "body": b64(&[1u8; 400]),
    }))
    .unwrap();
    assert_eq!(send(&lab, &l, junk).status, 400);
}

#[test]
fn replies_need_the_report_token() {
    let lab = Lab::new("links-replies");
    let mut a = owner(&lab);
    let l = make_link(&lab, &mut a, "report", 30);
    let reply = ReplySecret::generate().unwrap();
    let (rid, body) = submission(&l, "the heat is off", &reply);
    assert_eq!(send(&lab, &l, body).status, 201);
    let rid_b = id16(&rid).unwrap();
    let reply_id = new_id16().unwrap();
    let ct = reply
        .seal_reply(
            &l.secret.id,
            &rid_b,
            &id16(&reply_id).unwrap(),
            br#"{"v":1,"at_ms":1,"text":"On our way"}"#,
        )
        .unwrap();
    let post = PostReply {
        report_id: rid.clone(),
        reply_id: reply_id.clone(),
        body: b64(&ct),
    };
    a.client
        .link_reply(&a.store, &l.secret.id_hex(), &post)
        .unwrap();
    // Twice is kept once.
    a.client
        .link_reply(&a.store, &l.secret.id_hex(), &post)
        .unwrap();
    let st = l.secret.server_token();
    let get = |rt: &str, report: &str| {
        public(
            &lab,
            "GET",
            &format!("/v1/l/{}/reports/{report}", l.secret.id_hex()),
            &[("hw-link-token", &st), ("hw-report-token", rt)],
            vec![],
        )
    };
    let r = get(&reply.report_token(&l.secret.id, &rid_b), &rid);
    assert_eq!(r.status, 200);
    let list: ReplyList = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(list.replies.len(), 1);
    let pt = reply
        .open_reply(
            &l.secret.id,
            &rid_b,
            &id16(&list.replies[0].reply_id).unwrap(),
            &unb64(&list.replies[0].body).unwrap(),
        )
        .unwrap();
    assert!(String::from_utf8(pt).unwrap().contains("On our way"));
    // Another sender's token, or another report: nothing.
    let other = ReplySecret::generate().unwrap();
    assert_eq!(
        get(&other.report_token(&l.secret.id, &rid_b), &rid).status,
        404
    );
    assert_eq!(
        get(
            &reply.report_token(&l.secret.id, &rid_b),
            &new_id16().unwrap()
        )
        .status,
        404
    );
    // A reply to a report that does not exist is refused.
    let e = a.client.link_reply(
        &a.store,
        &l.secret.id_hex(),
        &PostReply {
            report_id: new_id16().unwrap(),
            reply_id: new_id16().unwrap(),
            body: b64(&ct),
        },
    );
    assert!(e.is_err());
}

#[test]
fn another_household_cannot_touch_these_links() {
    let lab = Lab::new("links-other");
    let mut a = owner(&lab);
    let l = make_link(&lab, &mut a, "report", 30);
    let reply = ReplySecret::generate().unwrap();
    let (_, body) = submission(&l, "private", &reply);
    assert_eq!(send(&lab, &l, body).status, 201);
    let mut b = lab.device("Bo");
    b.init("Bo");
    b.setup();
    // Its own inbox has nothing of A's.
    assert!(b.client.link_inbox(&b.store, 0).unwrap().items.is_empty());
    // It cannot stop, change or answer A's link.
    assert!(b.client.link_revoke(&b.store, &l.secret.id_hex()).is_err());
    assert!(
        b.client
            .link_reply(
                &b.store,
                &l.secret.id_hex(),
                &PostReply {
                    report_id: new_id16().unwrap(),
                    reply_id: new_id16().unwrap(),
                    body: b64(b"HWR1"),
                },
            )
            .is_err()
    );
    assert_eq!(view(&lab, &l, &l.secret.server_token()).status, 200);
    // Unsigned requests to the household routes are refused.
    let r = public(
        &lab,
        "GET",
        "/v1/s/00000000000000000000000000000000/links/inbox",
        &[],
        vec![],
    );
    assert!(r.status == 401 || r.status == 404, "{}", r.status);
}

#[test]
fn the_page_is_served_with_a_strict_policy() {
    let lab = Lab::new("links-page");
    for path in ["/l/", "/l/report.js", "/l/link-crypto.js", "/l/report.css"] {
        let r = public(&lab, "GET", path, &[], vec![]);
        assert_eq!(r.status, 200, "{path}");
        let csp = r.header("content-security-policy").unwrap();
        assert!(csp.contains("script-src 'self'") && csp.contains("default-src 'none'"));
        assert!(!csp.contains("unsafe"));
        assert_eq!(r.header("x-content-type-options"), Some("nosniff"));
        assert_eq!(r.header("referrer-policy"), Some("no-referrer"));
    }
    let html = String::from_utf8(public(&lab, "GET", "/l/", &[], vec![]).body).unwrap();
    // No inline script, no inline handlers.
    assert!(!html.contains("<script>") && !html.contains("onclick") && !html.contains("onload"));
    for path in ["/l/report.js", "/l/link-crypto.js"] {
        let js = String::from_utf8(public(&lab, "GET", path, &[], vec![]).body).unwrap();
        assert!(
            !js.contains("innerHTML")
                && !js.contains("outerHTML")
                && !js.contains("insertAdjacentHTML")
                && !js.contains("eval(")
                && !js.contains("new Function")
                && !js.contains("document.write"),
            "{path}"
        );
    }
}

#[test]
fn link_ids_must_be_lowercase_hex() {
    // Review CR-8 follow-up: one spelling per id, as everywhere else.
    let lab = Lab::new("links-ids");
    let mut a = owner(&lab);
    let l = make_link(&lab, &mut a, "report", 30);
    let upper = l.secret.id_hex().to_uppercase();
    let e = a.client.link_revoke(&a.store, &upper).unwrap_err();
    assert!(e.to_string().contains("bad link id"), "{e}");
    assert!(a.client.link_revoke(&a.store, "0g").is_err());
    // The lowercase one works.
    a.client.link_revoke(&a.store, &l.secret.id_hex()).unwrap();
}

#[test]
fn junk_requests_cannot_block_link_holders() {
    // M1 of the Phase 12 review: requests to unknown links or with wrong
    // tokens spend only their own budget, and their bodies are not read.
    let lab = Lab::new("links-junk");
    let mut a = owner(&lab);
    let l = make_link(&lab, &mut a, "report", 30);
    let other = LinkSecret::generate().unwrap();
    let mut limited = 0;
    for i in 0..300 {
        let id = if i % 2 == 0 {
            other.id_hex()
        } else {
            l.secret.id_hex()
        };
        let r = public(
            &lab,
            if i % 3 == 0 { "GET" } else { "POST" },
            &format!("/v1/l/{id}{}", if i % 3 == 0 { "" } else { "/reports" }),
            &[("hw-link-token", &other.server_token())],
            b"{}".to_vec(),
        );
        assert!(r.status == 404 || r.status == 429, "{}", r.status);
        if r.status == 429 {
            limited += 1;
        }
    }
    assert!(limited > 200, "junk is rate limited ({limited})");
    // The real link holder, from the same address, is not affected.
    assert_eq!(view(&lab, &l, &l.secret.server_token()).status, 200);
    let reply = ReplySecret::generate().unwrap();
    let (_, body) = submission(&l, "still works", &reply);
    assert_eq!(send(&lab, &l, body).status, 201);
    // A huge body with a wrong token is refused for the token, not read.
    lab.clock.advance(10 * 60_000);
    let r = public(
        &lab,
        "POST",
        &format!("/v1/l/{}/reports", l.secret.id_hex()),
        &[("hw-link-token", &other.server_token())],
        vec![b'x'; 6_000_000],
    );
    assert_eq!(r.status, 404);
}

#[test]
fn link_data_has_its_own_quota_and_acknowledging_frees_it() {
    // M2: a link fills only the links' quota, never the sync quota, and
    // the household frees it by acknowledging what it imported.
    let lab = Lab::new("links-quota-own");
    lab.link_quota
        .store(40_000, std::sync::atomic::Ordering::SeqCst);
    lab.restart();
    let mut a = owner(&lab);
    let l = make_link(&lab, &mut a, "report", 30);
    let reply = ReplySecret::generate().unwrap();
    let big = "x".repeat(9_000);
    let mut sent = 0;
    let mut full = false;
    for _ in 0..8 {
        let (_, body) = submission(&l, &big, &reply);
        let r = send(&lab, &l, body);
        if r.status == 201 {
            sent += 1;
        } else {
            assert_eq!(r.status, 507);
            assert!(String::from_utf8_lossy(&r.body).contains("link_quota"));
            full = true;
            break;
        }
    }
    assert!(full && sent >= 2, "sent {sent}");
    // The household's own sync is untouched.
    a.room(1, "Kitchen");
    a.sync();
    // Acknowledge everything imported: the space comes back, and the
    // inbox no longer offers those reports.
    let inbox = a.client.link_inbox(&a.store, 0).unwrap();
    assert_eq!(inbox.items.len(), sent);
    for item in &inbox.items {
        a.client
            .link_ack(&a.store, &item.link_id, &item.report_id)
            .unwrap();
    }
    assert!(a.client.link_inbox(&a.store, 0).unwrap().items.is_empty());
    let (_, body) = submission(&l, &big, &reply);
    assert_eq!(send(&lab, &l, body).status, 201);
    // An acknowledged report's sender can still read replies.
    let left: i64 = lab
        .server_db()
        .query_row(
            "SELECT COUNT(*) FROM link_reports WHERE acked = 1 AND length(body) = 0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(left as usize, sent);
    // Another household cannot acknowledge (drop) A's reports.
    let mut b = lab.device("Bo");
    b.init("Bo");
    b.setup();
    assert!(
        b.client
            .link_ack(&b.store, &l.secret.id_hex(), &new_id16().unwrap())
            .is_err()
    );
}

#[test]
fn one_link_has_its_own_ceiling_on_reads_and_a_stopped_link_never_sees_junk_limits() {
    // Pass 2, P2 and P7.
    let lab = Lab::new("links-per-link");
    lab.behind_proxy
        .store(true, std::sync::atomic::Ordering::SeqCst);
    lab.restart();
    let mut a = owner(&lab);
    let l = make_link(&lab, &mut a, "report", 30);
    let st = l.secret.server_token();
    let view_from = |ip: &str| {
        public(
            &lab,
            "GET",
            &format!("/v1/l/{}", l.secret.id_hex()),
            &[("hw-link-token", &st), ("x-forwarded-for", ip)],
            vec![],
        )
        .status
    };
    // Many addresses, one link: 120 page loads, then the link's own ceiling.
    let mut ok = 0;
    for i in 0..130 {
        if view_from(&format!("2001:db8:0:{i:x}::1")) == 200 {
            ok += 1;
        }
    }
    assert_eq!(ok, 120);
    // Another link is not affected.
    let l2 = make_link(&lab, &mut a, "report", 30);
    let r = public(
        &lab,
        "GET",
        &format!("/v1/l/{}", l2.secret.id_hex()),
        &[
            ("hw-link-token", &l2.secret.server_token()),
            ("x-forwarded-for", "2001:db8:1::1"),
        ],
        vec![],
    );
    assert_eq!(r.status, 200);
    // Junk drains its own buckets everywhere; the holder of a stopped link
    // still sees "no longer active" (410), not a rate limit.
    a.client.link_revoke(&a.store, &l2.secret.id_hex()).unwrap();
    let junk = LinkSecret::generate().unwrap();
    for i in 0..400 {
        public(
            &lab,
            "GET",
            &format!("/v1/l/{}", junk.id_hex()),
            &[
                ("hw-link-token", &junk.server_token()),
                ("x-forwarded-for", &format!("2001:db8:2:{i:x}::1")),
            ],
            vec![],
        );
    }
    let r = public(
        &lab,
        "GET",
        &format!("/v1/l/{}", l2.secret.id_hex()),
        &[
            ("hw-link-token", &l2.secret.server_token()),
            ("x-forwarded-for", "2001:db8:3::1"),
        ],
        vec![],
    );
    assert_eq!(r.status, 410);
}
