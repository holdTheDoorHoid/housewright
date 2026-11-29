# Server fixes for the 2026-11-29 review (SV-1 to SV-8)

Branch `sec/server`, cut from `main` at 2083c66. Scope: `crates/server`
outside `hosted/` (plus one lookup in `hosted/plans.rs` for SV-2), the
self-hosting systemd unit and Dockerfile, and new tests in
`crates/sync/tests/server_hardening.rs` (in process) and
`server_hardening_net.rs` (real sockets). `docs/SECURITY.md`,
`docs/SELF-HOSTING.md` and `docs/DECISIONS.md` are not edited here; the
last section lists what they should say.

Every new test was run against the old server code (the `crates/server`
changes stashed) where it could compile there; see "Tests" below.

## SV-1 (High): quota scans under the global lock

**What changed**

- A running byte total per household, table `space_usage`, kept by
  SQLite triggers on `batches` and `blob_copies` (insert, delete, and
  update of `space`, `data` or `size`) and removed with the household's
  `spaces` row. Because triggers run inside whatever statement changes
  the rows, the total cannot drift: pushes and uploads here, hosting's
  archive import and `purge_space`, and anything an operator runs by
  hand all keep it right. Sizes are `octet_length` (bytes), never
  `length()` over TEXT.
- Upgrade: on the first start after this change the table and triggers
  are created and the existing usage is counted once, in one
  `BEGIN IMMEDIATE` transaction (`init_usage` in `lib.rs`). Test:
  `sv1_the_running_total_survives_every_path_and_the_upgrade` drops the
  table and triggers, restarts, and compares the total with a full count.
