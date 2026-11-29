# App integration fixes (security review 2026-11-29)

Branch `sec/app-integration`. Four follow-ups left by the other streams:
stepped sync in the app (SY-1 part 2), the owner's lock-screen decision
(SH-13), the Today "could not be shown" count (CO-1), and joining by the
household the invitation names (CO-1). Nothing here was run on a phone, an
emulator or the iOS Simulator; Kotlin and Swift were not compiled.

## 1. Sync in short steps (SY-1, part 2)

**What changed.** `app/src/lib/sync.ts` no longer calls `sync_now`. A sync
is a loop over `sync_step` until `done` or an error, with a pause between
steps (`setTimeout(0)`), so any other command, including "Stop syncing",
runs between two steps.

- Stop: `sync_stop`, `sync_move_server` and `hosting_delete_account`
  (noticed through the after-command hook `changed`) and
  `syncSettingsChanged` with sync off bump a generation number. A running
  loop sees it after the step in flight and ends quietly (no status, no
  error, no further step). A step that fails because sync was stopped is
  also swallowed.
- One loop at a time: while one runs, every later ask (timer, return to the
  app, "Sync now", a change) shares one follow-up sync, which is skipped if
  sync was stopped meanwhile.
- Bounds per run: 1000 steps or 5 minutes, then the loop ends; the next
  timed sync carries on from the saved cursor. Without this, a server that
  always has more would keep one loop (and the network) busy for ever,
  even though it no longer blocks the app.
- `sync_step` was missing from the `COMMANDS` list (`crates/api/src/lib.rs`)
  and the TypeScript types; added. `sync_now` stays for the CLI and the
  Home Assistant bridge.

**The shell (`app/src-tauri/src/core.rs`).** Unchanged: every interface
call is its own `api` command, which takes the core lock and drops it when
the command returns. With the loop in the interface the lock is free
between steps, so no loop is needed in Rust.

**The web worker.** Unchanged, checked by reading: it answers messages one
at a time in arrival order, each core call is synchronous and complete
before the next message is handled, and answers are matched to requests by
id (`wasm.ts`). An async path (binder PDF, label reading) may now have a
sync step run between its core calls; each core call is still whole, so
this is safe.

