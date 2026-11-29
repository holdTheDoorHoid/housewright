# Hosted service fixes for the 2026-11-29 review (HO-1 to HO-16)

Branch `sec/hosted`, cut from `sec/server` (the server-core fixes, see
`server.md`). Scope: `crates/server/src/hosted/`, `deploy/hosted/`,
hosting's buckets in `limit.rs`, small touches to `lib.rs` (hosting's
household routes behind the pre-body check; CORS for starting a sign-in;
snapshots leave sign-in records out), and new tests in
`crates/sync/tests/hosted_hardening.rs` (in process) and
`hosted_hardening_net.rs` (real sockets). `docs/SECURITY.md`,
`docs/GO-LIVE.md`, `docs/DECISIONS.md` and `docs/legal/` are not edited
here; the last sections say what they should say.

Owner numbers are untouched: price, trial length (30 days), the 2 GB
trial quota, the included monthly caps, 60 days read-only then deletion.
Everything below adds guards around them.

Every new test was run with its fix switched off in place (the change
reverted by hand in the working tree, then restored) and failed; see
"Tests" at the end.

## HO-1 (High): webhooks blocked by junk; a lost `subscription.created`

**Confirmed.** `s.limit("webhook", ip)` ran before the signature check,
and the default server-wide bucket (600 a minute) was shared with junk.
An event for a subscription the server had never seen, without a
transaction id, was flagged and ignored for ever.

**What changed**

- The signature (and its age) is checked first. A signed delivery is
  never rate-limited. Only a failed one spends `webhook-bad` (30, then 10
  a minute, per address, no server-wide ceiling). A refusal logs an
  `ALERT` line, at most 50 a day (so junk cannot flood the journal).
- `Billing` gains `lookup_subscription(sub)` (the payment service's own
  record of the subscription, read exactly as an event, plus the
  transactions billed on it) and `subscription_of(txn)`.
  - An event naming a subscription the server has no record of, whose
    transaction is not one of our checkouts (or absent), makes the server
    ask for the subscription's transactions first (outside the database
    lock) and match them against its own checkouts.
  - Once a UTC day (from the minute tick, counter `job:reconcile`) the
    server asks about every month/year checkout of the last 7 days whose
    household still has no subscription (at most 200 a day), and applies
    what it finds through the same code as a webhook (event id
    `reconcile:<sub>:<day>`, time = Paddle's `updated_at`, so a later real
    event still applies in order). Each recovery logs an `ALERT`.
- `apply_event` is one function used by webhooks and the daily check.
- Every `billing_flags` row now also logs `housewright-server: ALERT:
  billing needs a look: ...` (it was a plain line). Alerts all start
  `housewright-server: ALERT:` (`hosted::alert`), as the existing
  sign-in ceiling alert did.
- Fake billing: a `FakeBook` (in `Providers::book`) that tests fill with
  subscriptions as Paddle's API would return them.

**Paddle, untested.** `Paddle::lookup_subscription` (`GET
/subscriptions/{id}`, then `GET /transactions?subscription_id=...`) and
`Paddle::subscription_of` (`GET /transactions/{id}`, its
`subscription_id`) are written from Paddle Billing's API as I know it and
have **never been run** against Paddle. Ids are checked to be plain
`[A-Za-z0-9_-]` before going into a path.

**Customers / operator notice**: nothing for honest traffic. Junk gets
401 (or 429 after 30 from one address). New `ALERT` lines.

## HO-2 (High): stalled archive downloads pin blocking threads