- `usage_of` (used by hosting's plan view) now reads the total; hosting's
  code needed no change.
- A push reads the total once, then adds each accepted batch in memory.
- At most 64 batches per push, else `413 too_many_batches`. The sync
  client sends exactly one batch per push (`client.rs`, `push`, both the
  re-send loop and the normal loop build `PushOps { batches: vec![one] }`),
  so no honest client is refused; 64 leaves room for a future client
  that batches.
- The database lock is no longer held while the body is hashed or a
  signature checked (`authenticate_in` takes the lock twice, briefly:
  device lookup, then nonce + last seen), nor while batch signatures are
  checked (the epoch and key are read first, then verified unlocked), nor
  while a file is written (`put_blob`: quota peek, write the temporary
  file unlocked, then one transaction re-checks the quota, writes the
  rows and renames the file into place).
- Every handler that touched the database on an async worker now runs in
  `spawn_blocking`: `get_roster`, `get_keys`, `list_devices`, `get_blob`
  (the lookup; the file is still streamed), every invitation handler,
  `recovery`, the recall feed's signature check, and the minute timer
  (`purge_expired`: nonces, invitations, links).

**Behaviour changes**: new error `413 too_many_batches`. Nothing else a
client can see.

**Numbers**: 64 batches per push (above). Measured in the test: 64
batches into a 150 MB household took 25.5 s on the old code and well
under the test's 5 s bound now (the bound allows for a loaded machine).

**For the hosted stream**: `purge_space` and archive import need no
change; the triggers keep the total. Do not compute usage with
`SUM(length(data))` anywhere again; read `crate::space_usage`.

## SV-3 (High): timeouts, connection limits, bodies before authentication

**What changed**

- Header read timeout 15 s (hyper, via `http_builder().http1()`), which
  also closes a kept-alive connection that sends no next request, and
  `first_request_timeout` 15 s (axum-server) for connections that send
  nothing at all. TLS handshakes keep axum-server's 10 s.
- Request-body idle timeout 30 s (`tower-http` `RequestBodyTimeoutLayer`):
  the timer restarts with every piece of body received, so a slow but
  moving upload is never cut; only a stalled one is.
- Whole-request timeout (`TimeoutLayer`, answers 408): 5 minutes for
  ordinary routes (4 MB at 128 kbit/s takes about 4.5 minutes) and 1 hour
  for the file route (26 MB at 64 kbit/s takes about 55 minutes). This
  bounds a client that drips one byte just inside the idle timeout. The
  timeouts cover receiving the request and running the handler, not
  streaming a download back.
- Concurrency limits on requests with a body: 64 at once for ordinary
  routes (at most 256 MB of buffered bodies), 8 at once for file uploads
  (about 210 MB). A request with a known empty body (most GETs) never
  needs a slot, so health checks, pulls and the link page answer however
  busy uploads are. When no slot is free the answer is `503 busy` with
  `Retry-After: 5` at once; nothing queues in memory. Flags:
  `--max-bodies` / `HW_MAX_BODIES` (64) and `--max-uploads` /
  `HW_MAX_UPLOADS` (8).
- A pre-check on every `/v1/s/{space}/...` route (core routes, not
  hosting's), run before the body is buffered: the signature headers are
  present and well formed, `hw-time` is in the window, the device exists
  and belongs to the household in the path. It answers with the same
  codes the full check gives (`401 unauthorized`, `401 clock_skew` with
  the server time, `401 unknown_device`, `403` other household). A removed
  device is let through to the full check, so only a valid signature
  learns "revoked". The full check (signature over the body, nonce,
  revocation) still runs in the handler.
- `LimitNOFILE=65536` in `crates/server/deploy/housewright-server.service`;
  the Dockerfile's run line now shows `--ulimit nofile=65536:65536`
  (a Dockerfile cannot set it).

**Dependencies**: `tower-http` feature `timeout` (already a dependency,
MIT), `tokio` feature `sync` (MIT). No new crates.

**Behaviour changes**: `408` after the whole-request timeouts; `503 busy`
when the slots are full; stalled connections are closed. Timeouts are
fields of `Config::http` (`HttpLimits`), so tests run them at 0.5 s.

**Not done**: the Caddy timeouts and per-address connection cap
(`deploy/hosted/Caddyfile`) and `LimitNOFILE` in
`deploy/hosted/housewright-hosted.service` are outside this stream (see
below). Hosting's own routes (`/v1/account/...`, `/v1/s/{space}/hosting`,
extras, archive) get the timeouts and the body-slot limit but not the
pre-check.

## SV-2 (High, hosted): household creation works before the claim check

**What changed**

- `create_space` takes its body as a stream. Hosted: if the client's
  address is already out of `create-bad` budget, `429` before the body is
  read (`Limiter::peek`, per address only, so junk from elsewhere cannot
  make it refuse anyone).
- Then only `registration_token` is read from the body and the claim is
  looked up (`hosted::plans::claim_open`: hash, one indexed query on
  `households`, unbound and in a live state). A miss spends `create-bad`
  and answers exactly as before (`403`, same message). Only after a hit
  is the roster parsed, the genesis verified, the request authenticated
  and the nonce stored.
- Nonces are now stored only after every check that `authenticate` and
  `device_of` make (signature, revocation, household membership); see
  `authenticate_in`.
- Index `nonces_expires ON nonces(expires_ms)` for the minute purge.

**Trade-off**: a real claim holder whose address (or NAT) has made five
wrong claims in the last hour waits for the bucket to refill (about 12
minutes per attempt) before the body is even read. That is what "check
create-bad before any work once empty" asks for; it only ever affects the
address that sent the wrong claims.

**For the hosted stream**: `households.claim_hash` has no index; the new
lookup (and the existing `claim`) scan the table. Add
`CREATE INDEX households_claim ON households(claim_hash)` in
`hosted/mod.rs`.

## SV-4 (Medium): junk drains the server-wide pairing and recovery buckets

**What changed** (the D-189 pattern)

- Pairing (`view`, `join`, `confirm`, `abort` of `/v1/invitations/{id}`):
  the invitation is looked up first. Unknown or expired: spend `pair-bad`
  (30 then 10 a minute per address, 300 then 100 a minute in all). Real:
  spend the address's `pair` bucket (30 a minute) and the invitation's
  own `pair-per-invitation` (120 a minute), with no server-wide ceiling.
  `join` and `confirm` read their body (now at most 64 KB) only after
  that.
- Looking up an invitation no longer deletes expired ones (it reads with
  `expires_ms >= now`); the minute timer and creating an invitation do.
  So no request from anyone writes to the database.
- Recovery: the signature is checked first; only a failure spends
  `recovery-bad` (10 then 5 a minute per address, 100 then 50 in all); a
  valid one spends its address's `recovery` bucket (10 a minute), with no
  server-wide ceiling.
- Self-hosted create: the token is compared first; only a wrong one
  spends `create`. With open registration (no token) every attempt still
  spends `create`, per address and server-wide, as before: there is no
  secret to tell a real attempt from junk.

**Not changed**: the limiter's memory bound (10,000 keys, older half
dropped). An attacker cycling more than 5,000 /64s can still reset its own
per-address buckets, but the "-bad" global buckets still bound junk, and
junk can no longer spend real users' budget.

