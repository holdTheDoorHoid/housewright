# Security review 2026-11-29: core data fixes

Branch `sec/core-data`, cut from `main` at 2083c66. Covers findings CO-1,
CO-2, CO-5, CO-6, CO-7, CO-9 and CO-12 from the core review, and the core
half of SY-3 (sync review) and WE-1 (web review). CO-3, CO-4, CO-8 and
CO-10 are left to the later library, binder and media stream.

Tests are in `crates/core/tests/core_hardening.rs` (one or more per
finding, named after it), `crates/core/tests/hostile_convergence.rs`,
`crates/api/tests/core_hardening.rs` (CO-1 through the app's commands),
and unit tests in `crates/core/src/hlc.rs`, `crates/core/src/oplog.rs` and
`crates/plan/src/faces.rs`. Each was run with its fix switched off and
failed, then with the fix and passed.

## The one rule that matters for every refusal

Every device applies the same operations, in different orders, and must end
in the same state. So every new rule that refuses or ignores an operation
looks **only at the operation itself**: its kind, its field and its value.
None looks at what the device already holds, at the device's clock, or at
anything else that can differ between devices. Two devices that receive the
same operation therefore always make the same decision about it, whatever
they received before or after. `hostile_convergence.rs` checks this with
honest and hostile operations in any order, in any batches, duplicated,
through sync and through the plain merge; with the attachment rule switched
off it fails (two records for one id then resolve by arrival order).

Refused operations are not stored in the operation log, so they are never
exported, never re-sent, and never count as "seen" for duplicate
detection. Sync's `ApplyReport` gains a `rejected` count next to
`too_far_ahead`.

## CO-1: one bad record no longer stops the app (fixed)

Confirmed: deleting the household, deleting the owner's member record,
setting the household name to a number, a nonsense time zone, or a task
pointing at a missing property each made `status`, Today, an item screen or
joining fail (the API test failed on the first one with the fix off:
`status failed: not_found: household ...`).

What changed:

- **The household, members and properties cannot be deleted**
  (`EntityKind::deletable`). The app has no command that deletes any of
  them, so no honest device ever sends such a tombstone. A tombstone for
  one is logged and ignored on every device. Refusal by kind only, so it
  cannot make devices diverge. Locally, `Store::delete` says "the household
  cannot be deleted".
- **Migration 11** brings a database that already applied such a tombstone
  into the state the new rule gives: the record is live again, and a row
  that only a tombstone ever touched is removed. This is exactly the state
  replaying the same operations under the new rule produces, so a migrated
  device and a device that applied the operations after the update agree.
- **Lenient reading** of the household, members and properties
  (`store::decode`, `EntityKind::read_leniently`): if the stored record no
  longer decodes, it is rebuilt from safe defaults plus every stored field
  that still decodes. Defaults: household name "Household", time zone UTC;
  member name "Member", role **limited**; property name "Home", time zone
  UTC, unknown climate. Every other kind reads as before (a row that does
  not decode is skipped). A pure function of the row.
- **Time zones**: `repo::zone_or_utc` turns a time zone that is not real
  into UTC. Used by `task_status`, onboarding suggestions, and in
  `crates/api/src/lib.rs` for `today_in`, the history and the reminder plan.
- **Task status**: a task whose property is missing uses the household's
  time zone and an unknown climate instead of failing.
- **Today**: `ranked_tasks` skips a task whose status still cannot be worked
  out instead of failing the whole list; `ranked_tasks_counted` returns how
  many were skipped (not yet shown anywhere; see "For the other streams").
- **Joining** (`adopt_household`) no longer insists on exactly one household
  record. New `adopt_household_preferring(member, prefer)` takes the
  household the invitation names when it has arrived; otherwise (and
  `adopt_household` today) the household whose first operation comes
  earliest in merge order, then the lowest id. A device that already has a
  household keeps the one it was set up with (`status` reads `meta`).
- An export written before the change may list one of these records as
  deleted; the import's consistency check now expects it live, so such a
  backup still restores.

Behaviour people will notice: none in normal use. In a damaged household,
screens open with "Household" or "Member" or UTC dates where a value was
unreadable, and the household or member can be renamed normally (saving
writes every field again). No repair command was added: after these changes
the person can always open the app and fix the record with the ordinary
settings, so there is no stuck state to repair, with one exception below.

Decisions and numbers:

- Default role "limited" for an unreadable role: showing someone as having
  less than they were given is safer than more. If the only owner's role is
  made unreadable, nobody can change roles in the app until a device
  rewrites it. A member can already do the same with a perfectly valid
  operation (`role: "limited"`; roles are an interface rule, D-98), so this
  is no new hole, but it is the one state the person cannot get out of in
  the app. **Owner decision needed** if that should change (for example, a
  rule that a household always keeps at least one owner on read).
- Joining by "first written": an attacker can backdate an operation's clock
  (the clock guard only refuses the future), so in the worst case a
  hostile member can still make a *new* device adopt a forged household.
  The real fix is for the invitation to carry the household id and sync to
  call `adopt_household_preferring`; see "For the sync stream".

## CO-2: values nested too deeply; backups read back (fixed)

Confirmed: a value 124 levels deep synced and stored; the export wraps it 5
more levels, past the JSON reader's 128, so every later backup would not
restore.

- `oplog::MAX_VALUE_DEPTH` = **32**. The deepest value the app writes is
  under 10 levels (a completion record's custom values; an inspection's
  rooms and entries); 32 leaves room for growth and keeps every export
  (32 + 5) and sync batch well under 128. Measured without recursion
  (`value_depth`).
- Enforced in one place, `oplog::op_problem`, called from every path: local
  changes (`commit_local`: an error, nothing written), sync
  (`apply_synced_ops`: counted as `rejected`), the plain merge and imports
  with history (`apply_remote_ops`), imports without history (`write_raw`
  goes through `commit_local`), and again inside `apply_op` as a backstop.
- `export::to_json` reads its own output back; `backup::write` reads the
  export back out of the finished zip. Either failing is an error that says
  the file "would not restore" and nothing should be saved. The `export`
  command (in `crates/api/src/lib.rs`) and `full_backup` (in
  `crates/api/src/records.rs`, not mine) both get this automatically
  because they call these functions; the message reaches the person through
  the normal error path. A database that already holds a too-deep value
  (stored before this change) now gets this error on every backup instead
  of a silent bad file; there is no repair command for that rare case.

## CO-7, SY-3, WE-1 (core half): malformed attachment records (fixed)

Confirmed: `Attachment::validate` ran only on local add; a synced record
could carry any `sha256`, `thumb_sha256` and `media_type`.

- `oplog::attachment_problem`: an attachment `$record` must have `sha256`
  and (if present) `thumb_sha256` as 64 lowercase hex characters, and a
  `media_type` in `model::ATTACHMENT_MEDIA_TYPES`. Refused otherwise, on
  every path (sync, merge, import, local).
- **The allowed media types are exactly `image/jpeg` and
  `application/pdf`.** Checked in the code, not guessed: `attach`
  (`crates/api/src/records.rs:282-336`) re-encodes every photo (JPEG, PNG
  or WebP in) as JPEG (`photo::prepare`) and stores `image/jpeg`, stores a
  PDF as `application/pdf`, and refuses anything else; the manual download
  (`crates/api/src/library.rs:971`) stores `application/pdf`; link photos
  (`crates/api/src/landlord.rs:1800`) store `image/jpeg`. Nothing else in
  the code creates an attachment.
- `Attachment::validate` now runs the same check, so local and remote
  rules cannot drift apart.
- `blobs::referenced` (the list file sync and the backup work from) skips
  any name that is not a hash, for records stored before this change.
- A record that does not decode at all is not refused (it is invisible to
  every reader already); only the fields that cause harm are checked.

Version skew: adding a media type later needs every device updated first;
an older device refuses records of a type it does not know, and those
records then exist on some devices and not others. This is written next to
the constant.

## CO-5: zip bombs on restore (fixed)

Confirmed: the export entry and every blob were inflated fully and held in
memory together before any check.

- Each entry is read through `take(limit + 1)` and refused as soon as it
  passes its limit, whatever its header claims; declared sizes are checked
  first so most bombs are refused before inflating anything.
- Limits: one blob at most **25 MB** (`MAX_DOCUMENT_BYTES`, the largest file
  Housewright keeps); all blobs together at most **2 x the zip's size**
  (photos and PDFs are stored uncompressed in a backup and barely compress
  anyway); the export at most **40 x the zip's size**, capped at **512 MB**
  (JSON compresses well, roughly 5-15x). A small backup always gets **64 MB**
  of each, so no real backup is refused for its size.
- Blobs are hashed one at a time, then stored one at a time after the
  import, so at most one blob (25 MB) is in memory at once, instead of all.
- Message: "... is far larger than a Housewright backup holds; this file is
  damaged or not a real backup".

## CO-6: imports in one transaction; clocks checked (fixed)

Confirmed: a failed import left the household id, author and some
operations behind, so every later import said "import needs an empty
database"; imports skipped the clock guard; `Hlc::bump` did `wall_ms + 1`.

- The whole import runs in one `Store::batch`. `batch` now also puts the
  in-memory clock and author back on failure, and the merge functions join
  an open batch instead of opening their own transaction. A failed import
  leaves the database exactly as empty as before.
- Clock check, a pure function of the file: a change dated more than
  **5 minutes** (the same `MAX_CLOCK_AHEAD_MS` sync uses, D-93) after the
  file's own `exported_at` is left out. So is a change `op_problem`
  refuses. The entities those changes touch are left out of the
  "history reproduces the entities" check on both sides, and
  `ImportReport.refused` counts them (0 for any file Housewright wrote).
- A file whose `exported_at` is more than **a day** ahead of this device's
  clock is refused ("this file says it was written on ..., which is in the
  future"). This one uses the local clock, which is acceptable here: it
  refuses the whole file or nothing, on one device, before anything is
  written, so it cannot make devices hold different operations.
- `exported_at` is now never earlier than the newest change's clock, so a
  device whose clock was set back after making changes still writes a file
  its own import accepts.
- `Hlc::bump` saturates: at the largest possible clock it stays put rather
  than wrapping to 1970 (release) or panicking (debug).

## CO-9: work bounded on attacker-sized data (fixed)

- `housewright_plan::faces` looks at no more than **2,000** walls
  (`MAX_FACE_WALLS`); past that it finds no spaces. A large house has a few
  hundred walls; at 2,000 the T-joint split is about 8 million cheap checks.
  10,000 walls took 17.6 s in a debug build before; now immediate. Pure
  function of the walls. Effect people could notice: on a floor with more
  than 2,000 walls "name this room" suggestions stop; rooms can still be
  drawn directly.
- The schedule engine leaves out completions dated more than **one day**
  after the `now` it is given (`now` is still a parameter; the engine stays
  pure). A completion logged for a future date counts once that date is
  within a day. Effect people could notice: a completion deliberately
  dated days ahead does not count until then.

## CO-12: plan records out of range (fixed)

Confirmed: an out-of-range wall end overflowed in the geometry (debug:
"attempt to subtract with overflow" in `geom.rs`).

`Store::floor_plan` now applies the editor's limits on read: walls with an
end out of range (or both ends equal) are left out; a room outline with a
point out of range is dropped (the room stays); out-of-range pins and
labels are left out; wall thickness is clamped to 10-2000 mm, the
background's width to 500-200,000 mm and opacity to 100, and a background
placed out of range is dropped; openings are clamped onto their walls as
before. `faces` also skips out-of-range walls itself.

Not done: the geometry functions themselves (`crates/plan/src/geom.rs`)
still assume in-range points. Every reader that goes through
`Store::floor_plan` is safe. I looked at the readers that list rooms
straight from the store (`crates/binder/src/data.rs:280`,
`crates/api/src/plan.rs:655`, `crates/api/src/landlord.rs:616`): they use
room names and whether an outline exists, not geometry, so they are safe
today. Any new code that runs geometry on a room it did not get from
`floor_plan` should apply the same check (an outline with a point outside
`geo::in_range` counts as no outline).

## For the other streams

**Sync stream** (`crates/sync`, `crates/api/src/sync.rs`):

- `ApplyReport.rejected` counts operations refused by the new rules; sync
  could surface it next to `refused_future_ops`.
- SY-3's other half is still needed: `sync_files` must skip and count any
  wanted hash that fails `blobs::is_hash` instead of `?`-aborting.
  `blobs::referenced` already filters old bad records, so this is defence
  in depth.
- Joining: carry the household id in the invitation and call
  `Store::adopt_household_preferring(member, Some(id))` from
  `client.rs:457-464` instead of `adopt_household`. Until then a hostile
  member who backdates a forged household record can steer a newly joining
  device (existing devices are not affected).

**Library / binder / media stream**:

- CO-7's other half: the binder (`crates/binder/src/build.rs:55-61`,
  `crates/api/src/binder.rs:528`) and job links
  (`crates/api/src/landlord.rs:1403`) should skip a missing or unreadable
  blob instead of failing the whole document. New records can no longer
  carry a non-hash, but old ones may, and a blob can simply be missing.
- WE-1 points 2-4 (sniff bytes in `attachment_file`, allow-list the type in
  `app/src/lib/files.ts`, open with noopener) are still needed: records
  stored before this change can still carry `text/html`. A one-off cleanup
  is not possible in the core without breaking convergence (records are
  append-only); readers must treat the stored type as untrusted.
- CO-4: `Household::currency()` is untouched here (the household is read
  leniently, but the currency string is whatever was stored).

**Interface**: `Store::ranked_tasks_counted` gives the number of tasks left
off Today because their status could not be worked out; the Today screen
does not show it yet (`TodayOut` is in `crates/api/src/dto.rs`, not mine).

## Checks run

See the final report for the exact commands and results. `cargo test -p
housewright-core -p housewright-plan`, `cargo test -p housewright-api`,
`cargo clippy -p housewright-core -p housewright-plan -p housewright-api
--all-targets -- -D warnings` and `cargo fmt --check`. Other crates
(`housewright-sync`, `-binder`, `-bridge`, `-server`) were not run on this
branch.
