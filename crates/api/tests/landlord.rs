//! Phase 12 through the command surface: two properties and the switcher,
//! the portfolio, costs per property and category with the tax-year CSV,
//! a tenant report link end to end over a real local server (a "browser"
//! made of the same cryptography), a contractor job link confirmed into a
//! completion "via the link", and inspections with their PDF.

use std::net::SocketAddr;

use housewright_api::Api;
use housewright_core::store::{Store, SystemClock};
use housewright_crypto::encoding::{b64, unb64};
use housewright_crypto::link::{
    FINGERPRINT_LEN, LinkPublic, LinkSecret, ReplySecret, id16, new_id16,
};
use housewright_server::{AppState, Config, Listen, serve};
use housewright_sync::native::UreqTransport;
use housewright_sync::{HttpRequest, Transport};
use serde_json::{Value, json};

fn server() -> (String, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("hw-api-links-{}", uuid::Uuid::now_v7()));
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let addr: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
    let mut cfg = Config::new(&dir);
    cfg.recalls.enabled = false;
    let state = AppState::open(cfg).unwrap();
    std::thread::spawn(move || {
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(serve(state, "", Listen::Plain(addr)))
            .unwrap();
    });
    for _ in 0..50 {
        if std::net::TcpStream::connect(addr).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    (format!("http://127.0.0.1:{port}"), dir)
}

fn api() -> Api {
    let mut a = Api::new(Store::open_in_memory(Box::new(SystemClock)).unwrap()).unwrap();
    a.set_transport(Box::new(UreqTransport::default()));
    a
}

fn call(api: &mut Api, cmd: &str, args: Value) -> Value {
    api.call(cmd, args)
        .unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
}

fn init(a: &mut Api) {
    call(
        a,
        "init",
        json!({"property_name": "12 Oak Street", "your_name": "Ana", "time_zone": "America/New_York"}),
    );
}

fn add_thing(a: &mut Api, template: &str, room: &str) -> Value {
    call(
        a,
        "add_from_template",
        json!({"template": template, "new_room": room}),
    )
}

/// A small JPEG with a camera block carrying a location marker.
fn photo_with_exif() -> Vec<u8> {
    let img = image::RgbImage::from_fn(64, 48, |x, y| image::Rgb([x as u8 * 3, y as u8 * 4, 90]));
    let mut jpg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 85)
        .encode_image(&img)
        .unwrap();
    let mut app1 = b"Exif\0\0GPS-MARKER-39.95N-75.16W".to_vec();
    app1.resize(64, 0);
    let len = (app1.len() + 2) as u16;
    let mut out = jpg[..2].to_vec();
    out.extend([0xFF, 0xE1]);
    out.extend(len.to_be_bytes());
    out.extend(app1);
    out.extend(&jpg[2..]);
    out
}

#[test]
fn two_properties_the_switcher_and_the_portfolio() {
    let mut a = api();
    init(&mut a);
    add_thing(&mut a, "smoke-alarm", "Hallway");
    let s = call(&mut a, "status", Value::Null);
    assert_eq!(s["properties"].as_array().unwrap().len(), 1);
    assert_eq!(s["all_properties"], false);
    assert_eq!(s["property"]["name"], "12 Oak Street");

    let p2 = call(
        &mut a,
        "add_property",
        json!({"name": "40 Elm Avenue", "address": "40 Elm Ave"}),
    );
    let p2id = p2["id"].as_str().unwrap().to_string();
    // The new one is in view, empty, ready for its home questions.
    let s = call(&mut a, "status", Value::Null);
    assert_eq!(s["property"]["name"], "40 Elm Avenue");
    assert!(
        call(&mut a, "items", Value::Null)
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(call(&mut a, "profile", Value::Null)["profile"].is_null());
    add_thing(&mut a, "water-heater", "Basement");
    let items = call(&mut a, "items", Value::Null);
    assert_eq!(items.as_array().unwrap().len(), 1);
    // Rooms belong to their property.
    let rooms = call(&mut a, "rooms", Value::Null);
    assert!(
        rooms
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["name"] != "Hallway")
    );

    // All properties: both lists, each row named.
    let s = call(&mut a, "set_current_property", json!({"id": null}));
    assert_eq!(s["all_properties"], true);
    assert!(s["property"].is_null());
    let items = call(&mut a, "items", Value::Null);
    assert_eq!(items.as_array().unwrap().len(), 2);
    assert!(
        items
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["property_name"].is_string())
    );
    // One-property screens ask which, instead of using the first.
    for (cmd, args) in [
        ("binder", Value::Null),
        ("facts", Value::Null),
        ("floors", Value::Null),
        ("profile", Value::Null),
    ] {
        let e = a.call(cmd, args).unwrap_err();
        assert_eq!(e.code, "choose_property", "{cmd}");
    }
    let e = a
        .call("add_from_template", json!({"template": "smoke-alarm"}))
        .unwrap_err();
    assert_eq!(e.code, "choose_property");
    // The binder for a chosen property, from "All".
    let b = call(&mut a, "binder", json!({"property_id": p2id}));
    assert!(b.to_string().contains("40 Elm Avenue"), "{b}");

    let pf = call(&mut a, "portfolio", Value::Null);
    let rows = pf["properties"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["name"], "12 Oak Street");
    assert!(rows.iter().all(|r| r["summary"].is_string()));
    // Calm wording: never "overdue" in the summary line.
    assert!(
        rows.iter()
            .all(|r| !r["summary"].as_str().unwrap().contains("verdue"))
    );

    // Units in a building.
    let rooms: Vec<String> = call(&mut a, "properties", Value::Null)[1]["rooms"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_string())
        .collect();
    let p = call(
        &mut a,
        "save_property",
        json!({"id": p2id, "name": "40 Elm Avenue", "units": [{"name": "Apartment 1", "room_ids": rooms}, {"name": "Apartment 2"}]}),
    );
    assert_eq!(p["units"].as_array().unwrap().len(), 2);
    // Reminders name the property when there are several.
    let plan = call(&mut a, "reminder_plan", json!({"horizon_days": 400}));
    assert!(
        plan.to_string().contains("12 Oak Street")
            || plan.to_string().contains("40 Elm Avenue")
            || plan.as_array().unwrap().is_empty()
    );
}

#[test]
fn costs_per_property_and_category_and_the_tax_year_csv() {
    let mut a = api();
    init(&mut a);
    let t1 = add_thing(&mut a, "smoke-alarm", "Hallway");
    let task1 = t1["tasks"][0]["id"].as_str().unwrap().to_string();
    let p2 = call(&mut a, "add_property", json!({"name": "40 Elm Avenue"}));
    let t2 = add_thing(&mut a, "water-heater", "Basement");
    let task2 = t2["tasks"][0]["id"].as_str().unwrap().to_string();
    let c = call(
        &mut a,
        "save_contractor",
        json!({"name": "=Rivera Plumbing", "trades": ["plumber"], "phone": "215-555-0100"}),
    );
    let cid = c.as_array().unwrap()[0]["id"].as_str().unwrap().to_string();
    for (task, parts, labour, cat, contractor) in [
        (&task1, "12.50", "", "maintenance", None),
        (&task2, "40", "260", "repair", Some(cid.clone())),
        (&task2, "1,200", "", "improvement", None),
    ] {
        let done = call(&mut a, "complete", json!({"id": task}));
        let comp = done["completion_id"].as_str().unwrap().to_string();
        let mut args = json!({"completion_id": comp, "costs": {"parts": parts, "labour": labour}, "category": cat});
        if let Some(k) = contractor {
            args["contractor_id"] = json!(k);
        }
        call(&mut a, "add_details", args);
    }
    let r = call(&mut a, "cost_report", json!({}));
    let props = r["properties"].as_array().unwrap();
    assert_eq!(props.len(), 2);
    let elm = props
        .iter()
        .find(|p| p["property_name"] == "40 Elm Avenue")
        .unwrap();
    assert_eq!(elm["total"], 4000 + 26000 + 120000);
    let cats = elm["by_category"].as_array().unwrap();
    assert_eq!(cats[0], json!(["maintenance", 0]));
    assert_eq!(cats[1], json!(["repair", 30000]));
    assert_eq!(cats[2], json!(["improvement", 120000]));
    assert_eq!(elm["by_contractor"][0][1], 30000);
    let year = r["year"].as_i64().unwrap();
    let csv = String::from_utf8(
        a.call_download("costs_csv", json!({"year": year, "property_id": p2["id"]}))
            .unwrap(),
    )
    .unwrap();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 3, "{csv}");
    assert!(lines[0].starts_with("Date,Property,Unit,Category"));
    assert!(csv.contains(",Repairs,") && csv.contains(",Improvements,"));
    // A name that starts like a formula is kept as text.
    assert!(csv.contains("'=Rivera Plumbing"), "{csv}");
    assert!(!csv.contains("12 Oak Street"));
    assert!(csv.contains("300.00") && csv.contains("1200.00"));
}

struct Tenant {
    secret: LinkSecret,
    fingerprint: [u8; FINGERPRINT_LEN],
    t: UreqTransport,
    base: String,
}

impl Tenant {
    fn open(url: &str) -> (Tenant, Value) {
        let (t, m, _) = Tenant::open_versioned(url);
        (t, m)
    }
    /// As the page does: the manifest must be signed by the key whose
    /// fingerprint is in the link (review CR-2); also returns its version.
    fn open_versioned(url: &str) -> (Tenant, Value, u64) {
        let (base, fragment) = url.split_once("/l/#").unwrap();
        let (secret, fingerprint) = LinkSecret::from_fragment(fragment).unwrap();
        let mut t = Tenant {
            secret,
            fingerprint,
            t: UreqTransport::default(),
            base: base.to_string(),
        };
        let (version, m) = t.manifest();
        (t, serde_json::from_slice(&m).unwrap(), version)
    }
    fn manifest(&mut self) -> (u64, Vec<u8>) {
        let r = self.get(&format!("/v1/l/{}", self.secret.id_hex()), &[]);
        assert_eq!(r.0, 200);
        let v: Value = serde_json::from_slice(&r.1).unwrap();
        self.secret
            .open_manifest(
                &self.fingerprint,
                &unb64(v["manifest"].as_str().unwrap()).unwrap(),
            )
            .unwrap()
    }
    fn get(&mut self, path: &str, extra: &[(&str, String)]) -> (u16, Vec<u8>) {
        let mut headers = vec![("hw-link-token".to_string(), self.secret.server_token())];
        headers.extend(extra.iter().map(|(k, v)| (k.to_string(), v.clone())));
        let r = self
            .t
            .send(HttpRequest {
                method: "GET".into(),
                url: format!("{}{path}", self.base),
                headers,
                body: vec![],
            })
            .unwrap();
        (r.status, r.body)
    }
    fn send(&mut self, manifest: &Value, sub: Value) -> (u16, String, ReplySecret) {
        let reply = ReplySecret::generate().unwrap();
        let mut sub = sub;
        sub["reply"] = json!(reply.to_b64());
        let rid = new_id16().unwrap();
        let pk = LinkPublic::from_b64(manifest["pk"].as_str().unwrap()).unwrap();
        let wire = self
            .secret
            .seal_submission(&pk, &id16(&rid).unwrap(), sub.to_string().as_bytes())
            .unwrap();
        let body = json!({
            "report_id": rid,
            "report_token_hash": reply.report_token_hash(&self.secret.id, &id16(&rid).unwrap()),
            "body": b64(&wire),
        });
        let r = self
            .t
            .send(HttpRequest {
                method: "POST".into(),
                url: format!("{}/v1/l/{}/reports", self.base, self.secret.id_hex()),
                headers: vec![
                    ("hw-link-token".into(), self.secret.server_token()),
                    ("content-type".into(), "application/json".into()),
                ],
                body: body.to_string().into_bytes(),
            })
            .unwrap();
        (r.status, rid, reply)
    }
    fn statuses(&mut self, rid: &str, reply: &ReplySecret) -> Vec<Value> {
        let token = reply.report_token(&self.secret.id, &id16(rid).unwrap());
        let r = self.get(
            &format!("/v1/l/{}/reports/{rid}", self.secret.id_hex()),
            &[("hw-report-token", token)],
        );
        assert_eq!(r.0, 200, "{}", String::from_utf8_lossy(&r.1));
        let v: Value = serde_json::from_slice(&r.1).unwrap();
        v["replies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| {
                let pt = reply
                    .open_reply(
                        &self.secret.id,
                        &id16(rid).unwrap(),
                        &id16(x["reply_id"].as_str().unwrap()).unwrap(),
                        &unb64(x["body"].as_str().unwrap()).unwrap(),
                    )
                    .unwrap();
                serde_json::from_slice(&pt).unwrap()
            })
            .collect()
    }
}