**Native callers (decided per caller).**
- Android `RecallReceiver` and iOS `Scheduler.handleRefresh` call
  `recall_check_background` (with a 25 s / 20 s budget). Not sync, and no
  stepped form exists. **Kept as is.** It can hold the lock while the app is
  open in the same process (Android), at most the budget plus one request
  (60 s timeout) plus the pause between CPSC pages. Making it stepped would
  need a change in `crates/api/src/recalls.rs` (not this stream's file):
  release between feed pages the same way. Worth doing later.
- No native code calls `sync_now` or a sync.
- `sync_join_poll` (finishing a join) and `sync_restore` still run one
  whole first sync inside the command (`finish_join`, `restore`). Kept:
  the person is on the pairing screen, nothing else is pending, and the
  sync client's own 5/10-minute bounds apply. A hostile server can make
  that one screen wait up to 10 minutes.

**What people notice.** Nothing, except that "Stop syncing" and every
other button answer within one step (a few requests) during a long sync
instead of after the whole sync.

Tests: `app/src/lib/sync.test.ts` (fake backend whose steps answer only
when the test says): `loops over sync_step until done, letting other
commands in between`, `"Stop syncing" between steps ends the sync
quietly`, `an error part way ends the loop and reports the status`,
`never runs two syncs at once; later asks share one follow-up`, `a server
that always has more cannot keep one sync going`. All five fail against
the old `sync.ts`. `Sync.test.ts` fakes `sync_step` now.

## 2. Hide reminder details on the lock screen (owner decision 2026-11-29)

**What changed.**
- Rust (`crates/api/src/lib.rs`, `dto.rs`): commands `lock_screen_hidden`
  and `set_lock_screen_hidden {hidden}`; stored in the core's `meta` table
  (`reminders_lock_screen_hidden`), like the recall-check switch: this
  device only, never synced, not in the export. Off unless switched on.
- `reminder_plan` and `test_reminder` now hand the phone
  `ScheduledReminderOut`: the reminder as before, plus `public: {title,
  body}` only when the setting is on (the one text that may be shown where
  anyone can see the phone: "Housewright" / "A reminder is due. Open
  Housewright to see it."). Off: the JSON is exactly as before.
  `Api::reminder_plan` (used by other Rust callers) is unchanged.
- Android (`Scheduler.kt`, `AlarmReceiver.kt`): with `public` present the
  notification is posted with `VISIBILITY_SECRET` and the plain text as its
  public version. Without it, nothing changes.
- iOS (`RemindersCore/Plan.swift`, `Sources/Scheduler.swift`): with `public`
  present the notification's own title and text are the plain line,
  everywhere.
- Settings (`Settings.svelte`, `reminders.ts`): a checkbox below "Try a
  reminder now", shown only in the Android and iOS apps (a browser's
  reminders never reach a lock screen). Changing it re-plans at once
  (`resync()`), which replaces every scheduled alarm (Android) and pending
  notification (iOS) with the new text. Notifications already shown stay
  as they were.

**Decision: Android uses VISIBILITY_SECRET, not PRIVATE.** The brief asked
for private visibility with a plain public version. Every notification is
already private by default, and Android shows a private notification in
full on the lock screen whenever the phone's own setting allows sensitive
content (the usual setting); the public version is used only when the
person has already told the phone to hide content. So PRIVATE would change
almost nothing. SECRET keeps the reminder off the secure lock screen
whatever the phone's setting; it still sounds or vibrates, and appears in
full, with Done and Reschedule, after unlocking. The cost: no plain line on
the lock screen itself. This follows the owner's words ("be able to hide
it") over the suggested mechanism; it was reasoned from Android's
documented behaviour, not checked on a phone. If the owner prefers a plain
line on the lock screen even at the risk that some phones show details,
switch to `VISIBILITY_PRIVATE` in `AlarmReceiver.hideOnLockScreen`.

**Wording (for the owner).**
- Setting, both phones: **Hide reminder details on the lock screen**
- Help, Android: "Your phone still sounds or vibrates for a reminder, but
  shows it only after you unlock. Done and Reschedule work as before."
- Help, iPhone: "An iPhone app cannot hide text on the lock screen only, so
  reminders then say only “A reminder is due” everywhere; open Housewright
  to see which. Done and Reschedule work as before. To hide details on the
  lock screen only and keep them after unlocking, leave this off and use
  your iPhone’s Settings > Notifications > Housewright > Show Previews >
  When Unlocked."
- What a hidden reminder says (iPhone, everywhere; Android public
  version): title "Housewright", text "A reminder is due. Open Housewright
  to see it." (a test reminder: "Test: Housewright").

The buttons keep working: the task id, kind and time are unchanged; only
the shown text changes.

Tests: `crates/api/tests/lock_screen.rs`
(`reminders_show_in_full_unless_this_device_hides_them`,
`the_setting_stays_on_this_device`); `app/src/screens/Settings.test.ts`
(new); Swift `PlanTests.testHiddenDetailsShowOnlyThePlainLine` (not run:
no Swift here).

## 3. Today says when it left tasks out (CO-1)

`today()` uses `ranked_tasks_counted` and returns `skipped_tasks` in
`TodayOut` (and `types.ts`). The Today screen shows one quiet line only when
it is above zero: "1 task could not be shown because part of its record
could not be read. Everything else here is up to date." (plural: "N tasks
… their records …").

Decision: the brief's example said "Check the task list", but there is no
task list screen, and the other screens fail on the same task rather than
show it, so pointing there would send people nowhere. The count covers
every property and switched-off tasks too (a skipped task's property is
unknown).

Tests: `crates/api/tests/today_skipped.rs`
(`today_counts_the_tasks_it_could_not_show`: a damaged row in the snooze
table, written with SQLite directly, so no status can be worked out);
`Today.test.ts` `says quietly when tasks could not be shown, and only then`.

## 4. A new device adopts the household its invitation names (CO-1)

- `Offer` (`crates/crypto/src/wire.rs`) gains `household: Option<String>`;
  the inviting device seals its own `household_id` into it.
- `Anchor` (`crates/crypto/src/recovery.rs`) gains the same optional field,
  sealed with the recovery key at setup and when a new recovery key is made.
- `finish_join` and `restore` record the named id in sync state
  (`adopt_household`); the first sync's adopt step calls
  `adopt_household_preferring(member, Some(id))` and then forgets the key.

**Stored formats.** Both fields are optional, left out when absent, and
read with a default, so an offer or anchor from an older test build still
opens and the device falls back to today's choice (merge order). An anchor
written now carries one extra JSON field inside the sealed box; an older
build reading it ignores unknown fields (`Anchor` does not deny them).
Anchors already on servers are not rewritten: a household restored with an
existing recovery key falls back until an owner makes a new recovery key.
I chose to change the anchor because it is the only source for the id that
the restoring device can trust (sealed with the recovery key; the server
cannot change it).

If the named household has not arrived after the first complete pull, the
device falls back too (that is `adopt_household_preferring`'s rule).

Tests: `crates/sync/tests/join_household.rs`
`a_new_device_adopts_the_household_its_invitation_names` (a paired device
plants a second household record dated 1970; a newly joining device ends up
in the real one, a store given the same operations without the id would
pick the plant, and a device restored with the recovery key ends up in the
real one). Fails with the preference switched off (checked for the join
path). Unit tests `wire::tests::an_offer_without_the_household_id_still_reads`,
`recovery::tests::an_anchor_sealed_before_the_household_id_still_opens`.

## What was run, and what was not

- `cargo test -p housewright-api --test today_skipped --test lock_screen
  --test api`: 1 + 2 + 9 passed.
- `cargo test -p housewright-sync --test join_household`: 1 passed (and
  failed once with the fix off).
- `cargo test -p housewright-crypto`: 43 + 1 + 0 passed.
- `npx vitest run`: 28 files, 145 tests passed. `npm run check`: only the
  three expected missing `web/pkg` / `web-binder/pkg` errors.
- `cargo fmt --check`: no differences.
- **Not run:** `cargo clippy -p housewright-api -p housewright-sync -p
  housewright-crypto -- -D warnings` was started and stopped because the
  disk fell below 2.5 GB (then to under 100 MB) while other agents built.
  The shell's Android clippy was not run (disk). The other api and sync
  test files (for example `crates/sync/tests/sync.rs`, which covers
  restore) were not run on this branch.
- **Not compiled:** Kotlin (`AlarmReceiver.kt`, `Scheduler.kt`), Swift
  (`Plan.swift`, `Sources/Scheduler.swift`, `PlanTests.swift`). Playwright
  tests not run and not changed.
