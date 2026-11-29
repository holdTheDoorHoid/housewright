# Housewright sync client review (crates/sync/src, crates/api/src/sync.rs, crates/api/src/hosting.rs), main @ 2083c66

High 2, Medium 2, Low 5, Info 4.

## SY-1 (High): server-driven loops with no end, while the global Api lock is held, freeze the app on every launch
Where:
- crates/sync/src/client.rs:707-769 (pull): loop has no iteration cap / progress check. A page with more:true and batches:[] loops forever at the same cursor. :736-740: page.head < st.cursor resets cursor to 0 and continues; a server alternating head loops forever.
- client.rs:575-667 (push): on 409 chain (:634-653) client asks for the chain head. Server that accepts batch 1, answers chain to batch 2+, reports {seq:0} makes the client set acked_seq=0 and resend 1, 2, 1.. forever (each pass st.save writes SQLite).
- Amplifiers in the same lock: download tries every name in hw-copies header (:1489-1529), no limit; resolve_held (:1057-1083) up to last_seq requests per received batch of a removed device; ChainHead.missing (:559-569) unbounded.
- The lock: app/src-tauri/src/core.rs:16,33-67 static CORE: Mutex<Option<(PathBuf, Api)>>; every command holds it for the whole call; sync_now and sync_quietly (crates/api/src/sync.rs:278-288, 338-351) do all network I/O inside it; app/src/lib/sync.ts:75-92 syncs at launch and every 120 s.
Attack: server answers GET /v1/s/{space}/ops with {"batches":[],"more":true,"head":<cursor>,"roster_version":0} inside the timeout. Every other command blocks on CORE.lock() incl. "Stop syncing"; repeats at every launch. An honest slow server stalls the UI up to 60 s per request (native.rs:14); with the pull retry ladder (:727-730) about 8 minutes.
Fix (both parts):
1. Bound every server-driven loop: pull: cursor must rise strictly on every page carrying batches; a page with more:true must make progress; at most one head<cursor reset per sync; cap pages per sync. push: at most one chain recovery per sync, never lower acked_seq twice in one sync. Cap copies, missing (1000, as the wire comment promises), resolve_held fetches. Overall time budget for sync() (e.g. 5 minutes).
2. Do not hold the global Api mutex across network I/O (release around HTTP, or run sync on its own Store connection; SQLite WAL allows it). At minimum let sync_stop and read-only commands proceed while a sync runs.
Test: fake Transport answering more:true forever; one playing the chain/{seq:0} ping-pong: sync() ends with an error within N calls. A second thread calling a command while the transport is blocked gets the lock.

## SY-2 (High): the hosting server controls reminder consent; a compromised hosting server collects every hosted household's task titles
Where: crates/api/src/hosting.rs:535-570 (upload_reminders): fetches destination list from the server (c.destinations(store)?), keeps those the server marks verified, adds titles where the server says so (title: d.include_title.then(...)). Both flags from server's DestinationView (crates/crypto/src/wire.rs:606-613). hosting_after_sync (:508-529) runs this on every sync whenever server-reported plan.state is trial/active/past_due. Nothing checks this device ever switched an extra on or chose titles.
Attack: broken-into hosting server adds a made-up destination {id:"x", channel:"email", shown:"", include_title:true, verified:true}, reports plan active. Next sync every device PUTs /extras/destinations/x/reminders with its person's next 60 days of due times and task titles (reminders.rs:187).
SECURITY.md contradicts (line ~1076, D-214: titles only if switched on and ticked).
Fix: keep consent on the device. When adding a destination succeeds store hosting:dest:<id> = {channel, include_title} and the extra's on/off state locally. Upload only to ids in that local set, include_title from the local record, only while the extra is on locally. Clear on extras_remove / extra off. Consider leaving tasks of sensitive things out of titles.
Test: crates/api/tests/hosting.rs: fake server lists an extra destination with include_title:true and flips the real one to true: no PUT to the made-up id; the real destination's titles are None.

## SY-3 (Medium): one bad attachment hash from any member stops file sync on every device
client.rs:1437-1449: download loop does `if blobs.has(hash)? { continue; }`; DirBlobs::has (crates/core/src/blobs.rs:62-68, 139-142) returns Err for anything not 64 lowercase hex, so `?` aborts sync_files and sync() returns Err. Synced attachments never validated: Attachment::validate (model.rs:946) only runs on local create (records.rs:106), not in apply_synced_ops (store.rs:558-588). referenced() (blobs.rs:242-251) returns every live attachment's hashes unfiltered.
Attack: member device (incl. limited member / HA bridge) syncs its own attachment record with thumb_sha256:"0". Sorts first; on every other device the download loop fails on its first item forever; every sync ends in error; manual Sync now also skips links_check and hosting_after_sync (api/src/sync.rs:341-344).
Fix: skip and count any wanted hash that fails is_hash in sync_files; run entity validate() on synced records in apply_synced_ops (at least attachments), refuse the op as rejected.
Test: sync one op with thumb_sha256:"0" from a member + one genuine photo: other device still downloads the photo and sync() returns Ok.