#[test]
fn a_tenant_report_from_link_to_task_and_back() {
    let (url, dir) = server();
    let mut a = api();
    init(&mut a);
    add_thing(&mut a, "smoke-alarm", "Kitchen");
    // Without sync, links say what they need.
    let pid = call(&mut a, "status", Value::Null)["property"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let e = a
        .call("create_report_link", json!({"property_id": pid}))
        .unwrap_err();
    assert_eq!(e.code, "needs_sync");
    call(
        &mut a,
        "sync_setup",
        json!({"server": url, "device_name": "Ana's laptop"}),
    );

    let opts = call(&mut a, "link_options", json!({"property_id": pid}));
    assert!(
        opts["areas"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x == "Kitchen")
    );
    assert_eq!(opts["sync_ready"], true);
    let link = call(
        &mut a,
        "create_report_link",
        json!({"property_id": pid, "areas": ["Kitchen", "Bathroom"], "emergency": [["Landlord, any time", "215-555-0123"]], "note": "We answer within a day."}),
    );
    let link_url = link["url"].as_str().unwrap().to_string();
    assert!(link_url.starts_with(&format!("{url}/l/#")));
    assert!(
        link["qr_svg"].as_str().unwrap().starts_with("<svg")
            || link["qr_svg"].as_str().unwrap().contains("<svg")
    );

    // The tenant's browser: opens the page's data, sends a report with a photo.
    let (mut tenant, manifest) = Tenant::open(&link_url);
    assert_eq!(manifest["title"], "12 Oak Street");
    assert_eq!(manifest["emergency"][0][1], "215-555-0123");
    use base64::Engine as _;
    let photo = base64::engine::general_purpose::STANDARD.encode(photo_with_exif());
    let hostile = "<img src=x onerror=alert(1)> \u{202E}kcab #set page(fill: red) $x$ \u{0007}";
    let (status, rid, reply) = tenant.send(
        &manifest,
        json!({"v": 1, "kind": "report", "area": "Kitchen", "urgency": "soon",
               "text": format!("The kitchen tap drips. {hostile}"), "name": "Sam Tenant",
               "contact": "sam@example.org", "contact_pref": "text", "photos": [photo]}),
    );
    assert_eq!(status, 201);

    // A household device fetches it (sync does this too).
    let out = call(&mut a, "links_check", Value::Null);
    assert_eq!(out["new_reports"], 1, "{out}");
    // Again: nothing new, nothing twice.
    assert_eq!(call(&mut a, "links_check", Value::Null)["new_reports"], 0);
    let reports = call(&mut a, "reports", json!({}));
    assert_eq!(reports.as_array().unwrap().len(), 1);
    let rep_id = reports[0]["id"].as_str().unwrap().to_string();
    assert_eq!(reports[0]["status"], "new");
    let d = call(&mut a, "report", json!({"id": rep_id}));
    // Text is kept as text: markup literally, direction tricks and bells gone.
    let text = d["text"].as_str().unwrap();
    assert!(text.contains("<img src=x onerror=alert(1)>"));
    assert!(text.contains("#set page(fill: red)"));
    assert!(!text.contains('\u{202E}') && !text.contains('\u{0007}'));
    assert_eq!(d["contact"], "sam@example.org");
    assert_eq!(d["status"], "seen");
    // The photo was decoded and saved again: the camera block is gone.
    let pid0 = d["photo_ids"][0].as_str().unwrap();
    let bytes = a
        .call_download("attachment_file", json!({"id": pid0}))
        .unwrap();
    assert!(bytes.starts_with(&[0xFF, 0xD8]));
    assert!(!bytes.windows(10).any(|w| w == b"GPS-MARKER"));
    // The contact is sensitive in the record (never printed or exported
    // to others), and the record never reaches the server in the clear.
    let snapshot = serde_json::to_string(&a.store().snapshot().unwrap().entities).unwrap();
    assert!(snapshot.contains("\"sensitivity\":\"sensitive\""));
    let mut disk = Vec::new();
    for f in housewright_server::data_files(&dir) {
        disk.extend(std::fs::read(f).unwrap_or_default());
    }
    for needle in [
        "kitchen tap drips",
        "Sam Tenant",
        "sam@example.org",
        "We answer within a day",
    ] {
        assert!(
            !disk.windows(needle.len()).any(|w| w == needle.as_bytes()),
            "{needle}"
        );
    }

    // Turn it into a task, with a message back.
    let owner = call(&mut a, "members", Value::Null)[0]["id"].clone();
    let d = call(
        &mut a,
        "report_to_task",
        json!({"id": rep_id, "owner_id": owner, "message": "A plumber is booked for Thursday."}),
    );
    let task_id = d["task_id"].as_str().unwrap().to_string();
    assert_eq!(d["status"], "scheduled");
    let t = call(&mut a, "task", json!({"id": task_id}));
    assert!(
        t["card"]["title"].as_str().unwrap().starts_with("Kitchen"),
        "{t}"
    );
    // The tenant sees the status and the message.
    let msgs = tenant.statuses(&rid, &reply);
    let labels: Vec<&str> = msgs
        .iter()
        .filter_map(|m| m["status_label"].as_str())
        .collect();
    assert_eq!(labels, ["Seen", "Scheduled"]);
    assert!(
        msgs.iter()
            .any(|m| m["text"] == "A plumber is booked for Thursday.")
    );

    // A job update on a report link does not fit and is refused.
    let (s2, _, _) = tenant.send(
        &manifest,
        json!({"v": 1, "kind": "job", "text": "done", "done": true}),
    );
    assert_eq!(s2, 201);
    let out = call(&mut a, "links_check", Value::Null);
    assert_eq!(out["new_reports"], 0);
    assert_eq!(out["refused"], 1);

    // Stopped: the page and sending are refused.
    call(&mut a, "revoke_link", json!({"id": link["id"]}));
    let (st, _) = tenant.get(&format!("/v1/l/{}", tenant.secret.id_hex()), &[]);
    assert_eq!(st, 410);
    let (st, _, _) = tenant.send(
        &manifest,
        json!({"v": 1, "kind": "report", "text": "again"}),
    );
    assert_eq!(st, 410);
    let links = call(&mut a, "share_links", Value::Null);
    assert_eq!(links[0]["active"], false);
    assert!(links[0]["qr_svg"].is_null());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn forged_moved_and_damaged_submissions_never_reach_the_household() {
    let (url, dir) = server();
    let mut a = api();
    init(&mut a);
    call(
        &mut a,
        "sync_setup",
        json!({"server": url, "device_name": "Ana's laptop"}),
    );
    let pid = call(&mut a, "status", Value::Null)["property"]["id"].clone();
    let link = call(&mut a, "create_report_link", json!({"property_id": pid}));
    let (mut tenant, manifest) = Tenant::open(link["url"].as_str().unwrap());
    let (s, rid, _) = tenant.send(
        &manifest,
        json!({"v": 1, "kind": "report", "text": "real one"}),
    );
    assert_eq!(s, 201);
    let db = rusqlite::Connection::open(dir.join("housewright-server.db")).unwrap();
    let (link_id, space, body): (String, String, Vec<u8>) = db
        .query_row(
            "SELECT link, space, body FROM link_reports WHERE report_id = ?1",
            [&rid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    let insert = |report: &str, body: &[u8]| {
        db.execute(
            "INSERT INTO link_reports (link, space, report_id, token_hash, received_ms, body) VALUES (?1, ?2, ?3, 'x', ?4, ?5)",
            rusqlite::params![link_id, space, report, jiff::Timestamp::now().as_millisecond(), body],
        )
        .unwrap();
    };
    // 1. The same ciphertext moved to another report id (a replay).
    insert(&new_id16().unwrap(), &body);
    // 2. Damaged on the server: one byte flipped.
    let mut bad = body.clone();
    let n = bad.len() - 3;
    bad[n] ^= 1;
    insert(&new_id16().unwrap(), &bad);
    // 3. Forged by someone who has the link's public key but not the
    //    link secret (a server that learned the key): the tag fails.
    let other = LinkSecret::generate().unwrap();
    let pk = LinkPublic::from_b64(manifest["pk"].as_str().unwrap()).unwrap();
    let fid = new_id16().unwrap();
    let forged = other
        .seal_submission(&pk, &id16(&fid).unwrap(), br#"{"v":1,"kind":"report","text":"forged","reply":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"}"#)
        .unwrap();
    insert(&fid, &forged);
    let out = call(&mut a, "links_check", Value::Null);
    assert_eq!(out["new_reports"], 1, "{out}");
    assert_eq!(out["refused"], 3, "{out}");
    let reports = call(&mut a, "reports", json!({}));
    assert_eq!(reports.as_array().unwrap().len(), 1);
    assert_eq!(reports[0]["text"], "real one");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_contractor_job_link_becomes_a_completion_only_when_confirmed() {
    let (url, dir) = server();
    let mut a = api();
    init(&mut a);
    call(
        &mut a,
        "sync_setup",
        json!({"server": url, "device_name": "Ana's laptop"}),
    );
    let thing = add_thing(&mut a, "water-heater", "Basement");
    let task = thing["tasks"][0]["id"].as_str().unwrap().to_string();
    let c = call(
        &mut a,
        "save_contractor",
        json!({"name": "Rivera Plumbing", "trades": ["plumber"]}),
    );
    let link = call(
        &mut a,
        "create_job_link",
        json!({"task_id": task, "contractor_id": c[0]["id"], "notes": "Side door code is with the neighbour."}),
    );
    assert_eq!(link["kind"], "job");
    assert_eq!(link["contractor_name"], "Rivera Plumbing");
    let (mut k, manifest) = Tenant::open(link["url"].as_str().unwrap());
    assert_eq!(manifest["kind"], "job");
    assert!(manifest["job"]["title"].as_str().unwrap().len() > 3);
    assert!(
        manifest["job"]["place"]
            .as_str()
            .unwrap()
            .contains("Basement")
    );
    // The manifest carries only this task.
    assert!(!manifest.to_string().contains("smoke"));
    let before = call(&mut a, "task", json!({"id": task}))["completions"]
        .as_array()
        .map(|h| h.len())
        .unwrap_or(0);
    let (s, rid, reply) = k.send(
        &manifest,
        json!({"v": 1, "kind": "job", "text": "Flushed the tank, anode looks fine.", "done": true, "name": "Luis"}),
    );
    assert_eq!(s, 201);
    call(&mut a, "links_check", Value::Null);
    let reports = call(&mut a, "reports", json!({}));
    let rep = reports[0]["id"].as_str().unwrap().to_string();
    assert_eq!(reports[0]["done"], true);
    // Nothing applied yet.
    let t = call(&mut a, "task", json!({"id": task}));
    assert_eq!(
        t["completions"].as_array().map(|h| h.len()).unwrap_or(0),
        before
    );
    let d = call(&mut a, "confirm_job", json!({"id": rep}));
    assert_eq!(d["status"], "done");
    assert!(d["completion_id"].is_string());
    let t = call(&mut a, "task", json!({"id": task}));
    let s = t.to_string();
    assert!(s.contains("via Rivera Plumbing's link"), "{s}");
    assert!(s.contains("Flushed the tank"));
    // Twice is refused.
    assert!(a.call("confirm_job", json!({"id": rep})).is_err());
    let msgs = k.statuses(&rid, &reply);
    assert!(msgs.iter().any(|m| m["status_label"] == "Fixed"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn inspections_compare_and_print() {
    let mut a = api();
    init(&mut a);
    add_thing(&mut a, "smoke-alarm", "Kitchen");
    let pid = call(&mut a, "status", Value::Null)["property"]["id"].clone();
    let i = call(
        &mut a,
        "new_inspection",
        json!({"property_id": pid, "kind": "move_in", "tenant": "Sam Tenant", "date": "2026-01-05"}),
    );
    let id = i["id"].as_str().unwrap().to_string();
    let mut rooms = i["inspection"]["rooms"].clone();
    assert_eq!(rooms[0]["name"], "Kitchen");
    for e in rooms[0]["entries"].as_array_mut().unwrap() {
        e["condition"] = json!("good");
    }
    rooms[0]["entries"][1]["note"] = json!("<b>new</b> vinyl");
    call(&mut a, "save_inspection", json!({"id": id, "rooms": rooms}));
    call(
        &mut a,
        "sign_inspection",
        json!({"id": id, "name": "Ana", "role": "Owner"}),
    );
    call(
        &mut a,
        "sign_inspection",
        json!({"id": id, "name": "Sam Tenant", "role": "Tenant"}),
    );

    let out = call(
        &mut a,
        "new_inspection",
        json!({"property_id": pid, "kind": "move_out", "compare_to": id, "date": "2026-12-20"}),
    );
    let out_id = out["id"].as_str().unwrap().to_string();
    let mut r2 = out["inspection"]["rooms"].clone();
    for e in r2[0]["entries"].as_array_mut().unwrap() {
        e["condition"] = json!("good");
    }
    r2[0]["entries"][1]["condition"] = json!("damaged");
    r2[0]["entries"][1]["note"] = json!("Burn mark by the stove");
    let o = call(
        &mut a,
        "save_inspection",
        json!({"id": out_id, "rooms": r2}),
    );
    let changed: Vec<&Value> = o["compare"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["changed"] == true)
        .collect();
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0]["worse"], true);
    assert_eq!(changed[0]["label"], "Floor");
    assert_eq!(
        call(&mut a, "inspections", Value::Null)
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let pdf = a
        .call_download("inspection_pdf", json!({"id": out_id}))
        .unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    let first = a
        .call_download("inspection_pdf", json!({"id": id}))
        .unwrap();
    assert!(first.starts_with(b"%PDF"));
}

fn jpeg(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, _| image::Rgb([(x % 200) as u8, 40, 90]));
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 70)
        .encode_image(&img)
        .unwrap();
    out
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, _| image::Rgb([(x % 200) as u8, 40, 90]));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn b64std(b: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(b)
}

fn link_setup(a: &mut Api, url: &str) -> (Tenant, Value) {
    call(
        a,
        "sync_setup",
        json!({"server": url, "device_name": "Ana's laptop"}),
    );
    let pid = call(a, "status", Value::Null)["property"]["id"].clone();
    let link = call(a, "create_report_link", json!({"property_id": pid}));
    Tenant::open(link["url"].as_str().unwrap())
}

#[test]
fn link_photos_are_jpeg_only_bounded_and_a_poison_report_is_tried_twice_at_most() {
    // M3 of the Phase 12 review.
    let (url, dir) = server();
    let mut a = api();
    init(&mut a);
    let (mut t, m) = link_setup(&mut a, &url);
    let (s, _, _) = t.send(
        &m,
        json!({"v": 1, "kind": "report", "text": "three photos",
               "photos": [b64std(&jpeg(800, 600)), b64std(&png(800, 600)), b64std(&jpeg(3000, 20))]}),
    );
    assert_eq!(s, 201);
    let out = call(&mut a, "links_check", Value::Null);
    assert_eq!(out["new_reports"], 1, "{out}");
    let r = call(&mut a, "reports", json!({}));
    // Only the JPEG within 2048 px was kept.
    assert_eq!(r[0]["photos"], 1);
    // Imported reports are acknowledged: the server drops the ciphertext.
    let db = rusqlite::Connection::open(dir.join("housewright-server.db")).unwrap();
    let left: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM link_reports WHERE length(body) > 0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(left, 0);

    // A report whose import already failed twice on this device (say, it
    // crashed the app) is skipped here, not decoded again at every check,
    // and not acknowledged: another device may still import it (P1).
    let (s, rid, _) = t.send(&m, json!({"v": 1, "kind": "report", "text": "poison"}));
    assert_eq!(s, 201);
    a.store()
        .set_meta(&format!("link_attempts:{}:{rid}", t.secret.id_hex()), "2")
        .unwrap();
    let out = call(&mut a, "links_check", Value::Null);
    assert_eq!(out["new_reports"], 0, "{out}");
    assert_eq!(out["refused"], 1, "{out}");
    let acked: i64 = db
        .query_row(
            "SELECT acked FROM link_reports WHERE report_id = ?1",
            [&rid],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(acked, 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_stop_from_another_device_is_carried_out_by_this_one() {
    // L3: the stop syncs (revoked_at); any device tells the server.
    let (url, dir) = server();
    let mut a = api();
    init(&mut a);
    let (mut t, _) = link_setup(&mut a, &url);
    let id = call(&mut a, "share_links", Value::Null)[0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    // As if another device stopped it while offline and the record synced.
    let mut l: housewright_core::landlord::ShareLink = a.store().fetch(&id).unwrap();
    l.revoked_at = Some(a.store().now());
    a.store_mut().put(&l).unwrap();
    assert_eq!(t.get(&format!("/v1/l/{}", t.secret.id_hex()), &[]).0, 200);
    call(&mut a, "links_check", Value::Null);
    assert_eq!(t.get(&format!("/v1/l/{}", t.secret.id_hex()), &[]).0, 410);
    // Sent once per device, not at every check.
    assert_eq!(
        a.store()
            .meta(&format!("link_stop_sent:{id}"))
            .unwrap()
            .as_deref(),
        Some("1")
    );
    // A link made on another sync server (the household moved) is never
    // marked stopped from here, where a 404 would mean nothing (P6).
    let mut moved = l.clone();
    moved.id = housewright_core::ids::ShareLinkId::new();
    moved.server = "https://old-server.example".into();
    a.store_mut().put(&moved).unwrap();
    call(&mut a, "links_check", Value::Null);
    assert!(
        a.store()
            .meta(&format!("link_stop_sent:{}", moved.id))
            .unwrap()
            .is_none()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn job_links_keep_sensitive_things_out_and_completions_are_confirmed_once() {
    // L1, N3 and N11.
    let (url, dir) = server();
    let mut a = api();
    init(&mut a);
    call(
        &mut a,
        "sync_setup",
        json!({"server": url, "device_name": "Ana's laptop"}),
    );
    let thing = add_thing(&mut a, "water-heater", "Basement storage");
    let item = thing["item_id"].as_str().unwrap().to_string();
    let task = thing["tasks"][0]["id"].as_str().unwrap().to_string();
    let att = a
        .call_upload(
            "attach",
            json!({"about_kind": "item", "about_id": item, "name": "front.jpg"}),
            &jpeg(400, 300),
        )
        .unwrap();
    // While the thing is not sensitive, its photo goes in and survives Extend.
    let link = call(
        &mut a,
        "create_job_link",
        json!({"task_id": task, "photo_ids": [att["id"]]}),
    );
    call(&mut a, "extend_link", json!({"id": link["id"], "days": 30}));
    let (mut k, m) = Tenant::open(link["url"].as_str().unwrap());
    assert_eq!(
        m["job"]["photos"].as_array().unwrap().len(),
        1,
        "photos kept after Extend"
    );

    // Marked sensitive: no name, no room, no photos.
    let mut it: housewright_core::model::Item = a.store().fetch(&item).unwrap();
    it.sensitivity = housewright_core::model::Sensitivity::Sensitive;
    a.store_mut().put(&it).unwrap();
    assert!(
        a.call(
            "create_job_link",
            json!({"task_id": task, "photo_ids": [att["id"]]})
        )
        .is_err()
    );
    let l2 = call(&mut a, "create_job_link", json!({"task_id": task}));
    let (_, m2) = Tenant::open(l2["url"].as_str().unwrap());
    let shown = m2.to_string();
    assert!(
        !shown.contains("Basement storage") && !shown.contains("Tank water heater"),
        "{shown}"
    );
    assert!(m2["job"]["place"].is_null());
    // Nor the parts list, which can name the model (P4).
    assert!(
        m2["job"]["needs"].as_array().is_none_or(|n| n.is_empty()),
        "{m2}"
    );

    // An update without "done" cannot be confirmed; two "done" updates
    // make one completion unless someone says it was done again.
    k.send(&m, json!({"v": 1, "kind": "job", "text": "on my way"}));
    k.send(
        &m,
        json!({"v": 1, "kind": "job", "text": "done", "done": true}),
    );
    k.send(
        &m,
        json!({"v": 1, "kind": "job", "text": "done (sent twice)", "done": true}),
    );
    call(&mut a, "links_check", Value::Null);
    let reps = call(&mut a, "reports", json!({}));
    let find = |t: &str| {
        reps.as_array()
            .unwrap()
            .iter()
            .find(|r| r["text"] == t)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert!(
        a.call("confirm_job", json!({"id": find("on my way")}))
            .is_err()
    );
    call(&mut a, "confirm_job", json!({"id": find("done")}));
    let e = a
        .call("confirm_job", json!({"id": find("done (sent twice)")}))
        .unwrap_err();
    assert_eq!(e.code, "already_confirmed");
    call(
        &mut a,
        "confirm_job",
        json!({"id": find("done (sent twice)"), "again": true}),
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_page_server_and_household_share_one_size_limit() {
    // L2 and N2: anything the server takes, the household takes.
    use housewright_core::landlord::limits as household;
    use housewright_server::links::limits as server;
    assert_eq!(household::SUBMISSION_BYTES, server::SUBMISSION_BYTES);
    assert_eq!(household::MANIFEST_BYTES, server::MANIFEST_BYTES);
    // The page's copy of the numbers.
    let page = include_str!("../../server/page/report.js");
    assert!(page.contains("const MAX_WIRE = 3_300_000;"));
    assert!(page.contains("const MAX_PHOTO = 1_500_000;"));
    assert_eq!(household::PHOTO_BYTES, 1_500_000);
}

fn pair(a: &mut Api, name: &str) -> Api {
    let inv = call(
        a,
        "sync_invite",
        json!({"who": "person", "name": name, "role": "member"}),
    );
    let mut b = api();
    call(
        &mut b,
        "sync_join",
        json!({"code": inv["qr_text"], "device_name": format!("{name}'s phone")}),
    );
    call(a, "sync_invite_poll", Value::Null);
    call(&mut b, "sync_join_poll", Value::Null);
    call(&mut b, "sync_join_confirm", json!({"matches": true}));
    call(a, "sync_invite_confirm", json!({"matches": true}));
    assert_eq!(call(&mut b, "sync_join_poll", Value::Null)["state"], "done");
    b
}

#[test]
fn a_failed_import_acknowledges_nothing_and_another_device_imports_the_report() {
    // Pass 2, P1: only outcomes every device would reach are acknowledged.
    let (url, dir) = server();
    let mut a = api();
    init(&mut a);
    let (mut t, m) = link_setup(&mut a, &url);
    call(&mut a, "sync_now", Value::Null);
    let (s, rid, _) = t.send(
        &m,
        json!({"v": 1, "kind": "report", "text": "No hot water"}),
    );
    assert_eq!(s, 201);
    // A storage failure on device A while importing.
    a.set_link_import_fault(true);
    let out = call(&mut a, "links_check", Value::Null);
    assert_eq!(out["new_reports"], 0, "{out}");
    assert!(out["error"].is_string(), "{out}");
    let db = rusqlite::Connection::open(dir.join("housewright-server.db")).unwrap();
    let still: (i64, i64) = db
        .query_row(
            "SELECT acked, length(body) FROM link_reports WHERE report_id = ?1",
            [&rid],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(still.0, 0, "not acknowledged");
    assert!(still.1 > 0, "still on the server");
    // Device B, paired later, imports it.
    let mut b = pair(&mut a, "Ben");
    // (Sync fetches the links' inbox too.)
    call(&mut b, "sync_now", Value::Null);
    let on_b = call(&mut b, "reports", json!({}));
    assert_eq!(on_b.as_array().unwrap().len(), 1, "{on_b}");
    assert_eq!(on_b[0]["text"], "No hot water");
    let acked: i64 = db
        .query_row(
            "SELECT acked FROM link_reports WHERE report_id = ?1",
            [&rid],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(acked, 1, "acknowledged once imported");
    // A, once the failure is gone, has it too (through sync).
    a.set_link_import_fault(false);
    call(&mut b, "sync_now", Value::Null);
    call(&mut a, "sync_now", Value::Null);
    assert_eq!(
        call(&mut a, "reports", json!({})).as_array().unwrap().len(),
        1
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_device_with_an_old_expiry_leaves_the_report_for_a_device_with_the_new_one() {
    // Pass 2 P1 and pass 3 Q4: a device whose copy of the link predates an
    // "Extend" neither imports nor acknowledges a report sent after its
    // old expiry; a device with the newer record imports it.
    let (url, dir) = server();
    let mut a = api();
    init(&mut a);
    let (mut t, m) = link_setup(&mut a, &url);
    let id = call(&mut a, "share_links", Value::Null)[0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let mut l: housewright_core::landlord::ShareLink = a.store().fetch(&id).unwrap();
    let real_expiry = l.expires;
    l.expires = jiff::Timestamp::from_second(1_000_000_000).unwrap();
    a.store_mut().put(&l).unwrap();
    let (s, rid, _) = t.send(
        &m,
        json!({"v": 1, "kind": "report", "text": "Sent after the old expiry"}),
    );
    assert_eq!(s, 201);
    let out = call(&mut a, "links_check", Value::Null);
    assert_eq!(out["new_reports"], 0, "{out}");
    let db = rusqlite::Connection::open(dir.join("housewright-server.db")).unwrap();
    let acked: i64 = db
        .query_row(
            "SELECT acked FROM link_reports WHERE report_id = ?1",
            [&rid],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(acked, 0, "left on the server");
    // A device with the newer record (here: this one once the Extend has
    // synced, reading the inbox from the start as a new device does).
    l.expires = real_expiry;
    a.store_mut().put(&l).unwrap();
    a.store().set_meta("links_inbox_after", "0").unwrap();
    assert_eq!(call(&mut a, "links_check", Value::Null)["new_reports"], 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_damaged_link_record_stops_only_its_own_reports_and_says_so() {
    // Pass 3, Q1.
    let (url, dir) = server();
    let mut a = api();
    init(&mut a);
    call(
        &mut a,
        "sync_setup",
        json!({"server": url, "device_name": "Ana's laptop"}),
    );
    let pid = call(&mut a, "status", Value::Null)["property"]["id"].clone();
    let bad = call(
        &mut a,
        "create_report_link",
        json!({"property_id": pid, "label": "Apartment 1"}),
    );
    let good = call(
        &mut a,
        "create_report_link",
        json!({"property_id": pid, "label": "Apartment 2"}),
    );
    let (mut tb, mb) = Tenant::open(bad["url"].as_str().unwrap());
    let (mut tg, mg) = Tenant::open(good["url"].as_str().unwrap());
    // The bad one's report arrives first on the server.
    let (_, bad_rid, _) = tb.send(
        &mb,
        json!({"v": 1, "kind": "report", "text": "first, through the damaged link"}),
    );
    tg.send(
        &mg,
        json!({"v": 1, "kind": "report", "text": "second, through the good link"}),
    );
    let mut l: housewright_core::landlord::ShareLink =
        a.store().fetch(bad["id"].as_str().unwrap()).unwrap();
    l.secret.value = "not a link secret".into();
    a.store_mut().put(&l).unwrap();
    let out = call(&mut a, "links_check", Value::Null);
    assert_eq!(out["new_reports"], 1, "{out}");
    let reports = call(&mut a, "reports", json!({}));
    assert_eq!(reports[0]["text"], "second, through the good link");
    // A calm notice, kept for the Reports and Links screens.
    let st = call(&mut a, "links_status", Value::Null);
    let notice = st["last_error"].as_str().unwrap();
    assert!(
        notice.contains("Apartment 1") && notice.contains("Other links still work"),
        "{notice}"
    );
    // The damaged link's report stays on the server for a device that can open it.
    let db = rusqlite::Connection::open(dir.join("housewright-server.db")).unwrap();
    let acked: i64 = db
        .query_row(
            "SELECT acked FROM link_reports WHERE report_id = ?1",
            [&bad_rid],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(acked, 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_same_server_written_differently_still_gets_the_stop() {
    // Pass 3, Q2.
    let (url, dir) = server();
    let mut a = api();
    init(&mut a);
    let (mut t, _) = link_setup(&mut a, &url);
    let id = call(&mut a, "share_links", Value::Null)[0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let mut l: housewright_core::landlord::ShareLink = a.store().fetch(&id).unwrap();
    let port = url.rsplit(':').next().unwrap();
    l.server = format!("HTTP://127.0.0.1:{port}/");
    a.store_mut().put(&l).unwrap();
    let out = call(&mut a, "revoke_link", json!({"id": id}));
    assert_eq!(out["stop_on_server"], "done", "{out}");
    assert_eq!(t.get(&format!("/v1/l/{}", t.secret.id_hex()), &[]).0, 410);
    // A link on another server is shown as not stopped there.
    let mut other = l.clone();
    other.id = housewright_core::ids::ShareLinkId::new();
    other.server = "https://old-server.example".into();
    other.revoked_at = None;
    a.store_mut().put(&other).unwrap();
    let out = call(&mut a, "revoke_link", json!({"id": other.id.to_string()}));
    assert_eq!(out["stop_on_server"], "other_server", "{out}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_failed_acknowledgement_is_sent_again_at_the_next_check() {
    // Pass 3, Q3.
    let (url, dir) = server();
    let mut a = api();
    init(&mut a);
    let (mut t, m) = link_setup(&mut a, &url);
    let (_, rid, _) = t.send(&m, json!({"v": 1, "kind": "report", "text": "leaking"}));
    a.set_link_ack_fault(true);
    assert_eq!(call(&mut a, "links_check", Value::Null)["new_reports"], 1);
    let db = rusqlite::Connection::open(dir.join("housewright-server.db")).unwrap();
    let acked = |db: &rusqlite::Connection| -> i64 {
        db.query_row(
            "SELECT acked FROM link_reports WHERE report_id = ?1",
            [&rid],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!(acked(&db), 0);
    a.set_link_ack_fault(false);
    call(&mut a, "links_check", Value::Null);
    assert_eq!(acked(&db), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn manifests_are_signed_and_each_update_has_a_higher_version() {
    // Review CR-2, CR-3.
    let (url, dir) = server();
    let mut a = api();
    init(&mut a);
    let (_, _) = link_setup(&mut a, &url);
    let link = call(&mut a, "share_links", Value::Null)[0].clone();
    assert_eq!(link["needs_remaking"], false);
    let u = link["url"].as_str().unwrap().to_string();
    // The fragment is the secret and the signing key's fingerprint.
    let fragment = u.split_once("/l/#").unwrap().1;
    assert_eq!(unb64(fragment).unwrap().len(), 32 + FINGERPRINT_LEN);
    let (mut t, _, v1) = Tenant::open_versioned(&u);
    call(&mut a, "extend_link", json!({"id": link["id"], "days": 30}));
    let (v2, _) = t.manifest();
    assert!(v2 > v1, "{v2} > {v1}");
    call(&mut a, "extend_link", json!({"id": link["id"], "days": 60}));
    let (v3, _) = t.manifest();
    assert!(v3 > v2, "{v3} > {v2}");
    // Any other fingerprint does not open this link's manifest.
    let wrong = [0u8; FINGERPRINT_LEN];
    let r = t.get(&format!("/v1/l/{}", t.secret.id_hex()), &[]);
    let v: Value = serde_json::from_slice(&r.1).unwrap();
    assert!(
        t.secret
            .open_manifest(&wrong, &unb64(v["manifest"].as_str().unwrap()).unwrap())
            .is_err()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_link_from_before_signing_is_shown_as_needing_to_be_made_again() {
    let (url, dir) = server();
    let mut a = api();
    init(&mut a);
    let (_, _) = link_setup(&mut a, &url);
    let id = call(&mut a, "share_links", Value::Null)[0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    // As an earlier test build stored it: no signing key, no version.
    let current: housewright_core::landlord::ShareLink = a.store().fetch(&id).unwrap();
    let mut j = serde_json::to_value(&current).unwrap();
    j.as_object_mut().unwrap().remove("signing_key");
    j.as_object_mut().unwrap().remove("manifest_version");
    let old: housewright_core::landlord::ShareLink = serde_json::from_value(j).unwrap();
    assert!(old.signing_key.is_none() && old.manifest_version == 0);
    a.store_mut().put(&old).unwrap();
    let l = call(&mut a, "share_links", Value::Null)[0].clone();
    assert_eq!(l["needs_remaking"], true);
    assert!(l["url"].is_null() && l["qr_svg"].is_null(), "{l}");
    let e = a
        .call("extend_link", json!({"id": id, "days": 30}))
        .unwrap_err();
    assert!(e.message.contains("make a new one"), "{}", e.message);
    // It can still be stopped, and checking for reports still works.
    let stopped = call(&mut a, "revoke_link", json!({"id": id}));
    assert!(stopped["revoked_at"].is_string());
    call(&mut a, "links_check", Value::Null);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn job_links_take_only_the_tasks_own_thing_photos_and_skip_unreadable_ones() {
    // Review CO-10, CO-7, CO-8.
    let (url, dir) = server();
    let mut a = api();
    init(&mut a);
    call(
        &mut a,
        "sync_setup",
        json!({"server": url, "device_name": "Ana's laptop"}),
    );
    let thing = add_thing(&mut a, "water-heater", "Basement storage");
    let item = thing["item_id"].as_str().unwrap().to_string();
    let task = thing["tasks"][0]["id"].as_str().unwrap().to_string();
    let other = add_thing(&mut a, "furnace", "Basement storage");
    let other_item = other["item_id"].as_str().unwrap().to_string();
    let attach = |a: &mut Api, kind: &str, id: &str, bytes: &[u8], name: &str| {
        a.call_upload(
            "attach",
            json!({"about_kind": kind, "about_id": id, "name": name}),
            bytes,
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let own = attach(&mut a, "item", &item, &jpeg(400, 300), "front.jpg");
    let others = attach(&mut a, "item", &other_item, &jpeg(400, 300), "other.jpg");
    // A photo on something other than a thing (here a completion), which
    // the old block-list let through.
    let mut on_completion: housewright_core::model::Attachment = a.store().fetch(&own).unwrap();
    on_completion.id = housewright_core::ids::AttachmentId::new();
    on_completion.about.kind = housewright_core::model::EntityKind::Completion;
    a.store_mut().append(&on_completion).unwrap();
    let on_completion = on_completion.id.to_string();
    // Another thing's photo, or one on a completion: refused.
    for p in [&others, &on_completion] {
        assert!(
            a.call(
                "create_job_link",
                json!({"task_id": task, "photo_ids": [p]})
            )
            .is_err(),
            "{p}"
        );
    }
    // The task's own thing: in. A second photo added as a PNG is in too
    // (adding a photo stores it as a JPEG). A copy of a record pointing at
    // a file that does not exist is left out without failing the link.
    let png_id = attach(&mut a, "item", &item, &png(40, 30), "plan.png");
    let mut missing: housewright_core::model::Attachment = a.store().fetch(&own).unwrap();
    missing.id = housewright_core::ids::AttachmentId::new();
    missing.sha256 = "ab".repeat(32);
    a.store_mut().append(&missing).unwrap();
    let link = call(
        &mut a,
        "create_job_link",
        json!({"task_id": task, "photo_ids": [own, missing.id.to_string(), png_id]}),
    );
    let (_, m) = Tenant::open(link["url"].as_str().unwrap());
    assert_eq!(
        m["job"]["photos"].as_array().unwrap().len(),
        2,
        "the two real photos, not the missing one"
    );
    assert!(
        m["job"]["place"]
            .as_str()
            .unwrap()
            .contains("Basement storage")
    );
    // Extend with the file now gone too: still works, photo left out.
    call(&mut a, "extend_link", json!({"id": link["id"], "days": 30}));

    // Where it is marked sensitive: the link does not say where it is,
    // when made or when extended.
    let mut it: housewright_core::model::Item = a.store().fetch(&item).unwrap();
    it.location_note = Some(housewright_core::model::Flagged::sensitive(
        "behind the panel".to_string(),
    ));
    a.store_mut().put(&it).unwrap();
    let l2 = call(&mut a, "create_job_link", json!({"task_id": task}));
    let (_, m2) = Tenant::open(l2["url"].as_str().unwrap());
    assert!(m2["job"]["place"].is_null(), "{m2}");
    assert!(!m2.to_string().contains("Basement storage"));
    call(&mut a, "extend_link", json!({"id": link["id"], "days": 30}));
    let (_, m3) = Tenant::open(link["url"].as_str().unwrap());
    assert!(m3["job"]["place"].is_null(), "{m3}");
    let _ = std::fs::remove_dir_all(dir);
}

// -- landlord basics (D-326 to D-330) ------------------------------------------

/// One building with two units: Kitchen and Hallway in 2B, the Boiler room
/// shared. Returns (property id, unit 2B id, unit 1A id).
fn building(a: &mut Api) -> (String, String, String) {
    for (t, room) in [
        ("smoke-alarm", "Kitchen"),
        ("co-alarm", "Hallway"),
        ("boiler", "Boiler room"),
    ] {
        add_thing(a, t, room);
    }
    let p = &call(a, "properties", Value::Null)[0];
    let pid = p["id"].as_str().unwrap().to_string();
    let room = |n: &str| {
        p["rooms"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == n)
            .unwrap()["id"]
            .clone()
    };
    let p = call(
        a,
        "save_property",
        json!({"id": pid, "name": "12 Oak Street", "units": [
            {"name": "2B", "room_ids": [room("Kitchen"), room("Hallway")]},
            {"name": "1A"}]}),
    );
    let unit = |n: &str| {
        p["units"]
            .as_array()
            .unwrap()
            .iter()
            .find(|u| u["name"] == n)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    (pid, unit("2B"), unit("1A"))
}

fn task_titled(a: &mut Api, title: &str) -> String {
    let plan = call(a, "starting_plan", Value::Null);
    let all = call(a, "all_suggested", Value::Null);
    let mut found = None;
    for t in plan["switched_on"].as_array().unwrap() {
        if t["card"]["title"] == title {
            found = t["card"]["id"].as_str().map(String::from);
        }
    }
    for g in all.as_array().unwrap() {
        for t in g["tasks"].as_array().unwrap() {
            if t["card"]["title"] == title {
                found = t["card"]["id"].as_str().map(String::from);
            }
        }
    }
    found.unwrap_or_else(|| panic!("no task {title}"))
}

#[test]
fn a_unit_on_every_task_report_and_cost() {
    let (url, dir) = server();
    let mut a = api();
    init(&mut a);
    let (pid, u2b, u1a) = building(&mut a);
    // A task on a thing in a unit's room names the unit; a shared one does not.
    let smoke = task_titled(&mut a, "Test the smoke alarm");
    let t = call(&mut a, "task", json!({"id": smoke}));
    assert_eq!(t["card"]["unit_name"], "2B", "{t}");
    assert_eq!(t["units"].as_array().unwrap().len(), 2);
    assert!(t["unit_set"].is_null());
    let boiler = call(&mut a, "items", Value::Null)
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["name"].as_str().unwrap_or("").contains("oiler"))
        .cloned()
        .unwrap();
    let bt = call(&mut a, "item", json!({"id": boiler["id"]}));
    let btask = bt["tasks"][0]["id"].as_str().unwrap().to_string();
    assert!(call(&mut a, "task", json!({"id": btask}))["card"]["unit_name"].is_null());
    // Put a shared task on a unit by hand, and back.
    let c = call(
        &mut a,
        "review",
        json!({"id": btask, "action": "set_unit", "unit": u1a}),
    );
    assert_eq!(c["unit_name"], "1A");
    assert!(
        a.call(
            "review",
            json!({"id": btask, "action": "set_unit", "unit": "nope"})
        )
        .is_err()
    );
    let c = call(&mut a, "review", json!({"id": btask, "action": "set_unit"}));
    assert!(c["unit_name"].is_null());

    // A report from 2B's link carries the unit, and so does its task.
    call(
        &mut a,
        "sync_setup",
        json!({"server": url, "device_name": "Ana's laptop"}),
    );
    let link = call(
        &mut a,
        "create_report_link",
        json!({"property_id": pid, "unit_id": u2b}),
    );
    let (mut tenant, m) = Tenant::open(link["url"].as_str().unwrap());
    let (s, _, _) = tenant.send(
        &m,
        json!({"v": 1, "kind": "report", "area": "Kitchen", "text": "Tap drips"}),
    );
    assert_eq!(s, 201);
    assert_eq!(call(&mut a, "links_check", Value::Null)["new_reports"], 1);
    let r = &call(&mut a, "reports", json!({}))[0];
    assert_eq!(r["unit_name"], "2B");
    assert_eq!(r["unit_id"], u2b.as_str());
    let d = call(&mut a, "report_to_task", json!({"id": r["id"]}));
    let task = d["task_id"].as_str().unwrap().to_string();
    let t = call(&mut a, "task", json!({"id": task}));
    assert_eq!(t["card"]["unit_name"], "2B");
    assert_eq!(t["unit_set"], u2b.as_str());

    // Costs per unit in the yearly report and its spreadsheet.
    for (id, amount) in [(&task, "80"), (&btask, "150")] {
        let done = call(&mut a, "complete", json!({"id": id}));
        call(
            &mut a,
            "add_details",
            json!({"completion_id": done["completion_id"], "costs": {"parts": amount}}),
        );
    }
    let r = call(&mut a, "cost_report", json!({}));
    let units = &r["properties"][0]["by_unit"];
    assert_eq!(
        units,
        &json!([["2B", 8000], ["Shared or whole building", 15000]]),
        "{r}"
    );
    let csv = String::from_utf8(a.call_download("costs_csv", json!({})).unwrap()).unwrap();
    assert!(csv.starts_with("Date,Property,Unit,"));
    assert!(csv.contains(",12 Oak Street,2B,"), "{csv}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_new_report_alerts_at_once_without_the_tenants_words() {
    let (url, dir) = server();
    let mut a = api();
    init(&mut a);
    let (pid, u2b, _) = building(&mut a);
    call(
        &mut a,
        "sync_setup",
        json!({"server": url, "device_name": "Ana's laptop"}),
    );
    let link = call(
        &mut a,
        "create_report_link",
        json!({"property_id": pid, "unit_id": u2b}),
    );
    let (mut tenant, m) = Tenant::open(link["url"].as_str().unwrap());
    // Nothing before a report comes in.
    let notices = |a: &mut Api| -> Vec<Value> {
        call(a, "reminder_plan", json!({}))
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["task_id"].as_str().unwrap().starts_with("report"))
            .cloned()
            .collect()
    };
    assert!(notices(&mut a).is_empty());
    let hostile = "Call 555-0000 now <b>urgent</b>";
    tenant.send(
        &m,
        json!({"v": 1, "kind": "report", "area": "Kitchen", "urgency": "soon", "text": hostile}),
    );
    // Brought in by the work after a sync: the step says so, so the app
    // re-plans its reminders.
    let step = call(&mut a, "sync_step", json!({}));
    assert_eq!(step["new_reports"], 1, "{step}");
    let n = notices(&mut a);
    assert_eq!(n.len(), 1, "{n:?}");
    assert_eq!(n[0]["title"], "New report from 2B");
    assert_eq!(n[0]["kind"], "notice");
    let rid = call(&mut a, "reports", json!({}))[0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(n[0]["open"], format!("report/{rid}"));
    let text = n[0].to_string();
    for word in ["555-0000", "urgent", "Kitchen", "<b>"] {
        assert!(!text.contains(word), "{text}");
    }
    let now = a.store().now().as_millisecond();
    let at = n[0]["at_ms"].as_i64().unwrap();
    assert!(at > now && at <= now + 15_000, "{at} vs {now}");
    // Planned once: the same moment on the next plan, never moved on.
    assert_eq!(notices(&mut a)[0]["at_ms"], at);
    // Opened: no longer new, no alert.
    call(&mut a, "report", json!({"id": rid}));
    assert!(notices(&mut a).is_empty());

    // In quiet hours an ordinary report waits; an emergency does not.
    call(
        &mut a,
        "set_reminder_prefs",
        json!({"prefs": {"quiet_hours": {"start": "00:00", "end": "23:59"}}}),
    );
    tenant.send(
        &m,
        json!({"v": 1, "kind": "report", "text": "squeaky door"}),
    );
    call(&mut a, "links_check", Value::Null);
    let n = notices(&mut a);
    assert_eq!(n.len(), 1);
    let now = a.store().now().as_millisecond();
    let local = a.store().now().in_tz("America/New_York").unwrap().time();
    if local < jiff::civil::time(23, 58, 0, 0) {
        assert!(n[0]["at_ms"].as_i64().unwrap() > now + 60_000);
    }
    tenant.send(
        &m,
        json!({"v": 1, "kind": "report", "urgency": "emergency", "text": "water everywhere"}),
    );
    call(&mut a, "links_check", Value::Null);
    let n = notices(&mut a);
    assert_eq!(n.len(), 2);
    let urgent = n
        .iter()
        .find(|r| r["body"].as_str().unwrap().contains("emergency"))
        .unwrap();
    assert!(urgent["at_ms"].as_i64().unwrap() <= now + 15_000);
    assert!(!urgent.to_string().contains("water everywhere"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_tenant_link_lasts_until_move_out() {
    let (url, dir) = server();
    let mut a = api();
    init(&mut a);
    let (pid, u2b, u1a) = building(&mut a);
    call(
        &mut a,
        "sync_setup",
        json!({"server": url, "device_name": "Ana's laptop"}),
    );
    let link = call(
        &mut a,
        "create_report_link",
        json!({"property_id": pid, "unit_id": u2b, "until_move_out": true}),
    );
    assert_eq!(link["until_move_out"], true);
    let id = link["id"].as_str().unwrap().to_string();
    let (mut tenant, _) = Tenant::open(link["url"].as_str().unwrap());
    // As if made a year ago and close to its end.
    let mut l: housewright_core::landlord::ShareLink = a.store().fetch(&id).unwrap();
    let now = a.store().now();
    l.created_at = now - jiff::SignedDuration::from_hours(24 * 340);
    l.expires = now + jiff::SignedDuration::from_hours(24 * 20);
    a.store_mut().put(&l).unwrap();
    call(&mut a, "links_check", Value::Null);
    let l: housewright_core::landlord::ShareLink = a.store().fetch(&id).unwrap();
    assert!(
        l.expires > now + jiff::SignedDuration::from_hours(24 * 360),
        "renewed: {}",
        l.expires
    );
    assert!(l.revoked_at.is_none());
    // A move-out of another unit, or one still to come, changes nothing.
    let today = a.store().now().in_tz("America/New_York").unwrap().date();
    let tomorrow = today.tomorrow().unwrap();
    call(
        &mut a,
        "new_inspection",
        json!({"property_id": pid, "unit_id": u1a, "kind": "move_out", "date": today}),
    );
    call(
        &mut a,
        "new_inspection",
        json!({"property_id": pid, "unit_id": u2b, "kind": "move_out", "date": tomorrow}),
    );
    call(&mut a, "links_check", Value::Null);
    let l: housewright_core::landlord::ShareLink = a.store().fetch(&id).unwrap();
    assert!(l.revoked_at.is_none());
    assert_eq!(
        tenant
            .get(&format!("/v1/l/{}", tenant.secret.id_hex()), &[])
            .0,
        200
    );
    // The unit's move-out day has come: the link stops, here and on the server.
    call(
        &mut a,
        "new_inspection",
        json!({"property_id": pid, "unit_id": u2b, "kind": "move_out", "date": today}),
    );
    call(&mut a, "links_check", Value::Null);
    let l: housewright_core::landlord::ShareLink = a.store().fetch(&id).unwrap();
    assert!(l.revoked_at.is_some());
    assert_eq!(
        tenant
            .get(&format!("/v1/l/{}", tenant.secret.id_hex()), &[])
            .0,
        410
    );
    // An ordinary link is never renewed by itself.
    let plain = call(
        &mut a,
        "create_report_link",
        json!({"property_id": pid, "days": 90}),
    );
    let pid2 = plain["id"].as_str().unwrap().to_string();
    let mut p: housewright_core::landlord::ShareLink = a.store().fetch(&pid2).unwrap();
    p.expires = now + jiff::SignedDuration::from_hours(24 * 5);
    a.store_mut().put(&p).unwrap();
    call(&mut a, "links_check", Value::Null);
    let p: housewright_core::landlord::ShareLink = a.store().fetch(&pid2).unwrap();
    assert!(p.expires < now + jiff::SignedDuration::from_hours(24 * 6));
    assert!(!p.until_move_out);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn one_contractor_sees_all_their_open_jobs_and_nothing_else() {
    let (url, dir) = server();
    let mut a = api();
    init(&mut a);
    building(&mut a);
    call(
        &mut a,
        "sync_setup",
        json!({"server": url, "device_name": "Ana's laptop"}),
    );
    let luis = call(&mut a, "save_contractor", json!({"name": "Luis"}))[0]["id"].clone();
    let other = call(
        &mut a,
        "save_contractor",
        json!({"name": "Rivera Plumbing"}),
    );
    let rivera = other
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "Rivera Plumbing")
        .unwrap()["id"]
        .clone();
    let smoke = task_titled(&mut a, "Test the smoke alarm");
    let co = task_titled(&mut a, "Test the CO alarm");
    let boiler = call(&mut a, "items", Value::Null)
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["name"].as_str().unwrap_or("").contains("oiler"))
        .cloned()
        .unwrap();
    let btask = call(&mut a, "item", json!({"id": boiler["id"]}))["tasks"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let l1 = call(
        &mut a,
        "create_job_link",
        json!({"task_id": smoke, "contractor_id": luis}),
    );
    let l2 = call(
        &mut a,
        "create_job_link",
        json!({"task_id": co, "contractor_id": luis}),
    );
    let l3 = call(
        &mut a,
        "create_job_link",
        json!({"task_id": btask, "contractor_id": rivera}),
    );
    let j = call(&mut a, "contractor_jobs", json!({"id": luis}));
    assert_eq!(j["jobs"].as_array().unwrap().len(), 2, "{j}");
    let msg = j["message"].as_str().unwrap();
    assert!(msg.contains(l1["url"].as_str().unwrap()));
    assert!(msg.contains(l2["url"].as_str().unwrap()));
    assert!(!msg.contains(l3["url"].as_str().unwrap()));
    assert!(msg.contains("Test the smoke alarm"));
    // Done since the link was made: no longer open.
    call(&mut a, "complete", json!({"id": co}));
    let j = call(&mut a, "contractor_jobs", json!({"id": luis}));
    assert_eq!(j["jobs"].as_array().unwrap().len(), 1);
    // Stopped: gone.
    call(&mut a, "revoke_link", json!({"id": l1["id"]}));
    let j = call(&mut a, "contractor_jobs", json!({"id": luis}));
    assert!(j["jobs"].as_array().unwrap().is_empty());
    assert!(j["message"].is_null());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_alarm_log_per_unit_from_completions() {
    let mut a = api();
    init(&mut a);
    let (pid, u2b, u1a) = building(&mut a);
    let smoke = task_titled(&mut a, "Test the smoke alarm");
    let co = task_titled(&mut a, "Test the CO alarm");
    let done = call(&mut a, "complete", json!({"id": smoke}));
    call(
        &mut a,
        "add_details",
        json!({"completion_id": done["completion_id"], "values": {"result": "pass"}}),
    );
    call(&mut a, "complete", json!({"id": co}));
    // A completion logged by mistake is voided (a new record), and left out.
    let wrong = call(&mut a, "complete", json!({"id": co}));
    call(
        &mut a,
        "void_completion",
        json!({"id": wrong["completion_id"]}),
    );
    // The boiler's tasks are not alarm tests.
    let log = call(
        &mut a,
        "alarm_log",
        json!({"property_id": pid, "unit_id": u2b}),
    );
    let lines = log["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 2, "{log}");
    assert_eq!(log["unit_name"], "2B");
    assert_eq!(log["alarms"], 2);
    let s = lines.iter().find(|l| l["kind"] == "smoke").unwrap();
    assert_eq!(s["result"], "pass");
    assert_eq!(s["who"], "Ana");
    assert_eq!(s["room"], "Kitchen");
    assert_eq!(s["unit_name"], "2B");
    // Unit 1A has no alarms.
    let none = call(
        &mut a,
        "alarm_log",
        json!({"property_id": pid, "unit_id": u1a}),
    );
    assert_eq!(none["alarms"], 0);
    assert!(none["lines"].as_array().unwrap().is_empty());
    // The whole building, as a spreadsheet.
    let csv = String::from_utf8(
        a.call_download("alarm_log_csv", json!({"property_id": pid}))
            .unwrap(),
    )
    .unwrap();
    assert!(csv.starts_with("Date,Property,Unit,Room,Alarm,Kind,Task,Result,Done by"));
    assert_eq!(csv.lines().count(), 3, "{csv}");
    assert!(csv.contains(",2B,Kitchen,"));
    assert!(a.call("alarm_log", json!({"unit_id": "nope"})).is_err());
}

/// "Report a problem" stickers (D-352 to D-357), over a real local server:
/// the sticker holds the link plus an opaque hint, the page's manifest
/// lists only the things the household chose (never a private one), a
/// report sent from the sticker arrives about that thing, and a thing
/// marked private later leaves the page at the next check.
#[test]
fn report_a_problem_stickers_from_sheet_to_task() {
    let (url, dir) = server();
    let mut a = api();
    init(&mut a);
    let heater = add_thing(&mut a, "water-heater", "Basement");
    let heater_id = heater["item_id"].as_str().unwrap().to_string();
    let alarm = add_thing(&mut a, "smoke-alarm", "Hallway");
    let alarm_id = alarm["item_id"].as_str().unwrap().to_string();
    let safe = add_thing(&mut a, "water-heater", "Closet");
    let safe_id = safe["item_id"].as_str().unwrap().to_string();
    let mut it: housewright_core::model::Item = a.store().fetch(&safe_id).unwrap();
    it.name = "Gun safe".into();
    it.sensitivity = housewright_core::model::Sensitivity::Sensitive;
    a.store_mut().put(&it).unwrap();
    call(
        &mut a,
        "sync_setup",
        json!({"server": url, "device_name": "Ana's laptop"}),
    );
    let pid = call(&mut a, "status", Value::Null)["property"]["id"].clone();
    let link = call(
        &mut a,
        "create_report_link",
        json!({"property_id": pid, "areas": ["Basement", "Kitchen", "Hallway"], "label": "Stickers", "stickers": true}),
    );
    let lid = link["id"].as_str().unwrap().to_string();
    let plain_url = link["url"].as_str().unwrap().to_string();

    // The sheet lists the property's things, never the private one (only
    // a count), each with a sticker address: the link, a dot, a hint.
    let sheet = call(&mut a, "report_stickers", json!({"link_id": lid}));
    assert_eq!(sheet["private_left_out"], 1);
    let stickers = sheet["stickers"].as_array().unwrap();
    assert_eq!(stickers.len(), 2, "{sheet}");
    assert!(!sheet.to_string().contains("Gun safe"));
    let heater_sticker = stickers
        .iter()
        .find(|s| s["item_id"] == heater_id.as_str())
        .unwrap();
    assert_eq!(heater_sticker["on_link"], false);
    assert_eq!(heater_sticker["code"], "Report a problem");
    let sticker_url = heater_sticker["url"].as_str().unwrap().to_string();
    let (base_part, hint) = sticker_url.rsplit_once('.').unwrap();
    assert_eq!(base_part, plain_url, "the sticker is the link plus a hint");
    assert_eq!(hint.len(), 12);
    assert!(!sticker_url.contains(&heater_id) && !sticker_url.to_lowercase().contains("heater"));
    // Not printable before the link offers the thing; a private thing is
    // refused outright.
    assert!(
        a.call_download(
            "label_sheet_pdf",
            json!({"link_id": lid, "item_ids": [heater_id], "preset": "letter-24-square"}),
        )
        .is_err()
    );
    let e = a
        .call(
            "prepare_report_stickers",
            json!({"link_id": lid, "item_ids": [safe_id]}),
        )
        .unwrap_err();
    assert!(e.message.contains("private"), "{}", e.message);

    // Ready: the manifest now lists the two things, by name, with the
    // room only where it is one of the link's areas.
    let (before_version, _) = {
        let (mut t, _) = Tenant::open(&plain_url);
        t.manifest()
    };
    let ready = call(
        &mut a,
        "prepare_report_stickers",
        json!({"link_id": lid, "item_ids": [heater_id, alarm_id]}),
    );
    assert!(
        ready["stickers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["on_link"] == true)
    );
    assert_eq!(ready["link"]["expires"], link["expires"], "expiry kept");
    let (mut tenant, manifest, version) = Tenant::open_versioned(&plain_url);
    assert!(version > before_version);
    let things = manifest["things"].as_array().unwrap();
    assert_eq!(things.len(), 2, "{manifest}");
    let h = things.iter().find(|t| t["h"] == hint).unwrap();
    assert_eq!(h["area"], "Basement");
    assert!(
        h["name"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("water heater")
    );
    let other = things.iter().find(|t| t["h"] != hint).unwrap();
    assert_eq!(other["area"], "Hallway");
    assert!(!manifest.to_string().contains("Gun safe"));

    // The PDF prints; a link that is not a report link cannot.
    let pdf = a
        .call_download(
            "label_sheet_pdf",
            json!({"link_id": lid, "item_ids": [heater_id, alarm_id], "preset": "letter-24-square"}),
        )
        .unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    assert!(String::from_utf8_lossy(&pdf).contains("Report a problem"));

    // A report from the sticker arrives about the water heater, and a
    // hint that is not on the link (or not a hint at all) is ignored.
    let (st, _, _) = tenant.send(
        &manifest,
        json!({"v": 1, "kind": "report", "area": "Basement", "urgency": "soon",
               "text": "It is leaking.", "thing": hint}),
    );
    assert_eq!(st, 201);
    let (st, _, _) = tenant.send(
        &manifest,
        json!({"v": 1, "kind": "report", "text": "Odd noise", "thing": "AAAAAAAAAAAA"}),
    );
    assert_eq!(st, 201);
    let (st, _, _) = tenant.send(
        &manifest,
        json!({"v": 1, "kind": "report", "text": "Another", "thing": "<b>x</b>"}),
    );
    assert_eq!(st, 201);
    assert_eq!(call(&mut a, "links_check", Value::Null)["new_reports"], 3);
    let reports = call(&mut a, "reports", json!({}));
    let leak = reports
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["text"] == "It is leaking.")
        .unwrap();
    assert_eq!(leak["item_id"], heater_id.as_str());
    assert!(
        leak["item_name"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("water heater")
    );
    for r in reports
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["text"] != "It is leaking.")
    {
        assert!(r["item_id"].is_null(), "{r}");
    }
    // Made into a task, it opens on the thing.
    let owner = call(&mut a, "members", Value::Null)[0]["id"].clone();
    let d = call(
        &mut a,
        "report_to_task",
        json!({"id": leak["id"], "owner_id": owner}),
    );
    let t = call(&mut a, "task", json!({"id": d["task_id"]}));
    assert_eq!(t["card"]["item_id"], heater_id.as_str(), "{t}");

    // The smoke alarm is marked private after printing: the next check
    // takes it off the link and the page stops listing it.
    let alarm_hint = things.iter().find(|t| t["h"] != hint).unwrap()["h"]
        .as_str()
        .unwrap()
        .to_string();
    let mut it: housewright_core::model::Item = a.store().fetch(&alarm_id).unwrap();
    it.sensitivity = housewright_core::model::Sensitivity::Sensitive;
    a.store_mut().put(&it).unwrap();
    // L1: a report already sent from its sticker is not filed under it.
    let (st, _, _) = tenant.send(
        &manifest,
        json!({"v": 1, "kind": "report", "text": "Beeping", "thing": alarm_hint}),
    );
    assert_eq!(st, 201);
    assert_eq!(call(&mut a, "links_check", Value::Null)["new_reports"], 1);
    let beeping = call(&mut a, "reports", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["text"] == "Beeping")
        .unwrap()
        .clone();
    assert!(beeping["item_id"].is_null(), "{beeping}");
    // The page is tidied only after a finished sync (review N-L3).
    call(&mut a, "sync_now", Value::Null);
    let (_, manifest) = Tenant::open(&plain_url);
    assert_eq!(
        manifest["things"].as_array().unwrap().len(),
        1,
        "{manifest}"
    );
    let l: housewright_core::landlord::ShareLink = a.store().fetch(&lid).unwrap();
    assert_eq!(l.shares.things.len(), 1);

    // Stopped: the sticker's link is refused like any other.
    call(&mut a, "revoke_link", json!({"id": lid}));
    assert!(a.call("report_stickers", json!({"link_id": lid})).is_err());
    let _ = std::fs::remove_dir_all(dir);
}

/// A plain report link (no stickers) sends the same manifest as before:
/// no `things` field at all, so older pages and devices see no change.
#[test]
fn a_link_without_stickers_has_no_things_in_its_manifest() {
    let (url, dir) = server();
    let mut a = api();
    init(&mut a);
    let (_t, manifest) = link_setup(&mut a, &url);
    assert!(manifest.get("things").is_none(), "{manifest}");
    let _ = std::fs::remove_dir_all(dir);
}

/// Review of PR #50: M1 (a unit's link offers only that unit's things),
/// M2 (a tenant's own link needs a confirmation), M3 (any change to what
/// the page lists is sent again), M4 (a thing can be taken off a link),
/// L2 (the task takes the thing's own room).
#[test]
fn sticker_links_respect_units_tenants_changes_and_removal() {
    let (url, dir) = server();
    let mut a = api();
    init(&mut a);
    let (pid, b2, _a1) = building(&mut a);
    call(
        &mut a,
        "sync_setup",
        json!({"server": url, "device_name": "Ana's laptop"}),
    );
    let items = call(&mut a, "items", Value::Null);
    let id_of = |room: &str| {
        items
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["room_name"] == room)
            .unwrap_or_else(|| panic!("{room}: {items}"))["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let (kitchen_alarm, boiler) = (id_of("Kitchen"), id_of("Boiler room"));

    // M1: 2B's sticker link lists only 2B's own things.
    let l2b = call(
        &mut a,
        "create_report_link",
        json!({"property_id": pid, "unit_id": b2, "stickers": true, "areas": ["Kitchen", "Hallway", "Boiler room"]}),
    );
    let lid = l2b["id"].as_str().unwrap().to_string();
    assert_eq!(l2b["stickers"], true);
    let sheet = call(&mut a, "report_stickers", json!({"link_id": lid}));
    let listed: Vec<&str> = sheet["stickers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["item_id"].as_str().unwrap())
        .collect();
    assert_eq!(listed.len(), 2, "{sheet}");
    assert!(
        !listed.contains(&boiler.as_str()),
        "the shared boiler is not 2B's"
    );
    let e = a
        .call(
            "prepare_report_stickers",
            json!({"link_id": lid, "item_ids": [boiler]}),
        )
        .unwrap_err();
    assert!(e.message.contains("unit"), "{}", e.message);
    call(
        &mut a,
        "prepare_report_stickers",
        json!({"link_id": lid, "item_ids": [kitchen_alarm]}),
    );
    let (mut tenant, m) = Tenant::open(l2b["url"].as_str().unwrap());
    assert_eq!(m["things"].as_array().unwrap().len(), 1);

    // M3: a rename and a place marked private reach the page at the next
    // check, though no thing was added or taken off.
    let mut it: housewright_core::model::Item = a.store().fetch(&kitchen_alarm).unwrap();
    it.name = "Kitchen smoke detector".into();
    a.store_mut().put(&it).unwrap();
    call(&mut a, "sync_now", Value::Null);
    let (_, m) = tenant.manifest();
    let m: Value = serde_json::from_slice(&m).unwrap();
    assert_eq!(m["things"][0]["name"], "Kitchen smoke detector");
    assert_eq!(m["things"][0]["area"], "Kitchen");
    let mut it: housewright_core::model::Item = a.store().fetch(&kitchen_alarm).unwrap();
    it.location_note = Some(housewright_core::model::Flagged::sensitive(
        "behind the panel".to_string(),
    ));
    a.store_mut().put(&it).unwrap();
    call(&mut a, "sync_now", Value::Null);
    let (v1, m) = tenant.manifest();
    let m: Value = serde_json::from_slice(&m).unwrap();
    assert!(m["things"][0].get("area").is_none(), "{m}");
    // Nothing changed: nothing is sent again.
    call(&mut a, "sync_now", Value::Null);
    assert_eq!(tenant.manifest().0, v1);

    // L2: a report from the sticker that picked another room still makes
    // a task in the thing's own room.
    let hint = m["things"][0]["h"].as_str().unwrap().to_string();
    let (st, _, _) = tenant.send(
        &m,
        json!({"v": 1, "kind": "report", "area": "Hallway", "text": "Chirping", "thing": hint}),
    );
    assert_eq!(st, 201);
    call(&mut a, "links_check", Value::Null);
    let rep = call(&mut a, "reports", json!({}))[0].clone();
    assert_eq!(rep["item_id"], kitchen_alarm.as_str());
    let owner = call(&mut a, "members", Value::Null)[0]["id"].clone();
    let d = call(
        &mut a,
        "report_to_task",
        json!({"id": rep["id"], "owner_id": owner}),
    );
    let t = call(&mut a, "task", json!({"id": d["task_id"]}));
    assert_eq!(t["card"]["room_name"], "Kitchen", "{t}");
    assert_eq!(t["card"]["unit_name"], "2B");

    // N3-L1: the thing is moved out of 2B's rooms before a report about it
    // is made a task: the report no longer names it, the task is not on it.
    let (st, _, _) = tenant.send(
        &m,
        json!({"v": 1, "kind": "report", "text": "Smoke smell", "thing": hint}),
    );
    assert_eq!(st, 201);
    call(&mut a, "links_check", Value::Null);
    let boiler_room: housewright_core::model::Item = a.store().fetch(&boiler).unwrap();
    let mut it: housewright_core::model::Item = a.store().fetch(&kitchen_alarm).unwrap();
    it.room = boiler_room.room;
    a.store_mut().put(&it).unwrap();
    let smell = call(&mut a, "reports", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["text"] == "Smoke smell")
        .unwrap()
        .clone();
    assert!(smell["item_id"].is_null(), "{smell}");
    let d = call(
        &mut a,
        "report_to_task",
        json!({"id": smell["id"], "owner_id": owner}),
    );
    let t = call(&mut a, "task", json!({"id": d["task_id"]}));
    assert!(t["card"]["item_id"].is_null(), "{t}");

    // M4: taken off the link, the page no longer lists it.
    let out = call(
        &mut a,
        "remove_report_stickers",
        json!({"link_id": lid, "item_ids": [kitchen_alarm]}),
    );
    assert!(
        out["stickers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["on_link"] == false)
    );
    let (_, m) = tenant.manifest();
    let m: Value = serde_json::from_slice(&m).unwrap();
    assert!(m.get("things").is_none(), "{m}");

    // M2: a tenant's own link (not made for stickers) needs a confirmation.
    let tenants = call(
        &mut a,
        "create_report_link",
        json!({"property_id": pid, "areas": ["Boiler room"]}),
    );
    assert_eq!(tenants["stickers"], false);
    let e = a
        .call(
            "prepare_report_stickers",
            json!({"link_id": tenants["id"], "item_ids": [boiler]}),
        )
        .unwrap_err();
    assert_eq!(e.code, "confirm_shared");
    let ok = call(
        &mut a,
        "prepare_report_stickers",
        json!({"link_id": tenants["id"], "item_ids": [boiler], "confirm_shared": true}),
    );
    assert!(
        ok["stickers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["item_id"] == boiler.as_str() && s["on_link"] == true)
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Review of PR #50, second round. N-L3: the page is tidied only after a
/// finished sync, and not while a thing on the link is missing from this
/// device; a report's thing missing here is kept. N-L2: a thing confirmed
/// removed leaves the link. N-L1: when another device's update left the
/// server with an older list, the next sync sends it again.
#[test]
fn sticker_pages_follow_the_server_and_wait_for_sync() {
    let (url, dir) = server();
    let mut a = api();
    init(&mut a);
    let heater = add_thing(&mut a, "water-heater", "Basement")["item_id"]
        .as_str()
        .unwrap()
        .to_string();
    let furnace = add_thing(&mut a, "furnace", "Basement")["item_id"]
        .as_str()
        .unwrap()
        .to_string();
    call(
        &mut a,
        "sync_setup",
        json!({"server": url, "device_name": "Ana's laptop"}),
    );
    let pid = call(&mut a, "status", Value::Null)["property"]["id"].clone();
    let link = call(
        &mut a,
        "create_report_link",
        json!({"property_id": pid, "areas": ["Basement"], "stickers": true}),
    );
    let lid = link["id"].as_str().unwrap().to_string();
    call(
        &mut a,
        "prepare_report_stickers",
        json!({"link_id": lid, "item_ids": [heater]}),
    );
    let (mut tenant, _) = Tenant::open(link["url"].as_str().unwrap());
    let names = |t: &mut Tenant| -> Vec<String> {
        let (_, m) = t.manifest();
        let m: Value = serde_json::from_slice(&m).unwrap();
        m["things"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|x| x["name"].as_str().unwrap().to_string())
                    .collect()
            })
            .unwrap_or_default()
    };

    // A rename: a link check on its own (no sync) does not tidy.
    let mut it: housewright_core::model::Item = a.store().fetch(&heater).unwrap();
    it.name = "Basement water heater".into();
    a.store_mut().put(&it).unwrap();
    call(&mut a, "links_check", Value::Null);
    assert_ne!(names(&mut tenant), ["Basement water heater"]);
    // A thing on the link that this device has not received yet: the
    // page is left alone until it has.
    let mut l: housewright_core::landlord::ShareLink = a.store().fetch(&lid).unwrap();
    let unknown: housewright_core::ids::ItemId = housewright_core::ids::ItemId::new();
    l.shares.things.push(unknown);
    a.store_mut().put(&l).unwrap();
    call(&mut a, "sync_now", Value::Null);
    assert_ne!(names(&mut tenant), ["Basement water heater"]);
    // A report from that thing's sticker keeps its thing, to name it once
    // the record arrives.
    let secret = housewright_crypto::link::LinkSecret::from_token(&l.secret.value).unwrap();
    let (_, m) = tenant.manifest();
    let m: Value = serde_json::from_slice(&m).unwrap();
    let (st, _, _) = tenant.send(
        &m,
        json!({"v": 1, "kind": "report", "text": "Noise", "thing": secret.thing_hint(&unknown.to_string())}),
    );
    assert_eq!(st, 201);
    call(&mut a, "links_check", Value::Null);
    let rep = call(&mut a, "reports", json!({}))[0].clone();
    // Kept on the record, shown only once the thing is here and fits the
    // link (review N3-L1).
    assert!(rep["item_id"].is_null(), "{rep}");
    let rec: housewright_core::landlord::LinkReport =
        a.store().fetch(rep["id"].as_str().unwrap()).unwrap();
    assert_eq!(rec.item, Some(unknown));
    // Once it is gone from the link, the next sync brings the page up to date.
    let mut l: housewright_core::landlord::ShareLink = a.store().fetch(&lid).unwrap();
    l.shares.things.retain(|i| *i != unknown);
    a.store_mut().put(&l).unwrap();
    call(&mut a, "sync_now", Value::Null);
    assert_eq!(names(&mut tenant), ["Basement water heater"]);

    // N-L1: another device that had not seen the sticker extends the link,
    // so the server serves its list (without the furnace); this device's
    // record still has the furnace, and its next sync sends it again.
    call(
        &mut a,
        "prepare_report_stickers",
        json!({"link_id": lid, "item_ids": [furnace]}),
    );
    assert_eq!(names(&mut tenant).len(), 2);
    let mut b = pair(&mut a, "Ben");
    call(&mut b, "sync_now", Value::Null);
    let mut lb: housewright_core::landlord::ShareLink = b.store().fetch(&lid).unwrap();
    lb.shares.things.retain(|i| i.to_string() != furnace);
    b.store_mut().put(&lb).unwrap();
    call(&mut b, "extend_link", json!({"id": lid, "days": 365}));
    assert_eq!(
        names(&mut tenant).len(),
        1,
        "the race left the server behind"
    );
    // Ben's record change never reaches Ana in this test: she only sees
    // that the server's page differs from her records.
    call(&mut a, "sync_now", Value::Null);
    assert_eq!(
        names(&mut tenant).len(),
        2,
        "the page matches the records after a sync"
    );

    // N-L2: a thing confirmed removed leaves the link at the next sync.
    a.store_mut()
        .delete(housewright_core::model::EntityKind::Item, &heater)
        .unwrap();
    call(&mut a, "sync_now", Value::Null);
    let la: housewright_core::landlord::ShareLink = a.store().fetch(&lid).unwrap();
    assert!(!la.shares.things.iter().any(|i| i.to_string() == heater));
    assert!(
        !names(&mut tenant)
            .iter()
            .any(|n| n.contains("water heater"))
    );

    // N3-L2: a thing that never arrives does not freeze the link: a thing
    // marked private still leaves the page, the missing one stays listed.
    let mut l: housewright_core::landlord::ShareLink = a.store().fetch(&lid).unwrap();
    l.shares.things.push(unknown);
    a.store_mut().put(&l).unwrap();
    let mut it: housewright_core::model::Item = a.store().fetch(&furnace).unwrap();
    it.sensitivity = housewright_core::model::Sensitivity::Sensitive;
    a.store_mut().put(&it).unwrap();
    call(&mut a, "sync_now", Value::Null);
    assert!(
        names(&mut tenant).is_empty(),
        "the private furnace left the page"
    );
    let la: housewright_core::landlord::ShareLink = a.store().fetch(&lid).unwrap();
    assert_eq!(la.shares.things, vec![unknown]);
    let _ = std::fs::remove_dir_all(dir);
}
