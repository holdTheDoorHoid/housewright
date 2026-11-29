# Sync client fixes (security review 2026-11-29)

Branch `sec/sync-client`, cut from `main` at 2083c66. Findings SY-1 to
SY-12 of the sync-client review, except SY-11 and SY-13 (left for later,
see the end). Every fix has a test that fails without it; the commit for
each finding names its test. File and line references are to the branch.

The other streams of this review change `crates/core` (synced attachment
records validated in `apply_synced_ops`), `crates/crypto` (strict hex,
tighter roster checks), `crates/server` and `app/`. Nothing here depends
on them; where they finish a fix (SY-3), that is said.

## SY-2 (High): reminder consent lives on the device

**What changed** (`crates/api/src/hosting.rs`). When this device adds a
reminder destination and the server accepts it, the device records, in
its own sync state, `hosting:consent:dest:<id>` = the channel and whether
the person ticked "include titles", and `hosting:consent:extra:<extra>`
(the extra is on *here*). Switching an extra on here sets the same
flag. `upload_reminders` now:

- sends only to destinations listed by the server **and** recorded here,
  with a matching channel, and only while the extra is on here;
- takes `include_title` from the local record, never from the server;
- forgets local records whose ids the server no longer lists (removed on
  another device, or the extra switched off by an owner elsewhere), so a
  server that hides a destination cannot bring it back later.

`extras_remove` clears that destination's record; `extras_set` off clears
the extra's flag and every destination record of its channel.

**Decisions.**
- Adding a destination counts as switching its extra on *on this device*.
  Extras are household-wide on the server and only owners switch them
  on, but members add their own addresses; requiring the member's device
  to have switched the extra on itself would break that ordinary flow.
  The person still sees the disclosure screen before adding.
- The server's list is still used: for `verified` (the code was confirmed)
  and to learn that a destination is gone. Both can only reduce what is
  sent.
- Leaving titles of sensitive things out was considered (the finding's
  "consider"); not done, because the person ticks titles per address
  after reading exactly what is shared. Worth an Owner decision.

**Behaviour people will notice.** A device that is restored with the
recovery key, re-paired, or set up again after "Stop syncing" has no
local records: it sends no reminders to any address until the person adds
an address again on that device (the old address keeps the reminders
already uploaded until they pass). A second device of the same person
never uploaded to the first one's addresses (the server already lists
each device's own), so nothing changes there. Hosting is not live yet, so
no real household loses reminders by this.

**Interface.** Nothing required. Optional: `extras_status` still shows
the server's list (including its `include_title`); the interface could
mark addresses this device does not send to ("added on another device or
before this update: add it again here to get reminders").

Test: `crates/api/tests/hosting.rs`
`reminder_consent_is_kept_on_the_device_not_the_server` (a lying server
lists a made-up confirmed destination with titles and flips the real one
to titles: no PUT to the made-up id, the real one still gets no titles,
and after "off" nothing is sent).

## SY-1 (High): every server-driven loop ends; sync in short steps

### Part 1: bounds (`crates/sync/src/client.rs`)

| Loop | Bound | Why this number |
| --- | --- | --- |
| Pull pages | a page saying `more` with no batches is an error; batch numbers must rise strictly; at most one "server restored" reset per sync (a second is an error); roster restore at most once per sync; at most 1000 pages per sync (then "carries on next time") | 1000 pages is at least 200,000 batches, far beyond any household's first sync in one go; the rest resumes |
| Push | the acknowledged number is lowered at most once per sync (by the chain head check or the "chain" recovery); a second time is an error | one restore per sync is the honest case |
| Chain head `missing` | first 1000, each once, in rising order | the wire type promises at most 1000 |
| File copies (`hw-copies`) | 32 | one per uploading device (D-113); households have far fewer |
| Removed device's chain (`resolve_held`) | 256 fetches by number per sync | the batches normally arrive by pull; fetching is the exception |
| Gap filling | 64 fetches per call | the hold window (SY-4) |
| Roster/key fetches caused by a batch (unknown author, newer claimed roster, newer epoch) | 16 per sync | each honest cause needs one |
| Time | stop at the next clean point after 5 minutes; no request at all after 10 minutes | long enough for a large first sync to make real progress, short enough that the app is not held for long |

The time is read from the store's clock (no second clock; the web build
has no `Instant`). A "clean point" is between pull pages, between batches
sent, between files: everything before it is applied and saved. Stopping
there is **not an error**: `sync()` returns `Ok` with
`SyncReport::unfinished = true`, the status shows no error, and the next
sync resumes from the saved cursor. The 10-minute hard stop is the same
outcome (`SyncError::Paused` inside, turned into `unfinished`), for a
server that answers each request slowly.

