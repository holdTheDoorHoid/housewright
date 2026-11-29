# Housewright Phase 12 report links and job links: independent security review

Branch `phase-12-landlord`, worktree `/home/hoid/Desktop/hw-landlord`, HEAD `0539e11`. Reviewed 2026-11-28.

**Scope.** Commits `64f2100..HEAD`, plus the link cryptography and records that arrived in `64f2100` itself:

- `crates/crypto/src/link.rs`
- `crates/core/src/landlord.rs`
- `crates/server/src/links.rs`, `limit.rs`, `lib.rs`, `handlers.rs` (quota)
- `crates/server/page/*` (the tenant and contractor page)
- `crates/sync/src/links.rs`
- `crates/api/src/landlord.rs`
- `crates/media/src/photo.rs` (the decoder the link photos go through)
- the Svelte link and report screens
- `docs/SECURITY.md` ("Phase 12: report links and job links"), D-179..D-188, `docs/FILE-FORMAT.md` v11, `docs/SELF-HOSTING.md`

**Method.** I read the code first, then checked the documents against it. Nothing in the worktree was changed except this file.

Tests run, all passing:

- `cargo test -p housewright-crypto --test link_vectors` (1)
- `cargo test -p housewright-sync --test links` (6)
- `cargo test -p housewright-api --test landlord` (6)
- `npx vitest run src/lib/link-crypto.test.ts` (4)

Scratch programs in the session scratchpad:

- `js2rs/seal.mjs` plus a small Rust program: the page's JavaScript seals a submission, and `housewright-crypto` opens it.
- `js2rs/size.mjs`: wire sizes of real page submissions (L2).
- `bomb/`: a verbatim copy of `photo::decode`/`fit`/`prepare` against `image 0.25.10` (M3).
- A local `housewright-server` (debug build of HEAD, `HW_BEHIND_PROXY=true`) hit with `curl` (M1).

## Verdict for the owner (plain language)

**Ship after fixes.**

The encryption is sound, and it does what SECURITY.md says:

- The server cannot read what tenants and contractors send. It cannot forge a report or change one either.
- Someone holding a link cannot read what anyone else sent through it.
- The page cannot be made to run injected code: it builds no HTML from text, and its Content Security Policy is strict.
- The browser half and the Rust half really do agree. I sealed a report in the page's JavaScript and opened it in Rust.
- A contractor's "done" never becomes a completion without a household member's tap.

I found nothing that lets an outsider read household data. The problems are about **keeping the service working** under abuse:

1. **Anyone can switch off tenant reporting for every household on a server for as long as they keep going (M1).** This needs no link at all, only some junk requests from about twenty addresses. One home internet connection with IPv6 already has hundreds of usable addresses. I demonstrated this on a local server.
2. **One leaked link can fill the household's storage space and stop its sync (M2).** What arrives through links counts against the household's space on the server. The household has no way to delete it there: it stays for 90 days after the link is stopped.
3. **A crafted photo makes the household's device use about half a gigabyte of memory (M3).** A 381 KB photo file did this in my test. On a phone or in the web app, that may crash the app. If it does, the same report comes back at every check and crashes it again.

There are also smaller issues:

- **Job links ignore "sensitive" on the thing itself (L1).** Say the job is about a thing marked sensitive, such as a safe. The link still names it and the room it is in, because "where it is" is ticked by default. It also offers its photos.
- **Some reports with 3 or 4 photos are lost silently (L2).** The tenant is told "Sent" but the household never sees the report.
- **"Stop this link" depends on one device (L3).** Only the device that pressed it ever tells the server. If that phone stays offline or is lost, the link keeps working on the server.

## Findings

### High

None.

### Medium

#### M1. Unauthenticated requests drain the server-wide link rate limits: tenant reporting can be denied for every household. **Confirmed** (demonstrated)

- Where:
  - `crates/server/src/links.rs:482`, `:503`, `:548`: `s.limit(...)` runs before any check of the link or its token.
  - `crates/server/src/limit.rs:40-41`, `:52-53`, `:84-92`: global buckets, `link-send` 100 then 20 a minute, `link` 600 then 300 a minute.
- **What is wrong.** Each request first takes one token from its address's bucket, then one from the global bucket for that purpose. This happens for requests to unknown link ids and with wrong tokens too. A link-holding tenant is a minority of the traffic an attacker can make. Per-address keys are /64s for IPv6 (`limit.rs:19-31`), so an attacker with a /56 has 256 keys and one with a /48 has 65,536. The global bucket is shared by every household on the server.
- **Attack.** Each address sends POSTs to `/v1/l/<any 32 hex>/reports` with body `{}`. Once the global bucket is drained, every tenant on the server gets 429 ("too many attempts") when sending, emergencies included. The attacker keeps it drained with 20 requests a minute spread over 20 /64s. Draining `link` (300 a minute from about 10 addresses) also stops every link page from opening and every reply from being read. The attacker needs no link and learns nothing; this is pure denial of service.
- **Confirmed.** Local server, `X-Forwarded-For` set to 130 different `2001:db8:0:N::1` addresses: 100 answers of 400, then 30 of 429. A request from a fresh IPv4 address then got `{"error":{"code":"rate_limited",...}}`. The same happened for `GET /v1/l/<id>` (900 requests from 900 /64s over 1.4 s: 863 answers of 429, then 429 for a fresh address).
- **Fix.**
  - Check the link first: `check_link` costs one indexed lookup and one SHA-256. Spend global link budget only for requests that carry a valid `hw-link-token`.
  - Unknown or wrong-token requests can have their own per-address bucket and a separate global bucket. Draining that one then cannot block real link holders.
  - The per-link quotas (10 a day, 300 in all) already bound what one valid link can send. So the global `link-send` ceiling can be dropped for valid links, or made per link.

#### M2. Link traffic counts toward the household's storage quota, and the household cannot free it: a leaked link can stop the household's sync for months. **Confirmed** (code reading and arithmetic; not run end to end)