## SY-4 (Medium): held-batch tables can grow without limit (insider + colluding server), never cleared
client.rs:874-881 with hold() :1978-2004: any validly signed batch (<=1 MiB) with seq > head.seq+1 stored as gap:{dev}:{seq}, one per number, no upper bound on seq or count; removed only when drain_gap reaches them (:1006-1033); after device removal nothing touches its gap: keys. Removed devices :883-918: room is (r.last_seq - head_seq)*4 entries (~1.4 MB JSON each); for 2000 batches ~11 GB on each new/restored device. sync_keys scans the whole table each call (store.rs:651-657).
Fix: hold gap: batches only within a window (head.seq + 64); byte budget for gap:+held: per device and total (e.g. 64 MB); at most one extra candidate per number for removed devices; purge a device's gap: keys when it becomes removed.
Test: colluding server injects 500 far-ahead signed batches from a member: gap: row count stays within window; removing the member leaves no gap: rows.

## SY-5 (Low): history batches before the last are applied before the history commitment is checked
client.rs:1357-1379: batch counts as history when signer is founder and device_seq <= history_batches; only the last (device_seq == history_batches) is compared with genesis.history_head. Batches 1..N-1 applied as soon as each links (:864-873), authorship check skipped (:1366-1379). Founder device + colluding server can show a joining device forged history in other members' names.
Fix: hold all history batches until the whole chain 1..N is present and hashes back to history_head, then apply in order (same walk as resolve_held).
Test: colluding server shows a new device a forged founder batch 1 of 3 written in member M's name: nothing from it applied.

## SY-6 (Low/Medium; same as SH-3): redirects followed with signed headers to any host incl. plain http
native.rs:21-28 keeps ureq 3.5.2 defaults (10 redirects, https_only off; ureq-3.5.2/src/config.rs:1069-1077). ureq-proto 0.7.1 strips only Authorization, Cookie, Content-Length; hw-* headers kept. Fix: max_redirects(0) (+ https_only except loopback), treat 3xx as error; separate https-only agent that may follow redirects for get_public if needed.
Test: local server answering 302 Location: http://127.0.0.2/x: 302 returned as error, second host gets no request.

## SY-7 (Low): server- and member-controlled text shown as app messages (phishing route for the recovery key)
lib.rs:125-130 "The sync server refused: {message}" any length; client.rs:101-104 from_json puts serde error text (quotes the offending string) into the message; pairing.rs:281-283 "Unexpected invitation state '{other}'". Stored as last error (api/src/sync.rs:219). Device names no length/char limit (pairing.rs:448), shown in notices (client.rs:1286, 2088-2129).
Fix: fixed text per known error code; unknown codes show the code only ([a-z_], max 32), never the server's message; drop serde detail; limit device names to 64 chars and strip control/bidi (reuse landlord::clean_text).

## SY-8 (Low): unreadable batches keyed by the server's sequence number
client.rs:1134-1141 stores under unread:{p.seq} (server-chosen; restarts after a restore). Second overwrites first; lost for good. Fix: key as unread:{device}:{device_seq:020}.

## SY-9 (Low): little limit on what responses can make the client allocate/fetch
native.rs:46-51 reads up to 64 MB per response for every endpoint; hw-copies header unlimited; ChainHead.missing unlimited; refresh verifies every roster in a list of any length. Fix: body limit per call: 1 MB small JSON, 8 MB pull pages, 26 MB files, 4 MB tenant-page files; cap copy list and missing.

## SY-10 (Info): arithmetic on server/owner-supplied u64
client.rs:644 (head.seq + 1), :651 (seq - head.seq - 1), :898 ((last_seq - head_seq) * 4). Use checked/saturating; refuse a chain head greater than this device's next number.

## SY-11 (Info): request signature not bound to the server address; move_server "proof" proves nothing
Fix: add server origin+base path (or server id from /v1/health) to the signed transcript [protocol change; server too]; in move_server fetch the roster and require it to equal the local chain.

## SY-12 (Info): tenant-page check easy to fingerprint (ureq UA); "stop syncing" erases the page-release floor and sticky hosted flag
hosting.rs:327-362; sync_forget (core/src/store.rs:689-696) deletes hosting:page_min_release:* and hosting:hosted:* (api/src/sync.rs:480-488 restores only the session). Fix: keep hosting:* keys through sync_forget (or move to meta); browser-like headers.

## SY-13 (Info): payment-host allow-list admits any Paddle seller's checkout
hosting.rs:382-429. Fix: require the _ptxn=txn_ form / own payment-link domain.

## Solid
Key envelopes, roster verification, pairing, recovery, file paths (no server name becomes a path), SQL, batch checks (except SY-5), stop syncing wipe (except SY-12), check_server_url/check_open_url, panics.