Loop errors are plain: "The sync server sent its list of changes in an
order that makes no sense, so syncing stopped for now. Nothing was lost;
it tries again later. If this lasts, check who runs the server." and
"The sync server keeps losing this device's changes, so sending stopped
for now. They are kept here; ...".

### Part 2: sync as short steps (done in `crates/sync` + `crates/api`)

`SyncClient::sync_step` does the same work as `sync`, but stops at the
first clean point after 4 requests, with everything saved. The new
command `sync_step` returns `{done, report, status}`; on the last step
(`done: true`) it also runs the links check and the hosting work, as
`sync_now` does. No second clock, no second database connection: the
step keeps nothing between calls except what is already saved (cursor,
acknowledged number, files), so it is resumable after anything,
including "Stop syncing" between two steps (the next step then finds
sync off and returns `not_set_up`).

Each step makes at least one unit of progress (a page, a batch sent, a
file). A step repeats the cheap start of a sync (the roster check, one
pull page that says "nothing new", the chain head check), so a long sync
costs about three extra small requests per step.

**What the shell and the web worker must change (not done here).**
- `app/src-tauri/src/core.rs`: for `sync_now` and the timed sync, loop
  `CORE.lock()` → `api.call("sync_step", null)` → drop the lock, until
  `done` is true or an error; between steps the lock is free, so "Stop
  syncing" and every other command get through. The 60-second
  per-request timeout (`native.rs`) still bounds one step's single
  request; a step is at most a few requests (a clean point is reached
  after 4, plus whatever the unit in progress needs).
- `app/src/lib/sync.ts`: call the stepping command in a loop (yielding
  between calls) instead of one `sync_now`; show "Syncing…" until `done`.
- The web worker: the same loop; between steps it can answer other
  messages.
- Report counts are per step; add them up if the interface shows them.

Tests: `crates/sync/tests/client_hardening.rs`
`a_server_that_always_has_more_cannot_keep_a_sync_going`,
`numbers_that_keep_going_back_are_not_a_restore`,
`a_server_that_keeps_losing_this_devices_batches_cannot_loop_the_push`
(all three fail without the bounds: the test transport stops after 5000
requests), `a_long_first_sync_stops_cleanly_and_carries_on`,
`sync_in_short_steps_gets_everything` (each step at most 8 requests);
`crates/api/tests/sync.rs` `sync_in_steps_through_the_api`.