## SV-5 (Low): client address derivation

**What changed** (`limit::client_ip`, used by `ClientIp`)

- `X-Forwarded-For` is believed only with `--behind-proxy` AND when the
  socket peer is loopback or inside a new `--trusted-proxy <CIDR>`
  (`HW_TRUSTED_PROXY`, repeatable or comma-separated).
- All header lines are read; the last entry of the last line is used
  (proxies append). It must parse as an IP address; otherwise the socket
  address is used. A limiter key is now always an address.
- IPv4-mapped IPv6 is treated as IPv4 throughout.
- A request handed to the router in process (no socket; only tests) is
  treated as from this machine.

**Behaviour change for self-hosters**: with a proxy in another
container or on another machine, set `--trusted-proxy` to its address,
or per-address limits see only the proxy. The Dockerfile now sets
`HW_TRUSTED_PROXY=172.16.0.0/12` (Docker's default networks) so the
documented recipe (host proxy, port published on 127.0.0.1) keeps working;
its comment says not to publish the port to the LAN with
`HW_BEHIND_PROXY=true`.

**For the Home Assistant add-on (not changed here)**: the add-on publishes
8787 and runs `--behind-proxy` when SSL is off. With this change a LAN
client's forged header is ignored unless its connection arrives from
loopback; Docker port publishing can present clients as the bridge
gateway, so the add-on should drop `--behind-proxy` when it is not behind
the HA ingress proxy, or bind to the add-on network only.

Tests: unit tests `client_address_is_believed_only_from_a_trusted_proxy`
and `ranges` in `limit.rs`.

## SV-6 (Low): nosniff on every response

Every response (API, files, errors, 404s) now gets
`X-Content-Type-Options: nosniff`; `X-Frame-Options: DENY` and
`Content-Security-Policy: default-src 'none'; frame-ancestors 'none';
sandbox` unless the response set its own (the link page and hosting's
pages keep theirs). Test: `sv6_every_answer_carries_nosniff`.

## SV-7 (Low): wildcard CORS with open registration

The web app is served from another origin and needs CORS for the sync
API, so CORS stays open for every route but one: with open registration
(no token, not hosted), a preflight for `POST /v1/spaces` from an origin
not listed in the new `--app-origin` (`HW_APP_ORIGIN`) gets no
`Access-Control-Allow-Origin`, so a web page someone on the home network
visits cannot add households. With a token or on hosting nothing changes
(the request needs the secret anyway).

**Behaviour change**: on an open-registration server the browser web app
can no longer create the household unless its origin is passed with
`--app-origin`. The desktop and Android apps (native HTTP, no CORS) and
every server with a token are unaffected. The web app's own Playwright
tests all start the server with `--registration-token`.

The `--open-registration` help text now says this.

## SV-8 (Info): an oversized recall stalls the feed

- A page always carries at least one recall (`!recalls.is_empty() &&` in
  the byte check).
- A recall whose JSON is over half a feed page (512 KB; real ones are a
  few KB) is refused when stored, and one already stored is passed over
  (the cursor moves past it), so a page never exceeds what a client
  accepts (2 MB).

Test: `sv8_an_oversized_recall_does_not_stall_the_feed`.

## SV-9 (Info)

Not changed (protocol change): signatures are not bound to the server's
origin. Note only.

## Defence in depth

- Removing a device: `UPDATE devices SET revoked = 1 WHERE id = ?1 AND
  space = ?2`.
- The tenant page sharing an origin with hosting's HTML pages is
  hosting's (not this stream).

## Tests

New, in `crates/sync/tests/server_hardening.rs`:

| Test | Finding | Old code |
|---|---|---|
| `sv1_a_push_into_a_full_household_does_not_scan_it_per_batch` | SV-1 | fails: push took 25.5 s |
| `sv1_a_push_is_capped` | SV-1 | fails: 200, not 413 |
| `sv1_the_running_total_survives_every_path_and_the_upgrade` | SV-1 | fails: no total |
| `sv2_made_up_claims_store_nothing` | SV-2 | fails: 40 nonces stored |
| `sv4_junk_cannot_block_pairing_or_recovery` | SV-4 | fails (junk `join` body parsed before the lookup: 400) |
| `sv6_every_answer_carries_nosniff` | SV-6 | fails: no nosniff |
| `sv7_open_registration_refuses_other_origins` | SV-7 | fails: `*` for evil.example |
| `sv8_an_oversized_recall_does_not_stall_the_feed` | SV-8 | fails: cursor stays 0 |
| `a_removal_is_scoped_to_its_household` | defence | passes (end-to-end only) |

In `crates/sync/tests/server_hardening_net.rs` (real sockets, two async
workers, 0.5 s timeouts):

| Test | Finding |
|---|---|
| `sv3_stalled_connections_are_closed_and_real_requests_still_answer` | 200 stalled connections, a real request answers in < 1 s, all closed after the timeout |
| `sv3_an_unknown_device_is_refused_before_its_body_is_read` | a 26 MB PUT from an unknown device / no signature / another household is answered from its headers |
| `sv3_uploads_beyond_the_limit_are_told_busy` | 503 at once when the upload slot is taken; health answers; the slot comes back after the idle timeout |
| `sv1_health_and_the_link_page_answer_while_the_server_is_busy` | health and `/l/` stay under 0.5 s during a slow 20 MB upload, a 64-batch push into 150 MB and 24 signed reads |

These use `serve_listener`, which the old code does not have; they were
checked against this code with the timeouts and the pre-check switched
off instead (see the final report for results).

Unit tests in `limit.rs`: `client_address_is_believed_only_from_a_trusted_proxy`,
`ranges`, `peeking_spends_nothing`; `ipv6_counts_per_64_and_memory_is_bounded`
now checks the server-wide ceiling on `pair-bad` and its absence on
`pair` (deliberate change, SV-4).

## What other streams and the shared docs need

- **SECURITY.md, "Signed requests"**: the pairing / recovery / create
  limits paragraph is now: real pairings 30 a minute per address and 120
  a minute per invitation, no server-wide ceiling; junk `pair-bad` 30 then
  10 per address, 300 then 100 in all; recovery 10 a minute per address
  for valid signatures, `recovery-bad` for the rest; creating needs the
  token checked first. "CORS allows any origin" gains the open-registration
  exception. Bodies: 64 at once (8 uploads), 30 s idle, 5 min / 1 h total,
  headers 15 s. Household routes check the device before reading the body.
- **SECURITY.md, "Size limits"**: at most 64 batches per push.
- **SELF-HOSTING.md**: new flags `--trusted-proxy`, `--app-origin`,
  `--max-bodies`, `--max-uploads`; `LimitNOFILE`; Docker `--ulimit` and
  `HW_TRUSTED_PROXY`.
- **Hosted stream**: index `households(claim_hash)`; Caddy `servers {
  timeouts { read_header 10s read_body 60s } }` (read_body there is a
  total, so keep it above the slowest upload you accept or leave body
  timing to the server) and a per-address connection cap;
  `LimitNOFILE=65536` in `housewright-hosted.service`; hosting's routes do
  not get the pre-check (each calls `device_of` after reading its body,
  4 MB at most).
- **Sync client stream**: new error codes `too_many_batches` (413, never
  sent to the current client), `busy` (503, try again at the next sync)
  and plain 408 on a timed-out request.
- **Home Assistant add-on**: see SV-5.