**Confirmed.** The archive was written in `spawn_blocking` through
`SyncIoBridge` into a 256 KiB pipe; a client that never reads kept the
thread blocked for ever (tokio's default 512 blocking threads).

**What changed**

- At most `limits.archive_streams` (4) downloads at once, service-wide,
  and one per household. Beyond that: `503 busy`, and the ticket stays
  valid for another try (it is consumed only by the download that runs).
- The archive is written through a writer that waits for each piece at
  most `limits.archive_stall_seconds` (60): a reader that takes nothing
  for that long ends the download (cut short; `import-archive` refuses a
  cut archive), and the thread, the slot and the household's place are
  freed. (A `tokio::time::timeout` around each write into the pipe,
  rather than an mpsc channel: the same effect with the existing pipe.)

**`get_blob` (handlers.rs), checked, not changed**: it streams
`tokio::fs::File` through `ReaderStream` on the async runtime, so a
client that stops reading pins no thread; it holds a file handle and a
connection until the kernel gives up on the socket (hyper has no write
timeout). The server stream's timeouts cover receiving the request and
running the handler, not streaming the answer, so they do not bound
this. It is bounded by `LimitNOFILE=65536`, the per-address connection
cap in nftables (128) and Caddy's idle timeout only once the stream ends.
A write-progress timeout for file downloads would be the core stream's
change if wanted.

**Numbers**: 4 streams: one Hetzner CX-class disk streams a few hundred
MB/s, so four households' archives at once is plenty; 60 s without
progress is far beyond any network hiccup a real download survives.

## HO-3 (High): one household can starve every reminder; no volume caps

**Confirmed.** One query for the whole service ordered by due time, 500
a minute; due times up to 6 hours back accepted; no PUT limit.

**What changed**

- Fair rounds: at most 5 due reminders per household per minute's round
  (`ROW_NUMBER() OVER (PARTITION BY household ORDER BY due_ms)`), then by
  due time, 500 a round. One household's queue delays only its own.
- `PUT .../reminders` refuses due times more than 10 minutes in the past
  (the app sends only reminders still to come by its clock, and a signed
  request's clock is within five minutes of the server's).
- `PUT .../reminders` is limited per destination (`reminders-put`: 20,
  then 2 a minute; the app sends a schedule only when it changed).
- Daily caps: 50 sends per destination, 200 per household
  (`reminders_per_destination_day`, `reminders_per_household_day`); past
  them that day's reminders are dropped (marked sent).
- Service-wide daily ceilings: `daily_reminder_mail` 20,000 (fallbacks
  from texts count too) and `daily_push` 100,000; at the ceiling an
  `ALERT` (once a day) and reminders **wait unsent**; they are never
  marked sent for this. (They still fall to the existing 6-hour stale
  rule, so the ceiling is an emergency brake, not a queue.)
- When a round is full (more due than 500), an `ALERT` once a day:
  reminders are queuing and the 6-hour stale rule may drop some.

**Customers notice**: a PUT with a past due time gets 400 "a reminder's
time is out of range" (the app never sends one); a PUT storm gets 429.

## HO-4 (High if Paddle reuses customers by e-mail): customer confusion

**Server side confirmed** (customer not sent, event's customer won,
portal returned `urls.general.overview`).

**What changed**

- At the first checkout the server makes (or finds) the household's
  customer at the payment service from the account's verified e-mail
  (`Billing::customer`; Paddle: `GET /customers?email=`, else `POST
  /customers`, never run), stores it, and names it on every checkout. A
  checkout without a customer is refused by both providers.
- An event can never replace a stored customer with another one: the
  event's other parts apply, the customer is kept, and it is flagged
  (`ALERT`). A household without a customer (older rows) is never given
  one that another household has.
- "Manage billing" returns the subscription's own payment-method page
  (`urls.subscriptions[].update_subscription_payment_method` for the
  household's subscription), never the customer's whole account; without
  a paid subscription it answers 409.

**Go-live check to add**: in Paddle's sandbox, open a checkout from the
app and confirm the e-mail field is the account's and cannot be changed
to another person's, and that the portal link shows only that
subscription. Invoices: the subscription page may not list past
invoices; Paddle e-mails receipts, and support can resend them.

## HO-5 (Medium): unlimited free trials fill the disk

**Confirmed.**

**What changed**

- One free trial per mailbox (HO-6 key), remembered in a new `trials`
  table as a keyed hash, also after the account is deleted. Signing in
  again (any tag or Gmail dot form) makes a household with no trial
  (state `deleted`): `POST /v1/account/household` answers `402
  plan_needed` "This e-mail address has already had a free trial", and
  the account can pay as usual. This replaces D-209's "one trial per
  account" (Proposed). Existing households' mailboxes are recorded at the
  first start.
- At most `daily_new_trials` (300) new trials a UTC day: then `503
  trials_paused` and an `ALERT` once a day.
- Free-disk watermark (`statvfs` on the data folder; injected, so tests
  fake it): below `trial_min_free_gb` (10) trial households can no longer
  add data; below `min_free_gb` (2) nobody can. Answer `507 server_full`
  (the device keeps the change and sends it later); `ALERT` once a day per
  mark. Checked in `write_check`, so pushes, files and links. Free space
  that cannot be read refuses nothing. The fake (test/demo) configuration
  has no marks.
- New dependency: `libc` 0.2 (unix only), for `statvfs`; already in the
  tree through tokio; MIT or Apache-2.0.
- Not done: a service-wide cap on total trial storage (the watermark
  covers the danger); a smaller trial quota (Owner decision, D-201).

**Numbers**: 300 trials a day is ten times a hopeful launch day and
bounds a flood to 600 GB a day of quota (the watermark stops real use of
the disk long before). 10 GB / 2 GB: on the 40 GB disk GO-LIVE suggests,
trials stop with a quarter of the disk left and paid households keep
going until 2 GB.

## HO-6 (Medium): mailbox caps counted exact address text

**Confirmed.**

**What changed**

- `normal_email` accepts only a strict ASCII form: a dot-atom local part
  (letters, digits, ``!#$%&'*+/=?^_`{|}~-``, single dots), no quoting,
  comments or spaces; a domain of two or more LDH labels, not all-digit
  TLD, no address literals; international domains turned into `xn--`
  (through `url`'s IDNA, already a dependency). Lower-cased, at most 254.
  This is the address mailed, exactly as typed apart from case and IDN.
- `mailbox_key`: the `+tag` dropped; for gmail.com and googlemail.com the
  dots dropped and the domain `gmail.com`. Used for every per-mailbox
  sign-in mail counter, the reminder-code counters for e-mail addresses
  (`rcpt`, `rcptall`), the own-address exemption, wrong-code counts and
  trial uniqueness. Never mailed.

**Customers notice**: addresses with quotes, comments, or non-ASCII local
parts are refused ("That doesn't look like an e-mail address").

## HO-7 (Medium): one /48 uses up the day; any website can start sign-ins

**Confirmed.**

**What changed**

- Each network (IPv6 /48, IPv4 /24) may cause `signin_mail_per_network_day`
  (200) sign-in e-mails a UTC day. Past it the sign-in is made without
  mail (same answer), as for the other caps.
- All `/v1/account/signin*` routes require `content-type:
  application/json` (else `415 json_only`), so a page cannot send them as
  a "simple" request.
- CORS: the preflight for `POST /v1/account/signin` (start) is answered
  only for `tauri://localhost`, `http://tauri.localhost`,
  `https://tauri.localhost`, the hosting page's own origin and the
  `--app-origin` origins. Every other route keeps any-origin CORS (look,
  confirm, cancel, poll and code need a secret the page does not have).
  The native apps send no Origin and are not affected.

**Operator notice**: a web app served from its own origin must be named
with `--app-origin` in `housewright-hosted.service` (a commented line is
there), or browsers cannot start a sign-in from it. Postmark bounce
handling and Q-55 remain owner items.

## HO-8 (Low): shared buckets spent before validation

**Confirmed.**

- A download looks its ticket up first; a real ticket spends nothing,
  a wrong or expired one spends `archive-bad` (30, then 10 a minute per
  address; 300, then 100 in all).
- Archive tickets, reminder destinations and label readings are limited
  per household (signed requests, after the signature), with no
  server-wide ceiling.
- Hosting's household routes (`/v1/s/{space}/hosting`, `archive`,
  `extras/...`) now run behind the core routes' pre-body check (signature
  headers, clock, device of this household) before the body is read: the
  server stream's open question, answered yes.

## HO-9 (Low): deletion can purge a household that just paid

**Confirmed.**

- The tick claims each due household (`UPDATE ... SET state =
  'deleting' WHERE ref = ? AND state = 'read_only' AND delete_at_ms <= ?`)
  and deletes only if the claim changed a row; it also finishes any left
  `deleting` by a stopped server.
- A payment event for a household being deleted gets `503` (nothing is
  recorded, so Paddle retries; after the deletion it restores a fresh,
  empty household as D-229 (1) says).
- Deletion clears `subscription`.

## HO-10 (Low): billing calls not limited; checkouts never pruned

**Confirmed.**

- Per account: 10 checkouts a day, 30 portal sessions an hour, 20 plan
  changes (blocks, cancel, resume) a day; `429 rate_limited`. Nobody
  else's requests count.
- A month/year checkout opened in the last hour for the same household
  is offered again (the URL is stored, new column `checkouts.url`).
  Top-ups always make a new one.
- Checkouts are pruned after 90 days.

## HO-11 (Low): code guesses per mailbox; racy attempt counter

**Confirmed.**

- Each code try and each page number try is taken by one `UPDATE ...
  WHERE attempts < limit` before comparing.
- Wrong codes are capped at 50 a UTC day per mailbox over all its
  sign-ins; past that codes are refused for the day (the e-mailed link
  still works). 40-bit codes, 50 tries: about 1 in 2×10^10 a day.
- Not tested by a real race (the check is one SQL statement).

## HO-12 (Low): privacy promises not kept

**Confirmed.**

- Addresses (IPv4, IPv6 /64), networks, mailboxes and phone numbers in
  `counters` and `signins.source` are HMAC-SHA-256 under a server key,
  `hash-key` in the data folder (32 random bytes, made at first start,
  mode 0600). Tokens, codes and sessions stay plain SHA-256 (they are
  random, high-entropy secrets).
- `snapshot` does not copy `hash-key`, and empties `signins` and
  `counters` in its copy of `accounts.db` (secure_delete, then VACUUM).
- On upgrade, existing counters keyed by plain SHA-256 stop matching:
  every counter resets once; waiting sign-ins expire within 15 minutes.
- If `hash-key` is lost (a restore onto a new machine), counters reset
  and the one-trial-per-mailbox memory is lost. Keep an offline copy with
  the restic password (GO-LIVE).
- Not done: the in-memory limiter keeps addresses up to its 10,000-key
  bound rather than an hour; it is memory only.

**Corrected wording, privacy policy ("What we can see")**, replacing the
internet-address row and the hash sentence:

> | The internet address a request comes from | To limit abuse (rate limits) | Held in memory for minutes. For limits that must last a day (how many sign-in e-mails one network or address has caused), we keep a keyed hash of the address (or of its network: the first three parts of an IPv4 address, the first three groups of an IPv6 one), with a sign-in request for up to an hour and in counters for two days. The key is kept apart from the databases and the backups, so the stored hash cannot be turned back into the address by trying addresses. These records are not in backups. |

> We also keep, for a day or two, counts of codes sent to each address or
> number, and of sign-in e-mails and wrong codes per mailbox, as a keyed
> hash (not the address itself). To allow one free trial per mailbox, we
> keep a keyed hash of each mailbox that has had a trial, also after the
> account is deleted.

**SECURITY.md, hosting data table**: "Internet addresses | Rate limits |
Not stored" becomes "Internet addresses | Rate limits | In memory for
minutes; as HMAC-SHA-256 (server key `hash-key`, not in backups) in
`signins.source` (until the sign-in expires plus an hour) and daily
counters (2 days); never in backups". Add rows: "Mailbox that had a
trial | One trial per mailbox | HMAC, kept after deletion" and "Daily
counters | keyed hash, not plain SHA-256".

## HO-13 (Low): top-ups survive refunds; mixed purchases

**Confirmed.**

- `adjustment.*` events are read. An approved refund or chargeback of a
  top-up takes its units back (what is left; never below zero) and is
  flagged; of anything else it is flagged for the operator. Each top-up's
  credit is kept 400 days (`topup_credits`), past chargeback windows.
- A `transaction.completed` holding a top-up price and any other item
  credits nothing and is flagged. The server's checkouts always have one
  item.
- The adjustment payload fields (`action`, `status`, `transaction_id`)
  are from Paddle's API as I know it; not run against Paddle.

## HO-14 (Info): a known subscription with changed items ignores its status

**Confirmed.** For a subscription the server already applies, an event
whose items are not exactly one plan price now applies its status
(cancellation, pause, past due), never its period or blocks, and is
flagged.

## HO-15 (Info): test mode allowed in production

**Confirmed.**

- New setting `test_mode` (default false). A settings file naming any
  `fake` provider is refused unless `public_url` is this machine or
  `test_mode = true`. Settings are now checked whenever a hosted setup is
  built (`HostedSetup::from_config`), not only when read from a file.
- `paddle.environment` must be exactly `sandbox` (the default) or
  `live`.
- The fakes' in-memory outbox keeps at most 10,000 items (the
  `outbox.jsonl` file, when configured, is not capped).
- `HostedConfig::fake` (tests, demos) sets `test_mode = true`, so the
  tests needed no change.

## HO-16 (Info) and the server stream's hand-offs: deployment

**None of these files could be run here** (no Caddy, nft, systemd or
cloud-init on this machine). Each was re-read for syntax; the YAML was
parsed.

- `Caddyfile`: global `servers { timeouts { read_header 10s; read_body
  65m; idle 2m } }`. No `write` timeout (a big household's download takes
  hours; the server ends stalled ones). Caddy 2 has no per-address
  connection limit without a plugin, so that is in nftables. An optional,
  commented webhook allow-list for Paddle's published addresses.
- `nftables.conf`: `admin4` and `admin6` (an IPv6 admin address works;
  `::1` when there is none); at most 128 connections at once per address
  to 80/443 (`ct count` in dynamic sets; IPv6 per address, not per /64).
- `cloud-init.yaml`: the ruleset is written at first boot and installed
  only if `nft -c` accepts it, before nftables is enabled;
  unattended-upgrades reboots at 04:30 when an update needs it.
- `housewright-hosted.service`: `SystemCallFilter=@system-service`,
  `ProtectClock`, `ProtectHostname`, `ProtectKernelLogs`,
  `RestrictSUIDSGID`, `RestrictRealtime`, `ProtectProc=invisible`,
  `ProcSubset=pid`, `PrivateIPC`, `LimitNOFILE=65536`; a commented
  `--app-origin` line.
- `housewright-backup.service`: cleanup in `ExecStopPost` (runs after a
  failure too); `ProtectSystem=strict` with `ReadWritePaths` for the
  snapshot folder and the data folder (SQLite must write the `-shm` file
  to read a WAL database while the server runs), restic's cache in
  `/var/cache/restic`, and the usual protections.
- `hosted.example.toml`: every new key, and `test_mode`.

## New settings, codes and files (summary)

| Setting (`[limits]` unless noted) | Default |
|---|---|
| `signin_mail_per_network_day` | 200 |
| `reminders_per_destination_day` / `reminders_per_household_day` | 50 / 200 |
| `daily_reminder_mail` / `daily_push` | 20,000 / 100,000 |
| `archive_streams` / `archive_stall_seconds` | 4 / 60 |
| `daily_new_trials` | 300 |
| `trial_min_free_gb` / `min_free_gb` | 10 / 2 |
| `test_mode` (top level) | false |

New answers: `503 busy` (archive, payment during deletion), `503
trials_paused`, `402 plan_needed` for a mailbox's second trial, `507
server_full`, `415 json_only`, `429 rate_limited` (billing calls,
reminder PUTs). The sync client stream should treat `server_full` like
`busy` (try at the next sync).

New on the server: `hash-key` (data folder, 0600, not backed up); tables
`trials`, `topup_credits`; column `checkouts.url`; indexes on
`households(claim_hash)`, `(subscription)`, `(customer)` and
`checkouts(household, created_ms)`.

## Go-live checks to add (docs/GO-LIVE.md)

1. Paddle sandbox: webhook deliveries succeed while junk is sent; a
   subscription whose `created` delivery is disabled is still applied
   (the next event, and the daily check); the `lookup_subscription`,
   `subscription_of` and `customer` calls work as written.
2. Paddle sandbox: checkout shows the account's e-mail, fixed; the
   portal link is the subscription's payment-method page only.
3. Paddle sandbox: a refund of a top-up reaches the server as an
   `adjustment` event and takes the units back.
4. Monthly: `journalctl -u housewright-hosted | grep ALERT`.
5. Keep an offline copy of `/var/lib/housewright/hash-key` with the
   restic password.
6. `caddy validate`, `nft -c -f /etc/nftables.conf`, `systemd-analyze
   verify` on both units, then one real backup run; after first boot,
   `nft list ruleset` shows the Housewright rules.
7. Optional: fill in Paddle's webhook addresses in the Caddyfile.
8. If a web app is served from its own origin, add `--app-origin`.

## Tests

In `crates/sync/tests/hosted_hardening.rs` (in process, fake providers,
controllable clock) and `hosted_hardening_net.rs` (real sockets). Each
was run with its fix switched off and failed as shown:

| Test | Finding | With the fix off |
|---|---|---|
| `ho1_junk_webhooks_do_not_block_signed_ones` | HO-1 | 429 for Paddle's delivery |
| `ho1_a_lost_created_event_is_recovered_from_the_next_one` | HO-1 | stays trial |
| `ho1_the_daily_check_finds_a_payment_whose_webhooks_were_all_lost` | HO-1 | (new behaviour; passes either way with the lookup on) |
| `ho2_stalled_downloads_are_capped_and_released` | HO-2 | 200 instead of 503 |
| `ho3_one_household_cannot_starve_the_others` | HO-3 | 0 reminders sent to B (fairness off); back-dated PUT accepted (past check off) |
| `ho3_daily_send_caps_hold` | HO-3 | 30 pushes instead of 6 |
| `ho4_an_event_cannot_hand_a_household_someone_elses_customer` | HO-4 | victim's customer stored |
| `ho5_one_trial_per_mailbox_and_a_daily_ceiling` | HO-5 | second trial given |
| `ho5_a_nearly_full_disk_refuses_trials_first` | HO-5 | trial push accepted |
| `ho6_tags_and_dots_share_one_mailboxs_limits` | HO-6 | 40 e-mails instead of 10 |
| `ho7_one_network_cannot_use_up_the_days_sign_in_mail` | HO-7 | 100 instead of 20 |
| `ho7_web_pages_cannot_start_sign_ins` | HO-7 | 200 instead of 415 |
| `ho8_bad_tickets_cannot_block_real_downloads` | HO-8 | 429 for the real ticket |
| `ho9_a_payment_during_deletion_is_retried_not_lost` | HO-9 | 200 during deletion |
| `ho10_checkouts_are_reused_and_capped` | HO-10 | two transactions |
| `ho11_wrong_codes_are_capped_per_mailbox` | HO-11 | 55 wrong codes |
| `ho12_no_plain_hashes_and_no_sign_in_records_in_backups` | HO-12 | plain SHA-256 found |
| `ho13_refunds_take_top_ups_back_and_mixed_ones_credit_nothing` | HO-13 | 100 texts left after refund |
| `ho14_a_cancellation_counts_even_when_the_items_changed` | HO-14 | stays active |

Unit tests: `hosted::accounts::tests::emails` (strict addresses and
mailbox keys), `hosted::config::tests::fake_providers_only_in_test_mode`
(HO-15; new behaviour, the setting did not exist before).

No existing test needed changing.