- Where:
  - `crates/server/src/links.rs:79-97` (`usage` sums every report and reply of the space, stopped links included)
  - `:528` (`quota_check` on submit)
  - `crates/server/src/handlers.rs:841-842` (link bytes added to the household's usage)
  - `handlers.rs:616` (batch upload refused with 507 when over quota)
  - `links.rs:99-117` (the only `DELETE FROM link_reports` is `purge`, 90 days after the link ended)
- **What is wrong.** The household's devices fetch reports (`inbox`) but never acknowledge them, so the server keeps every report. Deleting a spam report in the app writes a tombstone in the household's own data only. Stopping the link refuses new reports, but what already arrived stays for 90 days.
- **Attack.** Someone photographs the QR code on a fridge. Each day they send the link's 10 reports of about 3.3 MB (`SUBMISSION_BYTES`), sealed with a valid tag (anyone with the link can make one). That is 33 MB a day, and 300 reports (about 1 GB) in all per link. With the default quota of 2 GB, two leaked links, or one on a server with a smaller `--household-quota-mb`, fill the household's space. From then on `put_batch` answers 507 and the household's own sync stops.
  - The household stops the links. That does not free the space, so sync stays broken for 90 days. The other way out is the operator editing the database.
  - The household's devices drop reports that arrived after the stop, but the server still keeps them (and see L3: a stop that never reached the server).
  - SECURITY.md says "the worst a link holder can do is fill the inbox up to the link's limits". In fact the worst is stopping the household's sync.
- **Fix** (any of these, ideally the first two):
  - Give link data its own quota, separate from the sync quota, so it can never block batches.
  - Add a signed `DELETE /v1/s/{space}/links/{id}/reports/{report}`, or an acknowledge cursor, that the household's devices call after importing or deleting a report. The server can then drop the ciphertext; the replies can stay.
  - When a link is stopped, delete at once any reports that arrived after `revoked_ms`.

#### M3. Hostile photos: 1500x memory amplification in the decoder on household devices, with a likely crash loop. **Confirmed** (memory and time measured natively; a crash on a phone or in WASM is not tested)

- Where:
  - `crates/api/src/landlord.rs:1467-1474` (every photo goes to `photo::prepare`)
  - `crates/media/src/photo.rs:24` (`MAX_PIXELS` = 50 MP)
  - `photo.rs:54-74`, `:76-89`, `:112-125`
  - `landlord.rs:1401-1408` (the inbox cursor is saved only after `import_item` returns)
- **What is wrong.** The only bound is the 50-megapixel check. A link photo may be up to 1.5 MB (`limits::PHOTO_BYTES`), but a PNG compresses enormously. A 7000 x 7000 16-bit RGBA PNG of zeros is 381 KB; decoded it is 392 MB (`ImageRgba16`), still under `image`'s default 512 MiB `max_alloc`. `flatten` then makes an 8-bit RGBA copy (196 MB) and an RGB copy (147 MB), and `fit` makes a resize buffer. A report may carry four such photos, decoded one after another.
- **Attack.** A link holder skips the page and sends four of these PNGs.
  - Each one costs every household device that imports the report about 565 MB of peak memory and over a second of CPU (native, optimised). The web app's WebAssembly core and a phone will be slower.
  - In the web app, the core runs in WebAssembly (`app/src/lib/api/worker.ts`). There a failed allocation aborts the module, and on Android the app may be killed.
  - If the import dies, the cursor (`links_inbox_after`) is never advanced, so the same item is fetched and decoded again at the next check. That happens after every sync. Stopping the link does not help, because the report arrived before the stop. The household cannot delete the report either: it was never imported.
- **Confirmed.** `bomb/` copies `decode`, `flatten`, `fit`, `encode_jpeg` and `prepare` verbatim and links `image = "=0.25.10"` with the same features. Result: `file bytes: 380821`, `prepared in 1.33s`, `peak RSS 564 MB`. That `import_item` reaches this code for any bytes that `sniff_image` accepts (JPEG, PNG or WebP magic) I confirmed by reading the code.
- **Fix.**
  - The page never sends more than 1600 px on a side. So for link photos, refuse anything over about 2048 px on either side before decoding: `decoder.dimensions()` is already read.
  - Also set `image::Limits { max_alloc: Some(64 MiB), max_image_width/height: Some(4096) }` on the `ImageReader` for all untrusted decodes.
  - Accept only JPEG from links: the page always sends JPEG, so PNG and WebP add attack surface for nothing.
  - Save the inbox cursor, or a per-item "attempted" mark, before decoding photos. A poison item is then refused once, not forever.

### Low

#### L1. Job links ignore whole-item sensitivity. **Confirmed** (code reading)

- Where:
  - `crates/api/src/landlord.rs:1161-1176` (`place` = item name plus room when `include_place`)
  - `landlord.rs:1193-1207` (photos checked only for the attachment's own flag)
  - `app/src/screens/JobLink.svelte:17`, `:27-29` ("where it is" is ticked by default; offers the item's non-sensitive photos)
- **What is wrong.** `Item.sensitivity` is documented as "whole-item sensitivity (e.g. a safe, jewellery)". The rest of the app honours it: `plan.rs:492-493` marks such a plan pin sensitive, and `contractors.rs:661-680` hides such items from limited members. `create_job_link` never looks at it. The room and name of a sensitive item, and photos attached to it (photos are not marked sensitive by default), go into a manifest. Anyone holding the job link can read that manifest: the contractor, their staff, or whoever the URL reaches. D-184 promises "never one marked sensitive". That holds for the photo's own flag, but not for a photo of a sensitive thing.
- **Attack.** The task is "Service the gun safe dehumidifier" and is sent to a contractor with the defaults. The link shows "Gun safe, Basement storage room", plus a photo of the safe.
- **Fix.** When the task's item (or room) is sensitive: refuse `include_place`, or require an explicit confirmation. Refuse the item's photos unless the household confirms each one. Add a test.

#### L2. Some reports the tenant is told were sent are silently dropped by the household. **Confirmed** (measured with the page's own code)

- Where:
  - `crates/server/page/report.js:15`, `:157` (page allows 3,000,000 bytes of JPEG in total)
  - `crates/server/src/links.rs:45` (server accepts up to 3,300,000 bytes of ciphertext)
  - `crates/core/src/landlord.rs:289` and `crates/api/src/landlord.rs:1456` (household refuses over 3,211,264)
- **What is wrong.** The three limits disagree, and photos grow by 4/3 as base64 inside the JSON. Ciphertext between 3,211,265 and 3,300,000 bytes is stored by the server (201, the tenant sees "Sent. Thank you."). Then every household device refuses it and only adds one to `links_refused`. Above that, the server answers 413 and the tenant sees "It could not be sent", which wrongly suggests a connection problem.
- **Confirmed.** `size.mjs` uses the page's real `sealSubmission`. Four photos of 610,000 bytes (2.44 MB in total, which the page allows) give a wire of 3,256,449 bytes: the server accepts it and the household refuses it. Four of 620,000 give 3,309,697: the server answers 413. Phone photos at 1600 px and quality 0.8 often fall in this range.
- **Fix.** Use one limit everywhere: server limit = household limit. Have the page compute the sealed size (it has the wire before posting) and shrink photos (lower quality or smaller edge) until it fits, or tell the tenant plainly that the photos are too large.

#### L3. "Stop this link" reaches the server only from the device that pressed it. **Confirmed** (code reading)

- Where: `crates/api/src/landlord.rs:1266-1295`. The pending stop lives in the device-local `meta` table (`PENDING_REVOKE`), and FILE-FORMAT.md says that table is never synced.
- **What is wrong.** `revoked_at` syncs to the other devices, but only the stopping device's `retry_revokes` ever calls `DELETE`. Say that device was offline when Stop was pressed, then lost, reset, or left switched off. The server then keeps serving the manifest, accepting reports (which count toward the quota, M2) and showing replies until the link expires, up to 400 days. The household's devices quietly drop what arrives, but the sender's page keeps working. D-182 promises "on the server (retried when offline)".
- **Fix.** In `retry_revokes`, treat every link with `revoked_at` set as pending on every device: the server's DELETE is idempotent. Remember success with a per-device "done" mark, not with the absence of a key. (Today success writes `""`, which is still `Some`, so each device re-sends DELETE for every stopped link at every check: see N4.)

### Notes

- **N1. SECURITY.md under-states what a job link shows** (confirmed).
  - The manifest title is `"<task> at <property name>"` (`landlord.rs:1228`), so the contractor sees the property's name, which is often its street address.
  - The manifest also lists what the task needs: part names and sizes (`:1224`).
  - SECURITY.md's "What a leaked link exposes" lists neither.
  - The tenant page also keeps the first 80 characters of every report in plain text in localStorage (`report.js:190`), not only the reply secret.
  - It puts the property title in `document.title` (`report.js:416`), so it appears in browser history. The full link (with its secret) is in history too.
  - Document all of these.
- **N2. Manifest limits disagree** (confirmed): the household allows 3 MiB (`core/landlord.rs:291`), the server 2.5 MB (`server/links.rs:44`). A large job manifest fails with a server error instead of "include fewer photos". It is unlikely at 1024 px and quality 75.
- **N3. "Extend" drops a job link's photos** (`landlord.rs:1330`, `photos: vec![]`). This is functional, not security, but the contractor's page silently loses them.
- **N4. Stopped links are re-sent DELETE forever** (see L3): `set_meta(key, "")` followed by `meta(...).is_none()`.
- **N5. Reports for a link this device does not know yet are skipped for good** (`landlord.rs:1434-1436`, then the cursor advances). If the inbox is fetched before the `share_link` record has synced, that device never imports those reports; another device must. This affects availability only.
- **N6. `clean_text` misses some invisible characters**: zero-width characters (U+200B-U+200D, U+2060) and U+2028/U+2029. Rendering is text-only, so this is cosmetic (homoglyph or spoofing within a message).
- **N7. A malformed `%` escape in the fragment breaks the page**: `decodeURIComponent` (`report.js:379`) throws, start() fails and the page stays on "Opening…".
- **N8. Keep the web app off the `/l/` origin.** The page shares its origin with the whole sync API. That is fine today: every other response is JSON or `application/octet-stream`, with `nosniff`. But if a self-hoster ever serves the household web app (with its OPFS database and keys) from the same origin, a future page bug would reach household keys. Say so in SELF-HOSTING.md.
- **N9. The Permissions-Policy is looser than described.** SECURITY.md says it "allows only the camera". In fact it only denies geolocation and microphone, and grants `camera=(self)`, which the page does not use (it uses `<input type=file>`). `camera=()` plus denying the remaining powerful features would match the claim.
- **N10. Large bodies are read before the rate limit.** Axum reads the whole body (up to 4.4 MB on the submit route) before `s.limit`. Many concurrent unauthenticated uploads cost memory. This is speculative; a reverse proxy usually bounds it.
- **N11. A job can get more than one completion.**
  - `confirm_job` does not require the update's `done` flag (the interface does: `Report.svelte:126`).
  - "Only once" is per update and per device. Two devices confirming offline, or a contractor sending "done" twice (two updates, two buttons), give two completions for one task. Both are append-only and attributed, so no record is corrupted; only the history is doubled.
  - Consider refusing a confirmation when the link already has a confirmed completion, unless the member confirms again.
- **N12. Unknown id and wrong token differ in timing** (one SHA-256 and a row fetch). Link ids are 128-bit, so this is not a usable oracle. No action needed.

## Claims in SECURITY.md checked and found true

- Derivations match the code and the JavaScript. Specifically:
  - `link_id`, `k(label)`, `server_token`, `content_key`, `auth_key`
  - the manifest wire format and AAD
  - the submission's ECDH, its HKDF info binding `report_id`, `e_pub` and `pk`, its AAD binding `link_id`, `report_id` and `e_pub`, its HMAC tag over `n` and `ct`, and the wire layout
  - reply keys and the reply AAD binding `reply_id`

  Checked in `link.rs` against `link-crypto.js`. The JavaScript to Rust direction was confirmed by my scratch program, the Rust to JavaScript direction by the vector test.
- Only Web Crypto in the page; RustCrypto `p256` 0.14 and `aes-gcm` 0.11 in Rust. Every key has one purpose. Nonces are 96 random bits under keys that seal at most a few dozen messages. `e_pub` is validated on the curve (`PublicKey::from_sec1_bytes`). The tag is compared in constant time before decryption.
- Submissions are padded to 4096-byte blocks (vitest checks it; verified in Rust `pad`).
- Someone with only the link cannot read other reports (no `d`). The server cannot forge reports (no `S`) or read anything. A report moved to another report id or another link fails.
- Household checks run in the documented order: unknown link, stop and expiry by local record, already imported (tombstones count), size, tag, AEAD, version, kind, photo count and size, reply secret, empty. Text is cleaned and capped; the area must be one the link offered. Refused items are counted.
- Photos are drawn on a canvas in the page and re-encoded on the household device (camera metadata dropped). Files that are not JPEG, PNG or WebP are dropped.
- Text only, everywhere:
  - no `{@html}` of outside text (the only uses are QR SVGs the app draws)
  - `textContent` only in the page; no `innerHTML`, `eval` or inline handlers
  - `tel:` links reduced to digits and one leading `+`
  - Typst strings through `typeset::lit`
  - CSV cells starting with `= + - @`, tab or CR prefixed (a purely numeric cell such as `-12.50` is exempt and harmless)
- Page headers are exactly as listed, including `Cache-Control: no-store` (set globally in `lib.rs:434`). Verified with `curl` against a local server. Requests use `credentials: 'omit'` and `no-referrer`. The fragment is never sent. The server logs no requests, link ids or tokens.
- Route authorisation matches the table. Writer roles only: limited members and recovery are refused by `need_writer`. Another household gets 404 (`own_link`) and cannot read the inbox. An id taken by another household gives 409.
- Tokens are compared as SHA-256 values in constant time (`token_matches`). An unknown id and a wrong token give the same 404 body. Stopped or expired gives 410 only to a token holder.
- Stopping deletes the manifest at once and refuses the manifest, new reports and reply reads. A link's data is purged 90 days after it ended.
- Limits are as listed: 200 running links per household; 2.5 MB manifest; 3.3 MB report; 10 reports per day and 300 in all per link; 50 replies of at most 16 KB; per-address 10 then 1 a minute and 60 then 30 a minute; IPv6 keyed by /64. A repeated report id gets 409; a repeated reply id is kept once. All quota checks run under the single database mutex, so there is no race. (But see M1 and M2 for what these limits imply.)
- Nothing is applied automatically. A task comes only from "Make it a task". A completion comes only from "Confirm it is done": appended, never edited, `by` the confirming member, `via_link` set, refused a second time for the same update on the same device.
- `share_link.secret`, `share_link.private_key`, `link_report.reply_secret`, `name` and `contact` are wrapped as sensitive. The binder prints nothing from links. The bridge and CLI never touch link records.
- The known weaknesses listed are real and honestly described: bearer capability, server withholding or backdating, localStorage, metadata, a compromised device, the page trusting the server's JavaScript. They should gain M1, M2 and L3, and the corrected scope of L1 and N1.

## Suggested order of work

1. M3: a small change in `photo.rs` and `import_item`. Add a regression test with a 381 KB 16-bit PNG.
2. M1: reorder the checks in three handlers and add a separate bucket for bad tokens.
3. M2: a separate link quota, plus acknowledge or delete after import.
4. L2 and L3, then L1.
5. The notes.

## Fixes (2026-11-28, same branch)

Each finding, what changed, and the regression test. New decisions D-189 to D-192 in DECISIONS.md; SECURITY.md updated to match.

| Finding | Fix | Test |
|---|---|---|
| **M1** junk drains link rate limits | `links::gate` checks the link and token first (one lookup and one SHA-256), then spends budget. Unknown ids and wrong tokens draw only on a new `link-bad` bucket (per address and server-wide). Valid tokens draw on per-address `link`/`link-send` buckets with no server-wide ceiling (each link has its own quota). The submit route reads its body only after the token and the limit (also fixes **N10** for that route). D-189. | `crates/sync/tests/links.rs::junk_requests_cannot_block_link_holders`: 300 junk GET/POSTs from one address are rate limited, then the real holder from the same address opens the page (200) and sends (201); a 6 MB body with a wrong token gets 404, unread. |
| **M2** link traffic fills the sync quota, cannot be freed | Link data has its own quota (`Config::link_quota_bytes`, `--link-quota-mb`, default 256 MB) and no longer counts in `handlers::usage`. New signed `DELETE /v1/s/{space}/links/{id}/reports/{report}` (`ack_report`) drops a report's ciphertext and hides it from the inbox; the row stays so replies still work. Household devices acknowledge every item they import, skip (already here, after the stop) or refuse. D-189. | `links.rs::link_data_has_its_own_quota_and_acknowledging_frees_it` (507 `link_quota` while the household's sync still works; acknowledging frees space; another household cannot acknowledge); `crates/api/tests/landlord.rs::link_photos_are_jpeg_only_bounded_…` checks no ciphertext is left on the server after import. |
| **M3** photo bomb, crash loop | `photo::prepare_link_photo`: JPEG only (D-190: the page always sends JPEG from a canvas), at most 2048 px on a side read from the header before decoding, `image::Limits` with 64 MB `max_alloc`. All decodes now carry `image::Limits` (256 MB, 16384 px). `fetch_inbox` counts each item before importing (`link_attempts:` device meta) and refuses one that has failed twice, then acknowledges it. | `crates/media/src/photo.rs::link_photos_are_jpeg_only_and_bounded_before_decoding` (the 7000×7000 16-bit PNG header is refused by both paths in well under a second; 2049 px JPEG refused; PNG refused); `landlord.rs::link_photos_are_jpeg_only_bounded_and_a_poison_report_is_tried_twice_at_most` (PNG and 3000 px JPEG dropped, report kept; an item with two failed attempts is refused and acknowledged). |
| **L1** job links ignore item sensitivity | For a thing marked sensitive: no name and no room in the manifest, its photos refused (`shareable_photo` checks the photo's flag and its thing's). The job-link screen says why and hides the photos and "where it is". D-192. | `landlord.rs::job_links_keep_sensitive_things_out_and_completions_are_confirmed_once`. |
| **L2** limits disagree, silent loss | One limit: household `SUBMISSION_BYTES` = server = 3,300,000; `MANIFEST_BYTES` = 2,500,000 on both (fixes **N2**; the household checks the sealed size). The page keeps photos to 1.5 MB each and 2.4 MB together, checks the sealed wire against 3.3 MB before posting, and says "too large" on 413 and "cannot take more" on 507. D-190. | `landlord.rs::the_page_server_and_household_share_one_size_limit` (asserts the three copies of the numbers agree). |
| **L3** stop only from one device | `retry_revokes` treats every link with `revoked_at` (which syncs) as needing a stop on every device, remembered per device as `link_stop_sent:<id>` = `1` once the server confirmed (or answered 404). Fixes **N4** (no more endless DELETEs). D-191. | `landlord.rs::a_stop_from_another_device_is_carried_out_by_this_one`. |
| **N1** under-stated exposure | Documented in SECURITY.md: the property name in titles, the parts list, the localStorage summaries, the title and link in browser history. | — |
| **N3** Extend drops job photos | `extend_link` rebuilds the photos from the household's copies (still only shareable ones). | `…job_links_keep_sensitive_things_out…` (photos present after Extend). |
| **N5** unknown-link reports | Not changed; such items are not acknowledged, so another device can import them. Documented. | — |
| **N6** invisible characters | `clean_text` drops U+200B–U+200D and U+2060; U+2028/U+2029 become line breaks. | `core::landlord::tests::hostile_text_is_cleaned_not_interpreted`. |
| **N7** malformed `%` | `start()` falls back to the raw fragment when `decodeURIComponent` throws. | Not covered by an automated test (checked by reading). |
| **N8** same origin | SELF-HOSTING.md and SECURITY.md: never serve the household web app from the server's origin. | — |
| **N9** Permissions-Policy | Tightened to deny camera, microphone, geolocation, payment, USB, serial, Bluetooth, HID, MIDI, display capture and clipboard; SECURITY.md says exactly that. | `links.rs::the_page_is_served_with_a_strict_policy` (headers). |
| **N10** bodies before the limit | Fixed for the public submit route (above); documented for signed household routes. | `junk_requests_cannot_block_link_holders`. |
| **N11** more than one completion | `confirm_job` requires `done`; a second confirmation through the same link answers `already_confirmed` unless `again: true` (the screen asks). Two offline devices can still both confirm: documented. D-192. | `…job_links_keep_sensitive_things_out_and_completions_are_confirmed_once`. |
| **N12** timing | No change (as recommended). | — |

## Verification (pass 2)

Commit `dab33ed`, reviewed 2026-11-28 by the same reviewer. I checked the claims in the "Fixes" section above against the code, and nothing else was changed.

Tests run, all passing:

- `cargo test -p housewright-sync --test links` (8)
- `cargo test -p housewright-api --test landlord` (10)
- `cargo test -p housewright-media photo` (6)
- `cargo test -p housewright-core landlord` (4)

Attacks re-run:

- **M1 flood.** A fresh debug server took 600 junk POSTs from 600 IPv6 /64s: 301 answers of 404, then 299 of 429. Junk is now held by the `link-bad` buckets. That a real holder still gets through is shown by `junk_requests_cannot_block_link_holders`; I did not stand up a household for it.
- **M3 photo bomb.** I ran the real 381 KB bomb (not only a header) against a verbatim copy of the new `decode_limited` (`bomb2/` in the scratchpad):
  - link path: refused as "only JPEG" in under 1 µs;
  - a 2048 x 2048 JPEG through the link path: accepted, 86 MB peak RSS, 0.9 s.

### Status of each finding

| Item | Status | Notes |
|---|---|---|
| M1 | **Fixed**, with a regression (P2) | `links.rs:518` `gate` checks the token before spending budget. Junk draws only on `link-bad`. |
| M2 | **Fixed**, with a regression (P1) | Link data has its own quota and is no longer in `handlers::usage`, so a leaked link can no longer stop sync. `ack_report` is safe:<br>• signed, writers only;<br>• `own_link` scopes it to the household, so another household gets 404;<br>• a link holder cannot call it;<br>• acknowledging an unknown report does nothing;<br>• acknowledged rows still count toward the per-link 10-a-day and 300-in-all limits, so acknowledging cannot be used to get around them. |
| M3 | **Fixed** for links; the household-path claim is untrue (P3) | `prepare_link_photo` is reached from `import_item` and is JPEG only, at most 2048 px, refused from the header. The decoder memory ceiling does not bound PNG, so the "all decodes carry limits" part is not real; see P3. |
| L1 | **Partly fixed** (P4) | The name, the room and the item's photos are withheld. The task's own text is not. |
| L2 | **Fixed** | The page, the server and the household use one number (3,300,000; manifest 2,500,000). The page checks the sealed wire before posting and explains 413 and 507. |
| L3 | **Fixed** | Every device sends a stop for every link whose `revoked_at` has synced. Success is remembered as `"1"`, which also fixes N4. One caveat is in P6. |
| N2, N3, N4, N6, N7, N9 | **Fixed** | Confirmed by reading the code. The new Permissions-Policy was confirmed with `curl`. |
| N10 | **Fixed** for the public submit route | The handler takes `Body` and reads it only after the gate. |
| N11 | **Fixed** | `confirm_job` requires `done`. A second confirmation through the same link needs `again`. Two offline devices can still both confirm; that is now documented. |

### New findings

#### P1 (Medium). Acknowledging on any outcome silently destroys legitimate reports for the whole household. **Confirmed** (code reading)

Where: `crates/api/src/landlord.rs:1450-1500` (`fetch_inbox`). `link_ack` is called after every item for a known link, whatever `import_item` returned. Acknowledging deletes the ciphertext on the server, so no other device can import the report later. Before this commit another device could still pick it up. Three ways this loses a real tenant report (an emergency included), seen only as `links_refused + 1`:

1. **Any `Err` from `import_item`, including a transient one.** The outcome becomes `Err` → refused → acknowledged on the first attempt. That covers:
   - a full disk when photos are written (`self.store.batch` / `add_attachment_as`);
   - a SQLite error;
   - any future bug in the checks.

   The "two attempts" counter does not protect this case. It is reset to `""` after every item, so it only counts process deaths.
2. **Stale local expiry.** `import_item` skips (`Ok(false)`) a report received after the device's own copy of `l.expires`. Say "Extend" was pressed on device A: the server is updated at once, but A's synced record has not reached device B yet. If B fetches the inbox first, it acknowledges and drops every report sent since the old expiry. A sees nothing.
3. **Two process deaths during one import.** For example, Android kills a backgrounded app twice while it decodes four photos. The third try is refused and acknowledged.

Fix:

- Acknowledge only these outcomes:
  - imported (`Ok(true)`);
  - already here;
  - after a *synced* `revoked_at`;
  - deterministic refusals that every device would make: bad tag, AEAD failure, JSON or version error, wrong kind, over the size limit.
- Never acknowledge on I/O or store errors: leave the item for the next check.
- Do not drop on the local `expires`. The server already refuses reports after its own expiry, which the household set, so the check is redundant. If it is kept, at least do not acknowledge on it.
- For poison items, refuse locally without acknowledging. The 90-day purge reclaims them. Or acknowledge only after `MAX_ATTEMPTS` failures that were recorded in synced data, so several devices agree.

#### P2 (Low). With no server-wide ceiling for valid tokens, one leaked link can be read at unbounded speed. **Confirmed** (code reading, `limit.rs:92`)

- Valid `link` requests are limited only per address: 60, then 30 a minute, per /64. `view_link` returns the whole manifest each time, and a job link with photos is up to 2.5 MB.
- Someone holding one job link and a /56 (256 /64s) can pull about 7,700 manifests a minute, up to about 19 GB a minute of egress. Each read also takes the single database mutex, which slows every household's sync. The old global ceiling capped this at 300 a minute.
- Sending is still bounded by the per-link 10 a day, so only reads are affected.
- Fix: add a per-link bucket for views and reply reads (for example 120 a minute per link id). That bounds a leaked link without letting junk or other links affect it.

#### P3 (Low). The "256 MB ceiling on all decodes" does not bound PNG. **Confirmed** (measured)

- The verbatim copy of `decode` (`MAX_ALLOC` 256 MB, `MAX_SIDE` 16384) decoded the real 381 KB 16-bit PNG bomb. It succeeded, took 2.4 s, and peaked at 517 MB RSS.
- In `image 0.25.10`, `max_alloc` does not cover the PNG decoder's output buffer. The test `link_photos_are_jpeg_only_and_bounded_before_decoding` only appears to cover this: `decode(&png_bomb_header())` fails because the file is truncated, not because of the limit, and its comment claims otherwise.
- Not reachable from links: those are JPEG only. It is reachable from photos the household adds and from files that arrive through sync or import.
- Fix: in `decode_limited`, check `w * h * bytes_per_pixel(decoder.color_type())` against `max_alloc` yourself, before `from_decoder`. Make the test use a complete bomb.

#### P4 (Low). L1 is only partly closed: the task's own text still goes out. **Confirmed** (code reading)

For a sensitive thing, `create_job_link` (`landlord.rs:1172-1230`) still sends three things:

- **The task title**, inside `"<title> at <property>"`. For tasks the household makes itself, the title usually names the thing.
- **The steps.** `include_steps` is still offered and ticked by default for sensitive things.
- **The parts list** (`needs`). It comes from the thing's parts and sizes, so it can identify the model.

The screen's new message says the link "does not say what or where it is". That is not true when the title or steps say it.

Fix (either):

- For sensitive things, untick the steps by default, leave out `needs`, and say that the title and steps are sent as written.
- Or let the household edit the title for the link.

Also, `shareable_photo` checks only photos `about` an Item. A photo attached to a sensitive Fact passes, though the interface never offers one.

#### P5 (Note). A link holder can fill the shared link quota while the household is offline. **Confirmed** (code reading)

- The link quota (256 MB) is shared by all of a household's links and counts only bytes not yet acknowledged.
- While no household device is checking for about 8 days (a holiday, for example), one leaked link at 10 reports a day of 3.3 MB fills it. Every other unit's tenants then get 507 until a device comes back.
- This is bounded and much better than M2 was, but SECURITY.md should say it. A per-link share of the quota would remove it.

#### P6 (Note). Stops and inbox fetches go to the current sync server, not the link's own.

- `link_call` (`crates/sync/src/links.rs:24-35`) uses `State.config.server`, not `ShareLink.server`. After a household moves its sync server, a stop goes to the new server.
- The new server answers 404, and `retry_revokes` now records 404 as "stopped" (`landlord.rs`, `STOP_SENT`). Meanwhile the old server keeps serving the link until it expires.
- This existed before this commit, but treating 404 as success makes it silent.
- Fix: send link calls to `l.server`. Or count 404 as stopped only when `l.server` is the current server.

#### P7 (Note). Holders of a stopped link can be shown a "429" page.

- A valid token for a stopped or expired link fails `check_link` (410) and so draws on `link-bad`.
- When junk has drained the global `link-bad` bucket, a real holder of a stopped link gets 429 and the page shows "This link does not work" instead of "no longer active".
- This is cosmetic. Fix: spend `link` budget whenever the token matched, whatever the link's state.

### Verdict (pass 2)

**Ship after fixes.** M1, M2, M3 (for links), L2 and L3 are closed, and the fixes hold up against the original attacks.

Before shipping, fix **P1**: as built, the new acknowledgement can permanently delete real tenant reports after a transient error on one device, or after an Extend that has not synced yet. That is worse than the problem it replaced, which only wasted space. The fix is narrow: acknowledge only the outcomes every device would reach.

P2, P3 and P4 should follow soon. P5 to P7 can be documentation or later work.

## Fixes after pass 2 (2026-11-28)

| Finding | Fix | Test |
|---|---|---|
| **P1** acknowledging on any outcome | `import_item` returns an `Outcome`; `Err` now means a local, transient failure. Acknowledged only when imported, already present, after a synced stop, or refused for what the item is (tag, decryption, JSON or version, kind, size, bad timestamp). Never acknowledged on a local failure: the cursor stays and this device retries. Not on a link the device does not know. Not on an item skipped after two unfinished attempts: the attempt count is now cleared after every finished import, so it counts only crashes, and the skip is local. The local expiry check is gone: the server enforces the expiry the household set. | `crates/api/tests/landlord.rs`: `a_failed_import_acknowledges_nothing_and_another_device_imports_the_report` (an injected storage failure on A leaves the report on the server, unacknowledged; device B, paired afterwards, imports it and acknowledges it); `a_device_with_an_old_expiry_still_imports`; `link_photos_are_jpeg_only_bounded_and_a_poison_report_is_tried_twice_at_most` now asserts the skipped item is **not** acknowledged. |
| **P2** unbounded reads of one link | Per-link bucket `link-per-link` (120 a minute, keyed by link id, no server-wide part) for page loads and reply reads with a valid token. | `crates/sync/tests/links.rs::one_link_has_its_own_ceiling_on_reads_and_a_stopped_link_never_sees_junk_limits` (130 loads from 130 /64s: exactly 120 succeed; another link is unaffected). |
| **P3** no real ceiling on PNG decodes | `decode_limited` checks width × height × bytes per pixel of the header's colour type against half of the budget (`MAX_ALLOC` = 512 MB, so 256 MB of pixels) before decoding. The pass-1 test only passed because its file was truncated; it is replaced. | `crates/media/src/photo.rs::a_complete_png_bomb_is_refused_from_its_header`: the test builds a complete, valid 7000 × 7000 16-bit RGBA PNG of zeros with a streaming compressor (the test never holds 392 MB). It checks the header reads as such, then that `decode` refuses it with the pixel-budget error in under 0.5 s, and that an ordinary 4000 × 3000 photo still decodes. |
| **P4** sensitive thing's text in job links | Warn rather than block (D-193). For a sensitive thing the parts list is also left out and the steps start unticked. The screen now says, quoting the title, that the title (and the steps if ticked) go out as written, and suggests renaming the task. Photos about a sensitive home fact are refused too. | `job_links_keep_sensitive_things_out_and_completions_are_confirmed_once` (no `needs` for a sensitive thing). |
| **P5** shared link quota filled while offline | Documented in SECURITY.md (known weaknesses). | — |
| **P6** stops go to the current server | `retry_revokes` only tries links whose `server` is the current sync server, so a 404 from another server never counts as "stopped". Documented: stop links before moving servers. | `a_stop_from_another_device_is_carried_out_by_this_one` (a link on another server is never marked stopped). |
| **P7** stopped link shown a 429 page | A matching token on a stopped or expired link (410) spends the holder's `link` budget, not `link-bad`. | `one_link_has_its_own_ceiling_on_reads_and_a_stopped_link_never_sees_junk_limits` (after 400 junk requests from 400 addresses, the stopped link's holder gets 410). |

Correction to the pass-1 table: the M3 row's claim that the household path refused the bomb "because 392 MB is over the 256 MB ceiling" was wrong (P3). It is true now, through the header check above.

## Verification (pass 3)

Commit `8bbc86d` (on top of `dab33ed`), reviewed 2026-11-28. I checked the "Fixes after pass 2" table above against the code; nothing in the worktree was changed except this file.

Tests run, all passing:

- `cargo test -p housewright-media photo`: 7
- `cargo test -p housewright-sync --test links`: 9
- `cargo test -p housewright-api --test landlord`: 12

I re-ran the real 381 KB 16-bit PNG bomb against a verbatim copy of the new `decode_limited` (`bomb2/` in the scratchpad):

| Input | Path | Result | Time | Peak memory |
|---|---|---|---|---|
| 381 KB PNG bomb | Household | `7000x7000 at 8 bytes each: over budget` | 47 µs | 3 MB |
| 381 KB PNG bomb | Link | `only JPEG` | — | — |
| 2048 px JPEG | Link | Decodes | 0.6 s | 86 MB |

### Status of P1 to P7

| Item | Status | Notes |
|---|---|---|
| P1 | **Fixed** | Details below. Two residual notes: Q1 and Q3. |
| P2 | **Fixed** | Page loads and reply reads with a valid token now spend a per-link bucket of 120 a minute (`links.rs:533`, `limit.rs:47`), keyed by link id with no server-wide part. The test shows exactly 120 of 130 loads from 130 /64s succeed, and another link is unaffected. Sending stays bounded by the per-link daily and total quotas. |
| P3 | **Fixed** | The pixel budget comes from the header's width, height and bytes per pixel, checked before `from_decoder`, at 256 MB of pixels. The new test builds a complete bomb. The largest image that still passes is about 5600 x 5600 at 16-bit RGBA, which peaks near 470 MB. That only happens on the household's own photo path, which is acceptable. |
| P4 | **Fixed as designed** | Warn, do not block (D-193). For a sensitive thing:<br>• the parts list is left out at the API;<br>• the steps start unticked;<br>• the screen quotes the task title and says plainly what still goes out;<br>• photos attached to a sensitive Fact are refused too.<br>The API still accepts `include_steps: true`, as the warn-don't-block rule intends. |
| P5 | **Documented** | SECURITY.md, "The links' quota can fill while nobody checks". |
| P6 | **Fixed, but silent** | See Q2. |
| P7 | **Fixed** | A 410 whose token matched spends the holder's `link` budget, not `link-bad`. Confirmed by reading the code; there is also a test. |

**P1 in detail** (`crates/api/src/landlord.rs:1470-1560`):

- **Nothing is acknowledged after a local failure.** `Err` from `import_item` now means only local failures: the store, the blob writes, or the device's own link record. On `Err` the loop clears the attempt count, stops the pass (`break 'pages`) without acknowledging, and leaves the cursor before the item.
- **Every acknowledged outcome is one every device would reach:**
  - `Imported`;
  - `Present` (tombstones count, so a report deleted as spam is still acknowledged);
  - `AfterStop` (judged against the synced `revoked_at`);
  - `Refused`, which comes only from `open_item` or a bad timestamp. Those depend only on the item and the synced link record.

  `UnknownLink` is not acknowledged.
- **Poison items are skipped on this device only.** After two unfinished imports (crashes), the item is skipped here without acknowledging, so another device can still try it.
- **One small residue.** The result of `link_ack` is ignored, but the cursor still advances. If the acknowledgement request fails after an import, this device never retries it. Another device's later fetch gets `Present` and acknowledges, but a household with a single device leaves that ciphertext on the server until the 90-day purge. It counts against the links' quota in the meantime; see Q3.

### Answers to the coordinator's questions

1. **Can any path still acknowledge after a local failure?** No.
2. **Can a report be retried forever, or stall the cursor?**
   - Yes, for a persistent local error. That is intended for a full disk, but it has two weaknesses, covered in Q1: one bad link record stops every link's reports, and the error is barely visible.
   - A crash loop is bounded at two attempts.
   - No outside input can cause a persistent `Err`. Every failure that depends on the item is turned into `Refused` before the storage step, and photos that fail to decode are dropped while the report is kept.
3. **Is relying on the server's expiry acceptable?** Yes, under the stated threat model. A lying server could already defeat the old local check by backdating `received_ms`, which SECURITY.md already lists. What is lost is protection against a server that ignores expiry but does not backdate (a buggy or older build), which would let a leaked link outlive its expiry on the household side. Q4 suggests a cheap way to keep that.
4. **Does P6 make stops fail in a way the user can't see?** Yes. See Q2.

### New findings

#### Q1 (Low). One persistent local error stalls the whole inbox, and the error is barely visible. **Confirmed** (code reading)

- **What is wrong.** `import_item` calls `LinkSecret::from_token(&l.secret.value)?` and `LinkKey::from_b64(...)?` (`landlord.rs:1586`). A `share_link` record whose secret or key does not parse makes every item for that link return `Err`. Such a record could come from a bug, an import, or a member's device.
  - Each `Err` stops the whole pass (`break 'pages`), and the attempt count is cleared every time.
  - So reports for *every* link that arrive after the first bad item are never imported, on every device, with no escape.
- **Visibility.** `fetch_inbox`'s error is stored in `links_last_error` (`landlord.rs:1463`), but nothing reads that key. The user sees the error only as a toast after pressing "Check for new reports"; checks run after a background sync are silent.
- **Fix.**
  - Treat a link record that cannot be opened as a per-link problem: skip that link's items without acknowledging them, and carry on with the rest.
  - Or, only for errors that are not storage errors, count `Err`s per item with a higher cap and skip locally once it is reached.
  - Show `links_last_error`, or a "reports are not coming in" notice, on the Reports and Links screens.

#### Q2 (Low). Stops for links on a server the device does not recognise are skipped silently. **Confirmed** (code reading)

- **Where.** `retry_revokes` (`landlord.rs:1302`) skips links whose `server` differs from the current sync server. `same` compares the two strings with only a trailing `/` trimmed.
- **What is wrong.**
  1. **After a real move to another server**, an old link shows as "stopped" in the app, but the old server keeps serving it and accepting reports. Nothing tells the household. Tenants holding old links keep sending reports the household will never fetch. That is documented, but it is not shown in the app.
  2. **The same server written differently.** If the household re-enters the address in another form (case, `:443`, a base path), the same server stops matching. Stops are then skipped forever, though they would have worked; the inbox keeps working, because it uses the current address.
- **Fix.**
  - Compare normalised URLs (scheme, lowercase host, default port, path).
  - In `link_out`, mark links that are on another server or whose stop is unconfirmed. Show "Not stopped on the server yet" or "On your old server: stop it there".

#### Q3 (Note). A failed acknowledgement is never retried by the device that made it.

`let _ = c.link_ack(...)`, then the cursor advances. For a household with one device, the ciphertext stays until the 90-day purge and counts against the links' quota (see P5).

Fix: record failed acknowledgements in device meta and retry them at the next check, as `retry_revokes` does for stops.

#### Q4 (Note). The household side no longer enforces a link's expiry.

This is acceptable, as answered above.

Cheap hardening: keep the check against the device's own copy of the expiry, but have it neither acknowledge nor advance past the item; leave the item for a device with a newer record. Or accept the report if *any* synced version of the link's expiry covers it. Mention the change under "The server's clock is trusted for expiry" in SECURITY.md.

### Verdict (pass 3)

**Ship.** Every Medium and Low finding from pass 1 and pass 2 is fixed, fixed as designed, or documented. I re-ran the original attacks (the junk flood in pass 2, the photo bomb here) and they no longer work.

Q1 and Q2 are availability and visibility problems, not ways for an outsider to read or forge anything. They are worth fixing in the next change, ideally before tenants rely on links for emergencies. Q3 and Q4 are optional hardening.

## Fixes after pass 3 (2026-11-28)

| Finding | Fix | Test |
|---|---|---|
| **Q1** one bad link record stalls the inbox | A link whose saved secret or key does not open gives `Outcome::BadLink`. Its items are passed over without being acknowledged, the other links' reports keep coming in, and the check ends with a calm notice naming the link, stored in `links_last_error`. Transient errors are now stored as "Some reports could not be brought in on this device (…). It tries again at the next check." A new `links_status` command feeds a notice on the Reports and Links screens. D-194. | `crates/api/tests/landlord.rs::a_damaged_link_record_stops_only_its_own_reports_and_says_so` (the damaged link's report arrives first; the good link's is still imported; the notice names the damaged link; its report stays unacknowledged on the server). |
| **Q2** silent skipped stops, string comparison | `normal_server`/`same_server` compare scheme and host lowercased, the default port dropped, and the path without a trailing slash or doubled slashes. `LinkOut.stop_on_server` is `done`, `pending` or `other_server`. The Links screen shows "Stopped here, not yet on the server" or "Stopped here, not on the server" with the old address and a plain explanation. D-194. | `the_same_server_written_differently_still_gets_the_stop` (a link saved as `HTTP://127.0.0.1:PORT/` is stopped on the server and the tenant gets 410; a link on another server shows `other_server`); unit test `landlord::tests::server_addresses_compare_in_one_form`. |
| **Q3** failed acknowledgements never retried | A failed acknowledgement is kept in device meta (`link_pending_acks`) and sent again at the start of the next check; a 404 counts as done. | `a_failed_acknowledgement_is_sent_again_at_the_next_check` (acknowledgement fails, the row stays; the next check acknowledges it). |
| **Q4** no household-side expiry | Taken: a report received after this device's copy of the expiry is passed over without acknowledging (`Outcome::Deferred`), so a device with a newer record (after an Extend) imports it. SECURITY.md updated. | `a_device_with_an_old_expiry_leaves_the_report_for_a_device_with_the_new_one` (replaces the pass-2 test: not imported and not acknowledged on the stale device; imported once the newer record is there). |