Not done: a test with a second thread taking the lock while the transport
blocks (that is the shell's lock, not in these crates).

## SY-6 (Low/Medium): no redirects; https only

`crates/sync/src/native.rs`: the ureq agent is built with
`max_redirects(0)`, in `with_timeout`, which both `Default` (the app) and
the Home Assistant bridge use, so every user of `UreqTransport` is
covered. A 3xx answer comes back as an answer and becomes the error code
`redirect`: "The server tried to send this device to a different
address. The app does not follow that, so its requests only ever go to
the address you set up. Check the server address." The transport also
refuses, before connecting, any URL that is not `https://` or plain
`http://` to this device (debug builds: private addresses too), the same
rule as `check_server_url`, now shared as `plain_http_allowed`.

**Behaviour change.** A server behind a proxy that redirects (for
example http→https, or a trailing-slash redirect) now fails with that
message; the person enters the final address. The CPSC download
(`get_public`) does not follow redirects either; if the CPSC ever
redirects, the background recall check reports "the recall service
answered 301" and the feed path is unaffected. A separate
redirect-following https-only agent for `get_public` was not added: no
redirect is known today.

**Web build.** The browser's XHR follows redirects itself and the page
cannot stop that; the browser does not forward custom headers across
origins without CORS, and mixed content (https→http) is blocked by the
browser. Noted, not changed (web worker not in scope).

Tests: `crates/api/tests/sync.rs` `redirects_are_not_followed` (302 to a
second local listener: error `redirect`, the second listener gets no
connection; plain http to a domain refused by the transport); unit test
`the_transport_connects_only_over_https_or_to_this_device`.

## SY-3 (Medium), sync side: one bad hash no longer stops file sync

`sync_files` skips any wanted name that is not 64 lowercase hex and
counts it (`SyncReport::files_skipped`); all other files still move and
`sync()` returns `Ok`. The rest of the fix (refusing such a record in
`apply_synced_ops`) is the core stream's.

Test: `crates/sync/tests/client_hardening_files.rs`
`one_bad_file_hash_does_not_stop_file_sync` (a member's own attachment
record with `thumb_sha256: "0"`; another device with folder storage still
gets the real photo; fails without the fix with
`Core(Invalid("'0' is not a content hash"))`).

## SY-4 (Medium): held batches bounded and cleared

- A device's batches ahead of its chain are held (`gap:`) only up to 64
  numbers ahead of the chain (`GAP_WINDOW`), and only within a byte
  budget: 32 MB per device and 64 MB for all held batches (`gap:` and
  `held:` together). Further ones are not stored; the highest number seen
  is remembered (`gaptop:<device>`), and the gap is not considered closed
  (nor the "missing changes from…" warning cleared) until the chain
  reaches it, fetching by number. So an honest server that lost more than
  64 batches still recovers, 64 fetches at a time.
- A removed device keeps at most two candidates per number (was four:
  the real batch and one fork), within the same budgets; the walk back
  from the recorded hash fetches any other by number (L-a, unchanged).
- When a device is removed (in a roster from elsewhere, one published
  here, or when its batch arrives as removed) its `gap:` rows and
  `gaptop:` are deleted.

Numbers: 64 numbers covers any honest gap one sync can fill (the gap
fetch cap is the same); 32/64 MB keeps a phone's database growth small
while allowing 64 typical batches.

Test: `far_ahead_batches_are_not_hoarded_and_a_removed_device_leaves_none`
(500 far-ahead signed batches from a member: at most 64 held; after the
member is removed none). Fails with the window off (500 held) and with
the purge off. The fork tests for removed devices in `verify2.rs` and
`review.rs` pass unchanged.

## SY-5 (Low): founding history held until the commitment checks out

History batches (founder, numbers 1..`history_batches`) are held under
`hist:` (two candidates per number, within the hold budget) and applied,
in order, only when the chain walking back from the genesis roster's
`history_head` is complete; a missing link is fetched by number. The walk
is the one already used for removed devices (`resolve_held` became
`resolve_chain`). Gap filling never applies a history number one by one.
Batches fetched during the walk are kept, so a long history completes
over several syncs. A history larger than the hold budget plus 256
fetches per sync (about 160 MB) would not complete; no real household is
near that.

Test: `a_forged_history_batch_is_never_applied` (the founder, colluding
with the server, shows a joining device a forged batch 1 written in a
member's name: nothing of it is applied, the real history is).

## SY-7 (Low): no server or member text in app messages

- `SyncError::plain()` for a server error uses fixed words per code
  (`server_words`, every code the server uses has one); an unknown code
  shows only "The sync server refused this (code: …)". The code itself is
  kept only if it is 1 to 32 of `a-z` and `_`, else `unknown`. The
  server's message is still stored in `SyncError::Server.message` (logs,
  tests) but neither `plain()` nor `Display` shows it.
- A response that does not parse says "The sync server sent an answer
  this app doesn't understand…", without the parser's detail (which
  quoted the server's text).
- Pairing: an unknown invitation state no longer quotes the state.
- Device names from the roster (and the joiner's name during pairing)
  are shown through `landlord::clean_text`: one line, no control or
  direction-changing characters, at most 64 characters. The inviting
  device also seals the cleaned name into the roster.

**Behaviour change.** Some honest server messages that were specific
(for example a dated read-only notice, or the server's wording of a
limit) are replaced by fixed, slightly more general sentences. Existing
wording checks in the tests still hold.

Tests: unit test `a_servers_own_words_are_never_shown`;
`device_names_are_shown_short_and_plain`.

## SY-8 (Low): unreadable batches keyed by the author's number

An authentic batch this version cannot read is kept as
`unread:<device>:<device_seq>` (was `unread:<server seq>`, which restarts
after a server restore, so a second batch overwrote the first). Old
`unread:<seq>` keys from before the update are still read and retried:
the prefix is the same and the value carries everything.

Test: `unreadable_batches_under_one_server_number_are_both_kept`.

## SY-9 (Low): a size limit per answer

`Transport` has a new method `send_limited(req, max_bytes)` with a
default (read, then check), so existing transports (the web worker's
XHR, test transports) keep working unchanged. The native transport
overrides it and stops reading at the limit. The client passes a limit
for each request (`limits::for_request`):

| Answer | Limit | Server's own cap |
| --- | --- | --- |
| health, chain head, file lists, plans, extras, devices, acknowledgements, account requests | 1 MiB | small JSON (a chain head with 1000 missing numbers is about 20 KB) |
| pull page, one batch by number, roster lists, keys, invitations, recovery | 9 MiB | pull pages stop at 8 MiB of batches (D-100, `handlers.rs` `PAGE_BYTES`), plus the JSON around them |
| one file | 26 MiB + 8 KiB | `MAX_BLOB` |
| one tenant page file, one recall feed page | 4 MiB | feed pages stop at 1 MiB of recalls |
| public download (CPSC list), `send()` without a limit | 32 MiB | the server's own CPSC source limit |

A larger answer is an error ("the answer was larger than this app
accepts for it (… KB)"), shown as the usual "can't reach the server"
status; the pull's existing "ask for fewer, down to one" ladder (D-100)
still applies to pages. The copy list and the chain head's `missing`
list are capped as part of SY-1. A roster list is bounded by the 9 MiB
page limit.

**Web worker.** The default `send_limited` checks after reading. If the
worker can stop a download early (for example by checking
`Content-Length` before reading), it can override `send_limited`; not
required.

Tests: unit `each_answer_has_a_size_limit_fitting_it`;
`an_oversized_small_answer_is_refused` (a 2 MB chain head; fails with
the old 64 MB limit).

## SY-10 (Info): arithmetic on server numbers

A chain head the server reports for this device that is not below this
device's next number is refused ("The sync server says it holds more of
this device's changes than this device ever sent…"), where sync starts
and after a "chain" answer. `head.seq + 1`, `seq - head.seq - 1`,
`(last_seq - head_seq) * 4` and the other `+ 1` steps on chain numbers
are saturating or checked.

Test: `a_chain_head_beyond_this_devices_numbers_is_refused` (without the
fix: an "attempt to add with overflow" panic in the push).

## SY-12 (Info): "stop syncing" keeps hosting's security state

`SyncClient::forget` keeps `hosting:page_min_release:*` (the newest
tenant page release accepted from each server) and `hosting:hosted:*`
(the sticky "this server is hosted") through `sync_forget`; everything
else goes, including SY-2's consent records and the per-destination
upload hashes. This covers both callers (`sync_stop`, and deleting the
hosting account). The api's `sync_stop` keeps restoring the hosting
session as before.

The tenant page check now sends a browser's User-Agent and Accept
headers instead of the HTTP library's own. This removes the easy tell
only; a server set on telling the app from a tenant's browser still can
(connection details, timing), as `docs/SECURITY.md` already says.

Test: `stop_syncing_keeps_the_page_floor_and_the_hosted_flag`.

## Not done here

- **SY-11** (request signature not bound to the server address;
  `move_server` proves nothing): a protocol change on both sides; skipped
  as instructed.
- **SY-13** (payment-host allow-list admits any Paddle seller's
  checkout): skipped as instructed.
- **SY-1 part 2 in the shell**: the stepping API is here; the shell and
  web worker loops are for the app stream (see SY-1).
- **SY-3 core part**: validating synced attachment records is the core
  stream's.

## Summary of new and changed interfaces

- `SyncClient::sync_step`, command `sync_step` → `{done, report, status}`.
- `SyncReport` gains `unfinished` and `files_skipped`.
- `SyncError::Paused` (code `paused`): only inside a sync; `sync()` turns
  it into `unfinished`, callers never see it from `sync()`.
- Error code `redirect` (SY-6).
- `Transport::send_limited` (default provided) and `housewright_sync::limits`.
- Sync-state keys: `hosting:consent:dest:<id>`,
  `hosting:consent:extra:<extra>` (api), `gaptop:<device>`, `hist:…`,
  `unread:<device>:<seq>` (sync client).

## What was run (2026-11-29, on this branch)

- `cargo test -p housewright-sync --no-fail-fast`: every test binary ok
  (client_hardening 12, client_hardening_files 1, hosted 27, review 12,
  sync 11, verify 8, verify2 8, links 9, recall_feed 6, convergence 1,
  plan_sync 1, unit 6).
- `cargo test -p housewright-sync --features native-http --test http`: 1 ok
  (without the feature that file has no tests).
- `cargo test -p housewright-api --test sync --test hosting`: 5 + 2 ok.
- `cargo clippy -p housewright-sync -p housewright-api --all-targets -- -D warnings`: clean.
- `cargo fmt --check`: clean.
- Each new test was run once with its fix switched off and failed, except
  SY-6's, SY-7's and SY-12's (not re-run that way; SY-12's fails by
  construction, since `sync_forget` removed every key).
- Not run: `--workspace`, the app shell, the web worker, devices.
