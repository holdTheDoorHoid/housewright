# Roadmap

Phases are ordered so each one gives something usable and tests the riskiest
assumption early. Status as of 2026-11-28.

| # | Phase | Delivers | Status |
|---|---|---|---|
| 0 | Foundations | Interview, decision log, research, architecture | done |
| 1 | Core | Rust domain model, schedule engine (all kinds), SQLite storage, operation log, CLI, tests | done (merged 2026-11-27, PR #1); see below |
| 2 | App shell | Tauri 2 + Svelte on Android and web; items, tasks, one-tap completion; **prove local notifications with actions on Android** | done on branch `phase-2-app-shell` (PR #2): web verified in a browser; Android reminder proof passed on the emulator 2026-11-27 (see below) |
| 3 | Onboarding + templates | 10-question questionnaire, generic template set, prioritisation (life safety first), start-small activation | built on branch `phase-3-onboarding` (2026-11-27): Rust, web (Playwright) and Android emulator walk-through pass; see below |
| 4 | Records | Photos and documents, custom fields, home facts sheet, QR labels, costs | built on branch `phase-4-records` (2026-11-27): Rust, web (Playwright) and Android emulator checks; see below |
| 5 | House binder v1 | Typst binder: emergency page, main volume, sealed volume, change tracking for reprints | built on branch `phase-5-binder` (2026-11-28): all four editions (D-42 brought forward from Phase 9), Rust and web (Playwright) checks; Android emulator checks pass (one bug found and fixed); see below |
| 6 | Sync + encryption | Self-hosted server, end-to-end encryption, multi-device, members and roles, recovery key | built on branch `phase-6-sync` (2026-11-28): crypto, server, client, interface; Rust, web (Playwright, two browser profiles) and Android emulator checks; awaits an independent security review; see below |
| 7 | Home Assistant | Tasks as HA to-do/calendar/sensors, HA meters and events trigger tasks, device import, server as add-on | built on branch `phase-7-home-assistant` (2026-11-28): Rust bridge, Python integration (D-117), add-on files; Rust, Python (against the real bridge, HA 2026.10.4) and browser (Playwright) checks; the add-on image is not built or run yet; see below |
| 8 | Floor plans | Stage A: rooms on a grid, floors, item pins. Stage B: measured walls, angles, windows, area, PDF | built on branch `phase-8-floor-plans` (2026-11-28): Stage A and Stage B, binder pages, Rust, web (Playwright) and Android emulator touch checks; see below |
| 9 | Contractors and alerts | Contractor records and job history, warranty expiry, CPSC recall checks, insurance export, binder editions (handover, succession) | built on branch `phase-9-contractors` (2026-11-28): contractors with private fields and job history, warranties and notices, on-device CPSC recall checks (web included: the API allows any origin), insurance inventory PDF and CSV; Rust, web (Playwright) and Android emulator checks; see below |
| 9b | Recalls, ratings, inventory | The owner's answers to Q-18 to Q-22: tiered recall alerts with one notification, a recall feed from the sync server and automatic checks, household contractor ratings and look-up links, the master inventory with belongings and an insurance flag | built on branch `phase-9b-recalls-ratings-inventory` (2026-11-28): see "Phase 9b notes" below |
| — | Library hookup | The appliance library (D-127 to D-129) in the app: shipped offline, optional updates, matching from make and model, the manufacturer's section on a thing, manual saving | built on branch `library-hookup` (2026-11-28): see "Library hookup notes" below |
| — | Tools and supplies | The owner's request of 2026-11-28 (D-166 to D-168): what each task needs, what the household has and where, a shopping list by kind of store with a "next hardware-store trip" snooze, the reminder's missing-supply clause and Home Assistant's shopping list | built on branch `tools-and-supplies` (2026-11-28): see "Tools and supplies notes" below |
| 10 | iOS | Apple account, Mac/cloud builds, App Store | built on branch `phase-10-ios` (2026-11-29) without a Mac or an Apple account: Swift reminders plugin (D-233, D-234), the Xcode project generated in CI, an unsigned Simulator build and a smoke test on GitHub's macOS runners on every push; signing, TestFlight and the App Store wait on the owner ([IOS-RELEASE.md](IOS-RELEASE.md)); see below |
| 11 | Hosted + extras | Paid hosting, opt-in disclosure extras (email/SMS reminders, recalls), AI label reading, share links for contractors and tenants | built on branch `phase-11-hosting` (2026-11-28), in test mode only: hosted mode for the server (magic-link accounts, plans, Paddle, read-only lapse and deletion, quotas), extras (e-mail, web push with a contentless option, texts, AI label reading) with disclosure, caps and top-ups, the signed tenant page release, the encrypted download, app screens, deployment files and the go-live checklist; nothing deployed, no accounts or keys; awaits an independent security review; see below |
| 12 | Landlord depth | Multi-property dashboards, tenant problem reports, per-property costs | built on branch `phase-12-landlord` (2026-11-28): several properties everywhere, portfolio, costs per property and category with a tax-year CSV, tenant report links and contractor job links (end-to-end encrypted, D-179 to D-188), inspections; Rust and web (Playwright) checks; the link design awaits an independent review; see below |

Label scanning on the device (D-29) landed with Phase 4 on Android and the web.
Opt-in research data (D-32) was planned with Phase 6; it was not built (Q-11).

## Phase 1 notes

Built: the `housewright-core` crate (domain model with sensitivity flags,
pure schedule engine for every D-20 kind, prioritisation with start-small and
welcome-back, SQLite storage with migrations, operation log with hybrid logical
clocks and convergent merge, audit view, JSON export/import documented in
[FILE-FORMAT.md](FILE-FORMAT.md), TOML template format with ten generic starter
templates), and the `hw` command-line tool.

Not in Phase 1, by design: networking, encryption, file storage for
attachments (hash references only), contractor and fact commands in the CLI.
Design choices made along the way are recorded as *Proposed* D-50 to D-58.


## Phase 2 notes

Built: `housewright-api`, one JSON command surface over the core, shared by
every front end (D-63). `housewright-web` compiles that API to WebAssembly,
with SQLite on OPFS in a worker and one tab owning the database (D-61). The
Svelte 5 interface (`app/`) has these screens: Today (ranked, one-tap Done
with Undo and an optional note afterwards, reschedule to a moment, review
after three snoozes, welcome back after a lapse), Things grouped by room or
kind, thing detail, Add a thing from a bundled template with start small,
History, a three-question first run, and Settings (quiet hours, maintenance
window, export). The Tauri 2 shell and a custom reminders plugin cover
Android (D-62). The core gained a pure reminder planner and per-member
reminder times (D-59) and a lapse check (D-60).

Verified: Rust format, clippy (native and wasm) and tests; svelte-check;
vitest; and a Playwright run of the production web build in Chrome. That run
covers first run, add from template, start small, Done, History, a second tab
being refused, and data surviving a reload. The x86_64 debug APK builds.

**Android reminder proof: passed** on the Android 15 emulator, 2026-11-27,
via the emulator-only `~/Android/emu-adb` helper. All four checks pass:
(a) a reminder fires with the app in the background, (b) it fires after the
process is killed (Android restarts the app for it), (c) Done in the
notification records the completion with the app closed and it shows in
History, (d) the plan is rescheduled after a reboot. Evidence and a summary:
[phase-2-evidence/README.md](phase-2-evidence/README.md). The proof found one
bug, now fixed: Done on a *test* reminder logged a real completion. Still
untested: a real phone with aggressive battery saving (Samsung, Xiaomi), and
force-stop, which by Android design cancels alarms until the app is opened.

Not built in Phase 2: photos ("Done + photo" waits for attachments in
Phase 4), the weekly digest (P5), adding a calendar entry when rescheduling
(P6), reminders on the web when the page is closed (Phase 11), iOS
(Phase 10), and the full questionnaire (Phase 3).


## Phase 3 notes

Built (decisions D-64 to D-69):

- **Home questions**: name and home name, then ten questions, one per
  screen, each skippable ("Not sure"), with progress and Back. Answers are a
  `Profile` entity per property, through the operation log. "Redo the home
  questions" in Settings only adds.
- **Starting plan**: everything the answers imply is recorded with its tasks
  switched off; four tasks are switched on (five with children or older
  adults), alarms first, one per thing, routine before long-cycle, one place
  for the top water or fire task. The screen shows each task's why and
  source and "Your home, so far: N things recorded"; the full list is one tap
  away but never the landing page.
- **One suggestion a week** on Today (Add / Not for us / Later), seasonal via
  the existing windows; "Not for us" is permanent.
- **Climate from ZIP, offline**: a 199 KB table of NOAA 1991-2020 frost dates
  and hard-freeze flags for every US ZCTA, built reproducibly by
  `tools/climate-build` from public domain data ([DATA-SOURCES.md](DATA-SOURCES.md)).
- **Templates**: 45 generic templates in eight fixed categories, with a
  quality test.
- Storage schema 2 and export version 2; Phase 2 exports still import
  (tested with a fixture written by the Phase 2 code). `Store::batch` writes
  onboarding in one transaction (D-70).

Verified: Rust format, clippy (native and wasm), tests; svelte-check;
vitest; Playwright on the production web build (first run, all ten
questions, starting plan, Today with only the switched-on tasks and one
suggestion, the full suggested list, Done, add a thing, redo the questions,
second tab, reload); and a walk-through on the Android 15 emulator with
screenshots in [phase-3-evidence/README.md](phase-3-evidence/README.md).

Not built in Phase 3: room-by-room walks with label photos (D-24's second
half; Phase 4 with attachments), editing a thing's template fields after
onboarding (for example a boiler whose fuel was not known), a "weekly in
season" schedule kind, frost dates for places outside the US, and correcting
the looked-up frost dates by hand in the interface.


## Phase 4 notes

Built (decisions D-71 to D-79):

- **Photos and documents**: stored once by content hash beside the
  database (a folder on Android, a second SQLite file in OPFS on the web),
  behind a `BlobStore` trait ready for Phase 6 encryption. Photos are shrunk
  on the device to 1600 px JPEG with a thumbnail (camera metadata, including
  location, dropped); PDFs kept as-is up to 25 MB. On a thing ("Add a photo
  or PDF", with a kind), on a completion (after Done), on a fact. Deleting
  is a tombstone, then unused blobs are removed. PDFs open in a new tab on
  the web and in the phone's viewer on Android.
- **Full backup**: one ZIP of the JSON export plus every file; restore from
  the first-run screen accepts the ZIP or a JSON export. Export version 3;
  Phase 2 and Phase 3 exports still import.
- **Custom fields**: an edit form for a thing's details and template fields,
  fields of your own on one thing or every thing of that kind, all six
  types, sensitivity from the name by default. Changing a field offers
  conditional tasks (never switches them on) and lists ones that no longer
  apply.
- **Done, then details**: the Done toast offers "Add details": a note,
  photos, costs (parts, labour, contractor, other) and the task's own
  readings. Nothing is asked before Done.
- **Home facts sheet** (Home tab): six groups, one suggested question at a
  time from the home profile, sensitive values hidden until revealed (owner
  only), never in History or reminders.
- **Costs**: totals by year, thing and home in the household's currency.
- **QR stickers**: a code per thing (`HW-` and five characters), a PDF sheet
  with a configurable grid, the phone's camera opens `housewright://item/…`
  links on Android, "Scan a sticker" reads a photo on any platform, and the
  code can be typed.
- **Label reading** on the device with ocrs (models bundled, CC BY-SA 4.0):
  brand, model and serial candidates, a matching template, always checked
  by the person before saving.

Sizes (measured 2026-11-27):

| | Before (Phase 3, 5dd1ff2) | After | Change |
|---|---|---|---|
| Web: WebAssembly core | 4.30 MB (1.62 MB gzip) | 8.56 MB (3.22 MB gzip) | +4.26 MB (+1.60 MB gzip), mostly the OCR runtime |
| Web: OCR models, fetched on first label read only | none | 12.2 MB (11.4 MB gzip) | +12.2 MB, only when used |
| Android native library (x86_64 debug, stripped) | not rebuilt | 48.1 MB | about +18 MB: 12.2 MB models + about 5.8 MB of library code (estimate; see `phase-4-evidence/README.md`) |

Timings: reading the synthetic rating plate took about 3 s natively (test
build, optimised dependencies), about 16 s in Chrome the first time
(including fetching and loading the 12 MB of models), and about 24 s on the
Android emulator in a debug build (first use, including loading the
models).

Verified: Rust format, clippy (native and wasm), tests (blob dedupe and
garbage collection, photo downscaling, ZIP round trip, QR encode/decode,
rating-plate heuristics on six synthetic plates, OCR on a synthetic plate
photo, sensitive values absent from History and reminders, older exports);
svelte-check; vitest; Playwright on the production web build; and the
Android emulator checks in [phase-4-evidence/README.md](phase-4-evidence/README.md).

Not built in Phase 4: "Done + photo" as a notification button (photos are
added in the app after Done), attachments on contractors in the interface
(the model and API accept them), the room-by-room walks of D-24, offline
label reading on the web before the first use, item fields that look like
sizes copied onto the facts sheet, and syncing blobs between devices
(Phase 6).


## Phase 5 notes

Built (decisions D-80 to D-88):

- **`housewright-binder`**: gathers one property's data, takes everything
  sensitive out for the main volume (the main builders can only see a
  redacted copy), builds the editions as a document model, and typesets
  them with Typst embedded (two Lato fonts compiled in; no files, no
  network; every piece of household text written as an escaped string
  literal). Each section starts on a new page with its own numbers and the
  footer "Printed Nov 28, 2026 · Water 3".
- **Editions**: the emergency page (one page, always, Letter or A4: shutoffs
  with their photos, who to call, gas smell, carbon monoxide alarm, water
  leak, no power), the household binder and its sealed volume ("SEALED —
  keep in a safe place", with a placeholder page for the Phase 6 recovery
  key), the handover edition (no names, costs optional, transferable
  warranties, no sealed volume) and the succession edition (accounts and
  utilities to transfer, as tick lists, numbers in the sealed volume). The
  handover and succession editions were planned for Phase 9; they are done.
- **Stays current**: every print records a fingerprint per section; the
  screen says how many sections changed since the last print and prints
  just those. After the first print a yearly "Reprint the house binder"
  task exists, switched off, offered once.
- **Interface**: Home, then House binder: pick an edition, see the
  sections with "changed" markers, print the main volume and the sealed
  volume as separate PDFs, say where the sealed volume is kept, keep a
  short "Who to call" list (emergency contacts go on page 1) and the
  house's quirks. A thing's page has "Quirks only you know".
- **Web**: Typst is a separate WebAssembly module fetched only on the
  first print (D-80); Android and the desktop typeset in-process.
- Storage schema 4 and export version 4 (`binder_print`, contractor
  `emergency`); Phase 3 exports still import and print.

Sizes (measured 2026-11-28):

| | Before (Phase 4) | After | Change |
|---|---|---|---|
| Web: main WebAssembly module | 8.56 MB (3.23 MB gzip) | 9.41 MB (3.46 MB gzip) | +0.85 MB (+0.24 MB gzip): the binder's own code, without Typst |
| Web: binder module (Typst), fetched on the first print only | none | 30.9 MB (11.6 MB gzip) | only when someone prints |
| Web, for comparison: Typst inside the main module | | 38.3 MB (14.2 MB gzip) | +29.8 MB (+11.0 MB gzip); why it was split (D-80) |
| Android native library (x86_64 debug, stripped) | 48.1 MB | 114.6 MB | about +66 MB in a debug build (Typst's symbols alone are about 29 MB). A release build (`opt-level = "s"`, LTO) was not measured; the web module above suggests Typst costs roughly 25 to 30 MB there too. |

Making the household binder for the emulator's test household (about
twenty things, few photos) took about 2 s on the emulator in a debug build, from
the tap to the PDF viewer. The web's first print also fetches the 11.6 MB
module; it was not timed separately.

Verified: Rust format, clippy (native and wasm), tests (no sensitive value
in any main volume: document model, laid-out pages and `pdftotext`
output; the sealed volume holds every one; private rating never printed;
handover anonymised; emergency page one page when crowded, on Letter and
A4; hostile strings print literally and change nothing; a section's
fingerprint changes only with its content; reprinting only changed
sections; only the owner prints the sealed volume; the web's
bundle-render-record path); svelte-check; vitest; Playwright on the
production web build (every edition and the sealed volume, the change
marker and a reprint). PDFs of a demo household were looked at page by
page; see [phase-5-evidence/README.md](phase-5-evidence/README.md).

Not built in Phase 5: editing a contractor's licence, insurance or private
rating in the interface (Phase 9), a screen per room for room quirks (the
data model and the binder support them), choosing which property to
print when there are several (the API takes a property id; the screen
prints the first), printing manuals themselves into the binder, and
non-Latin scripts in the binder (Lato covers Latin, Greek and Cyrillic;
other text would print as empty boxes).


## Phase 6 notes

Built (decisions D-89 to D-98; design and threat model in
[SECURITY.md](SECURITY.md); running a server in
[SELF-HOSTING.md](SELF-HOSTING.md)):

- **`housewright-crypto`**: device keys (Ed25519 + X25519), the household
  key chain with epochs, HPKE key envelopes, encrypted and signed operation
  batches (XChaCha20-Poly1305), encrypted files with keyed-hash names, the
  signed roster hash chain, signed requests, pairing codes with a committed
  six-digit safety number, the printable recovery key and its anchor.
- **`housewright-server`**: one binary, axum + SQLite, stores and relays
  only ciphertext; device-signed requests with a replay window; the roster
  checked as clients check it; rate limits on the open endpoints; body
  limits; TLS (rustls) or behind a proxy; a systemd unit and a Dockerfile.
- **`housewright-sync`**: resumable push (sealed and saved before sending),
  paged pull with every receiver check, files up and down (big ones when
  opened), pairing, removal with key rotation, recovery-key restore and
  replacement. **The Phase 1 clock gap is closed** (D-93): operations more
  than five minutes ahead of the server's receive time are refused, the
  same way on every device, and the person is told the clock looks wrong.
- **Interface**: Settings, Sync and devices (off by default; your own
  server; hosted "coming later"; the recovery key shown once, with a
  confirmation and "print the sealed volume with this key"; devices with
  last seen; add a device or person; remove; sync now; a new recovery key;
  stop syncing here). First run: join a household, or restore with a
  recovery key. The sealed volume's recovery page now prints the server
  and, on the print made at setup, the key.
- Storage schema 5 (`sync_state`, `sync_remote`); the export format is
  unchanged (version 4): keys are never exported (FILE-FORMAT.md).

Sizes (measured 2026-11-28): the web's main WebAssembly module is
10.16 MB (3.77 MB gzip), up from 9.41 MB (3.46 MB gzip), about +0.75 MB
for the cryptography and the sync client. The Android library gains rustls,
ring and ureq (see `phase-6-evidence/README.md`).

Verified: Rust format, clippy (native and wasm), tests including the
security tests listed in SECURITY.md (three-device convergence property
test with offline periods, dropped connections and server restarts; no
plaintext in the server's files; tampering, moving, replay, forged
authorship, removed devices, a middleman with the pairing code, the clock
guard, recovery restore); svelte-check; vitest; Playwright on the
production web build with a real server and two browser profiles; and the
Android emulator paired with a browser profile
([phase-6-evidence/README.md](phase-6-evidence/README.md)).

Not built in Phase 6: background sync on Android (sync runs while the app
is open), scanning the pairing QR with the new device's camera (the code is
typed, or the QR text pasted), Android Keystore / WebCrypto wrapping of the
device keys (D-95), cryptographic limits for limited members (D-98),
detecting a server that forks or withholds roster versions, reporting gaps
in a device's batch numbers, re-stamping changes made with a clock far
ahead, the hosted service and opt-in research data (Phase 11, Q-11).

Independent security review (2026-11-28,
[security-reviews/2026-11-28-phase6-review.md](security-reviews/2026-11-28-phase6-review.md)):
verdict "ship after fixes". Every finding was fixed or mitigated the same
day (D-99 to D-105, regression tests in `crates/sync/tests/review.rs`); the
remaining limits are listed in SECURITY.md. The reviewer's verification
pass found new problems in the fixes (N1 to N6, L6); those were fixed too
(D-106 to D-111, `crates/sync/tests/verify.rs`). The Android emulator pairing
was not re-run after the fixes (not enough disk for an Android build); the
Rust and browser tests cover the protocol changes.

## Phase 7 notes

Built (decisions D-117 to D-126; owner questions Q-12 to Q-14; how it
fits in [ARCHITECTURE.md](ARCHITECTURE.md#home-assistant-phase-7); what
Home Assistant can see in [SECURITY.md](SECURITY.md); setup in
[integrations/home-assistant/README.md](../integrations/home-assistant/README.md)):

- **`housewright-bridge`** (`crates/bridge`): a headless household member
  device. Pairs with the app's code and safety number (from Home
  Assistant's setup, or `housewright-bridge join`), refuses an owner's
  device code, keeps its own SQLite and keys, syncs every minute and soon
  after changes. Local JSON API on 127.0.0.1:8788 with a bearer token
  (constant-time compare): status, snapshot, tasks, items, members,
  complete (for a named person), snooze, meter readings (throttled,
  delta, counter restarts), events, device match and import, pairing,
  sync. `housewright-bridge demo` makes a sample household for trying it.
- **Core**: the `triggered` schedule kind (D-118) with leak and
  low-battery tasks in five templates; `MemberKind::HomeAssistant` and
  `Completion.done_by` (D-122); History says "via Home Assistant"; usage
  baselines at the reference instant (D-121). Export version 5.
- **Integration** (`integrations/home-assistant/custom_components/housewright`):
  config flow with pairing and reauth, a Maintenance to-do list and
  calendar, a state sensor per task, a "Tasks ready to do" summary
  sensor, "Mark done" buttons, four services, options for the poll
  interval and default person, device import, sensor links to meters and
  events, diagnostics with redaction; two blueprints; `hacs.json`.
- **Add-on** (`integrations/home-assistant/addon/`): server and bridge in
  one container, data in `/data`, registration token on.
- **App**: "Home Assistant" when adding a device or person; the bridge
  marked "Home Assistant bridge" in the device list; a "Connect Home
  Assistant" page (from Settings and from Sync and devices).

Verified: Rust format, clippy (native and wasm), cargo deny, tests
(bridge: token on every route, nothing sensitive in any answer, every
path, pairing and convergence with an app device through the real
server); Python: ruff, mypy, 22 tests with Home Assistant's own test
harness against the real bridge; a smoke start of a real Home Assistant
2026.10.4 core loading the integration (23 entities); svelte-check,
vitest; Playwright (`app/tests/ha.spec.ts`): a household made in the
browser pairs the bridge, the bridge completes a task for Ana and sends
meter readings, and the browser's History shows "via Home Assistant" and
the usage task comes due.

Not built or not checked: the add-on image was not built (no Docker here)
nor run on Home Assistant OS; HACS and add-on store publishing (Q-12);
push updates (the integration polls); custom Assist intents (D-125; the
to-do list's built-in sentences were not tried with a voice pipeline);
NFC tags; Android (nothing changed there beyond the shared interface).

## Phase 8 notes

Built (decisions D-130 to D-135; owner questions Q-15 to Q-17; how it fits
in [ARCHITECTURE.md](ARCHITECTURE.md#floor-plans-phase-8); the stored
shapes in [FILE-FORMAT.md](FILE-FORMAT.md#floor-plans-version-6)). The
owner's appliance-library decisions (D-127 to D-129) were recorded in the
same branch; the library is not wired into the app.

- **`housewright-plan`** (`crates/plan`): pure geometry in whole
  millimetres: shoelace areas, perimeters, wall lengths and angles,
  polygon checks, point-in-room, label points, snapping (corners, 90° and
  45°, a fractional grid), rooms found from walls (ends and T joints),
  rectangles and L shapes, and lengths typed and shown in feet and inches
  or metres. Unit tests, property tests (area and perimeter invariant
  under moving, turning, restarting and reversing an outline; snapping
  idempotent and close; lengths surviving format and parse), and shared
  vectors also run by the interface's tests.
- **Core**: new kinds `wall`, `opening`, `plan_pin`, `plan_label` (one
  record each, so concurrent edits to different ones merge), `room.outline`
  (one field), `floor.background`, `fact.pin`, `household.units`; schema
  6, export version 6 (older exports and the Phase 2/3 fixtures import
  unchanged). `core::plan`: the floor projection (forgiving about what a
  merge leaves behind), pins that put things in rooms, deleting a wall,
  pin or floor cleanly. Convergence property test for concurrent plan
  edits, and a sync test of two people editing one plan offline through
  the real server.
- **Commands**: floors, floor_plan, save_room_shape, remove_room_shape,
  save_walls, delete_wall, save_opening, delete_opening, save_pin,
  delete_pin, save_label, delete_label, set_background, set_units,
  plan_restore (undo/redo); a thing's detail carries its pin; facts carry
  a pin link; files can be attached to a floor.
- **Editor** (`app/src/screens/Plans.svelte`, SVG): floor switcher; Room
  (rectangle or L by dragging, with size and area as you drag; name it or
  pick an existing room); Walls (corner by corner, live length, direction
  and corner angle, typed lengths, close the shape, closed spaces offered
  as "Tap to name"); Door and Window on a wall with typed width and
  position and a flippable swing; Pin (a thing or a named spot, private
  option, link to a shutoff fact); Label; Move (pan, pinch, scroll zoom,
  drag corners, room corners and pins); trace over a photo (dimmed,
  movable, real-life width typed); undo/redo; keyboard shortcuts; every
  item also in lists under the drawing; units setting; "Print this floor".
  A thing's page shows a small plan with its pin, or offers to place it
  once a floor is drawn.
- **Binder**: one page per drawn floor (rooms with areas, walls, doors
  with swings, windows, numbered pins, labels, scale bar), a room-area
  table with the total, a pin legend; shutoff pins dark and named on the
  emergency page ("Basement plan, pin 2"); private pins, pins of private
  things and labels marked private stay out of the main volume.

Verified: Rust format, clippy (native and wasm), tests (plan, core,
convergence, sync, api including binder PDFs read back with `pdftotext`
and looked at with `pdftoppm`); svelte-check, vitest (geometry and
readouts against the shared vectors, the plan screen); Playwright
(`app/tests/plans.spec.ts`): two rooms dragged and named, a pin that
moves its thing into the kitchen, a second floor with walls tapped and
one typed (12' 6" exactly), the closed space named, a door added, undo
and redo, a traced picture, reload, the thing's plan thumbnail, and the
floor printed as a PDF in the browser; a phone-sized pass. Android
emulator (debug x86_64 APK, `input swipe`/`tap`): a room dragged out by
touch and named, a thing pinned (it moved into the kitchen), one-finger
pan in Move; screenshots in `docs/phase-8-evidence/android/`. Screenshots
and the PDF are in `docs/phase-8-evidence/`.

Not built or not checked: LiDAR scanning (D-25, later); tracing over a
PDF (photos and screenshots only, Q-17); a drawn plan snippet on the
emergency page (Q-16); walls crossing in an X are not split into rooms;
pinch zoom was not exercised by any test (adb input cannot do two
fingers; mouse, wheel, buttons and one-finger touch were).

## Phase 9 notes

Built (decisions D-136 to D-146; owner questions Q-18 to Q-22; how it fits
in [ARCHITECTURE.md](ARCHITECTURE.md#contractors-and-alerts-phase-9);
what is sent and what stays private in [SECURITY.md](SECURITY.md); the
stored shapes in [FILE-FORMAT.md](FILE-FORMAT.md), version 7). The binder
editions planned here (handover, succession) were done in Phase 5.

- **Contractors** (Home, Contractors): add and edit name, company, trades,
  phone, email, website, service area, licence and insurance (number and
  end date; the certificate attached on their page), notes, the emergency
  flag, and the private rating, "would hire again" and private notes
  ("Just for you · Private"). A page per contractor: Call and Email (the
  phone's dialer and mail app), licence and insurance state, attachments,
  jobs with thing, room, date and cost, and the total spent. After Done,
  "Add details" asks "Who did it" (a listed contractor, or a new one by
  name). The binder's "Who to call" form keeps working and leaves the new
  fields alone. This closes the Phase 4 and 5 gaps (contractor attachments
  in the interface; licence, insurance and rating editor).
- **Warranties**: a length (years or months, from the earlier of the
  install and purchase dates) or an end date, who gives it, whether it
  transfers, a registration link; the thing's page shows it and, when it
  ends within 60 days, "book a check-up while it is covered" and the
  registration link; a Warranties view (ending soon, covered, ended).
- **Notices**: warranties (about 60 and 7 days before) and licences and
  insurance of contractors marked "would hire again" (30 days before) join
  the reminder plan, in the maintenance window, out of quiet hours, within
  the cap; no Done button; they open the thing or the contractor.
- **Recall checks** (Home, Recalls): off by default; when switched on the
  device downloads ten years of US recalls from the CPSC in yearly
  windows (dates only in each request), then only what is new on "Check
  now"; matching on the device with its evidence, the official notice,
  hazard and remedy; "Not mine" (synced); a calm card on Today. The CPSC
  API allows any origin, so the web build checks too.
- **Insurance inventory** (Home, Insurance inventory): a PDF (cover, rooms
  with a photo per thing, totals and receipts) and a CSV; sensitive things
  and details only when the owner ticks "Include sensitive items".
- **Things**: price paid and estimated value; the owner can mark a thing
  or its serial private from the edit form.
- Storage schema 7, export version 7; older exports import unchanged.

Verified: Rust format, clippy (native and wasm), tests (warranty dates and
states; notices with leads, quiet hours and the maintenance window; recall
parsing and matching against a recorded CPSC response, the request
carrying dates only; contractors' jobs and spend, "who did it" after Done,
voided jobs; private contractor fields left out of every binder edition,
of the inventory, of limited members' screens and of every Home Assistant
bridge answer; the inventory's PDF text, laid-out pages and CSV without
sensitive things by default and with them when the owner asks; older
exports); cargo deny; svelte-check, vitest; Playwright on the production
web build (`app/tests/phase9.spec.ts`, every CPSC request intercepted and
checked) and every earlier spec; the Android emulator (Call opens the
dialer, a warranty notice fires without Done buttons, the live CPSC list
downloads, the inventory PDF opens; `docs/phase-9-evidence/android/`).
The inventory PDF was looked at page by page and its layout fixed; see
[phase-9-evidence/README.md](phase-9-evidence/README.md).

Not built or not checked: a notification for a new strong recall match
(Q-18) and automatic weekly recall checks (Q-21); recalls from outside the
US; a per-thing "include in the inventory" choice (Q-22); attaching the
receipt files themselves to the inventory (they are listed; the files are
in the full backup); currency conversion (amounts in another currency are
counted, not added); the Android check of tapping a notice from another
screen (the app was already on that thing); the notice receiver logs
nothing when notifications are not allowed.

## Library hookup notes

Built on branch `library-hookup` (2026-11-28), D-147 to D-152.

- **Shipped offline**: `library/` is the appliance library at commit
  `d623c10` (version 2026.11.28: 94 brands, 198 families), copied and
  checked by `tools/library-sync`, packed into the program as one 89 KB
  gzip bundle and parsed in Rust (`core::appliances`) on first use.
- **Updates** (Settings, Appliance library): off by default, "Check now",
  weekly when switched on; two plain GETs of public files on GitHub's raw
  host; size limits, SHA-256 against the release note, every library
  check, newer only; kept on the device; "Go back to the version that came
  with the app". Nothing is published yet (Q-23); signing is Q-24.
- **Matching**: make (label spellings) and model (the library's patterns,
  up to two OCR swaps, most specific pattern first), narrowed to the kind
  of thing; suggestions with their reasons while adding a thing (typed or
  from a label photo) and on any thing's page with a make but no family
  (so Home Assistant imports get them too); the person confirms; "None of
  these" is remembered until the make or model changes.
- **On a thing**: "From <Brand>": official manual and support links (open
  outside the app), maintenance facts in our own words with source links
  and checked dates, parts and supplies as data (also in the API's
  `supplies` command for the coming tools and supplies list), the warranty
  summary, recalls the library lists, and, where the maker's advice for a
  task differs, both side by side with "Use <Brand>'s" / "Keep the usual"
  (recorded on the task; the task then says "manufacturer guidance
  (<Brand>)" with a link).
- **Manuals**: on Android and desktop, "Save the official manual to this
  thing" downloads a family's PDF link from the manufacturer's own domains
  (redirects checked hop by hop, 25 MB, must be a PDF) into the thing's
  files; on the web the page opens in a new tab, with "Add the PDF you
  saved" and a plain explanation.
- **Credit**: Settings, About; every "From <Brand>" section; THIRD-PARTY.md.
- Export version 8; no storage migration.

Not built: whole new tasks a family might add (the library has none yet);
a family on a Home Assistant import (the thing's page asks, Q-27);
templates moving to the library repository (D-128, later); signed
releases (Q-24).

## Phase 9b notes

Built on branch `phase-9b-recalls-ratings-inventory` (2026-11-28): the
owner's answers D-153 to D-157 and the build's D-158 to D-165; new owner
questions Q-28 to Q-33. What is sent where:
[SECURITY.md](SECURITY.md#phase-9b-the-recall-feed-household-ratings-outside-look-ups-d-153-to-d-165);
the server option: [SELF-HOSTING.md](SELF-HOSTING.md#the-recall-feed);
the stored shapes: [FILE-FORMAT.md](FILE-FORMAT.md), version 9.

- **Recall tiers** (D-153): a recall that names a thing's model (or its
  series, brand matching) is a card and one notification, once, in the
  person's maintenance window and out of quiet hours, with the hazard,
  what to do and the official notice; a thing whose model is recorded
  and not named gets nothing; a thing with a brand and no model gets one
  quiet card (no notification) for all its brand-and-kind recalls, with
  "Photograph the label", "Type the model" and "None of these are mine".
  Things with a brand and no model are also asked about, one at a time,
  in the weekly suggestion slot and on their own page.
- **The recall feed** (D-154, D-158, D-159): `housewright-server`
  downloads the CPSC list hourly (configurable, conditional requests,
  back-off; `--no-recall-feed` to switch off) and serves pages by cursor
  to signed devices; the devices check every page and match on the
  device. A small shared crate, `crates/recalls`, holds the format.
- **Automatic checks** (D-160): with sync, the feed about hourly while the
  app is open; without sync, or when the server has no feed or its copy
  is three days old, the CPSC directly about once a day; on Android also
  a daily inexact alarm (`RecallReceiver`) that checks in the background
  and re-plans reminders.
- **Household ratings** (D-155, D-162): each person's rating and "would
  hire again", the household score, dated household notes; limited
  members see them only when an owner switches it on (Contractors). Still
  never printed or sent to Home Assistant.
- **Look-up links** (D-156): Google Maps, Yelp and BBB searches from the
  contractor's page, opened outside the app; nothing fetched or stored.
- **Master inventory** (D-157, D-163): Home, Master inventory: every
  thing with filters (room, kind, value, listed or not) and totals; "Add
  a belonging" (thirteen kinds, no tasks; photo, value, receipt, make,
  model and serial optional; "Save and add another"); an "Insure" switch
  per thing (on for belongings and things with a price or value), also
  on the thing's edit form; the insurance PDF and CSV follow it and the
  cover says how many things are not listed.
- Storage schema 8, export version 9 (D-165); older files import.

Verified: `cargo fmt --check`; clippy (workspace, all targets, and the
two wasm crates); `cargo test --workspace` (recall tiers on the recorded
CPSC response; feed pages, checks and the check plan; the server's
downloads from a stand-in CPSC with deltas by cursor, conditional
requests, page limits, authentication, and no household data on the
server; the real HTTP fetcher against a local stand-in; the device's
fallback when the feed is stale or off; the one notification in the
window and out of quiet hours, never twice; per-person ratings, the
household score, the limited-member switch, nothing in the binder or the
bridge; belongings, the insurance flag and the export that follows it;
exports round-trip and older fixtures import); `cargo deny` (advisories,
licences, sources); svelte-check, vitest; the web build and every
Playwright spec, including `app/tests/phase9b.spec.ts` (tiers, the feed
through a real server, the master inventory, household ratings and
look-ups); the Android emulator (one recall notification for the named
model at the end of quiet hours, a quiet card and no notification for the
brand-only heater; `docs/phase-9b-evidence/android/`).

Not built: Q-29's weekly spot check of the feed against the CPSC; one
notification per person rather than per device (Q-30); live outside
ratings (Q-28); attaching a photo from the master inventory's list (the
quick form takes one when adding; afterwards on the thing's page).


## Tools and supplies notes

Built (D-166 to D-178, owner questions Q-34 to Q-37):

- `supplies/types.toml`: 76 generic kinds (tools, supplies used up a
  little at a time, counted things), each with its kind of store, an
  optional size or part number, `accepts` and synonyms; no brands.
- Every one of the 143 template tasks says what it needs (`needs`): 106
  need something, the 37 others (mostly "Book ..." tasks) `needs = []`.
  New task: "Clean and lubricate window and door tracks".
- The household's tools and supplies (`supply` records, synced): Tools
  and supplies screen from Home, with suggestions from a product's name,
  have it / running low / out, counts, where it is kept.
- "What you'll need" on every task page; "I have this" in one tap;
  "Wait for my next store trip".
- The shopping list (from Home and from a task): tasks due in the next 21
  days (a setting, 1 to 120), summed by kind and size, grouped by kind of
  store, ticked bought at the store (with Undo and one optional "where
  will you keep it?"); store-trip tasks come back when their things are
  bought.
- Reminders add one clause naming at most two missing things.
- "Used up" and "running low now" after Done.
- Home Assistant: the bridge's `/api/v1/shopping` and
  `/api/v1/shopping/bought`; the integration copies missing items to
  `todo.shopping_list` (an option) both ways.
- Storage schema 9, export version 10 (D-178).

Verified: `cargo fmt --check`; clippy (workspace, all targets, and the two
wasm crates); `cargo test --workspace` (matching, sizes, counts, the
shopping list's sums, the reminder clause, every template's needs, the
owner's example, bought, the store-trip snooze, used up, export and a
version 9 file, the bridge's shopping routes and schema fixture);
`cargo deny`; ruff, mypy and pytest for the integration against the real
bridge (Home Assistant 2026.10.4: added once, ticked off in HA marks it
bought, bought in the app ticks it off, deleted stays deleted, switched
off, no entity); svelte-check, vitest; the web build and every
Playwright spec, including `app/tests/supplies.spec.ts`
(`docs/supplies-evidence/`); the Android emulator (x86_64 debug APK over
existing data: the reminder notification said "You'll need a furnace
filter (16x25x1) (you're out)" and the shopping list on a phone screen,
`docs/supplies-evidence/android/`; the clause's wording was then changed
to "a 16x25x1 furnace filter", checked by the Rust tests, not again on
the emulator).

Not built: the binder's "Supplies to keep on hand" page (Q-34); needs on
the household's own tasks (Q-35); photos or barcodes of supplies.


## Phase 12 notes

Built (D-179 to D-188, owner questions Q-38 to Q-43; link design in
[SECURITY.md](SECURITY.md), "Phase 12: report links and job links"):

- **Several properties, everywhere** (D-179): a property switcher at the
  top of every screen when there are two or more, with "All properties";
  Today, Things, rooms, warranties, recalls, the master inventory,
  supplies' shopping list (with "Group by property"), inspections, links
  and reports follow it, rows named by property in "All". The home facts,
  the binder (Phase 5's "prints the first" gap is closed), floor plans,
  the insurance inventory, the home questions, the starting plan, adding a
  thing and stickers ask "Which property?" instead of using the first.
  Reminders name the property after the room. "Add another property"
  (Settings or Properties) reuses the ten home questions for it. Roles stay
  household-wide; per-property access is D-187 / Q-39.
- **Units** (D-185): a property may list apartments with their own rooms;
  report links and inspections can be for one unit.
- **Portfolio** (only with two or more properties; also at the top of
  Today in "All"): per property a calm summary line, tasks to do and
  coming up, open reports, spend this year, warranties ending in 90 days,
  recalls; sort and "only those that need something". No red badges.
- **Costs per property** (D-183): every completion's costs count as
  maintenance, a repair or an improvement ("Counts as" after Done); Costs
  shows a year per property by category and contractor, and downloads it
  as a CSV (formula-safe cells; "not tax advice"; Schedule E is Q-38).
- **Tenant report links** (D-180 to D-182): a link and QR code per
  property or unit; the page on the household's own server shows
  emergency guidance first (gas, alarms, flooding, no heat, with 911 and
  the numbers the household chose), then where, what, how soon, up to four
  photos, name, contact and how to reach them. Encrypted in the browser;
  the household's devices fetch it after each sync, check it, keep it as
  text, re-encode the photos, and show it under Problem reports. "Make it
  a task" (owner, contractor, a message back); opening it says "Seen";
  status updates and messages go back encrypted; the tenant sees them by
  opening the link again. Stop, extend, expiry, quotas.
- **Contractor job links** (D-184): from a task, "Send this job to a
  contractor" shows only that task (place and steps if ticked, a note, up
  to four chosen photos, what it needs). Their notes, photos and "done"
  arrive as a job update; "Confirm it is done" records a completion
  "via Rivera Plumbing's link, confirmed by Ana".
- **Inspections** (D-186): move-in, move-out and routine checklists by
  room with condition, note and photos, sign-off by name and date, a PDF
  (typeset like the binder, with lines to sign by hand), and a move-out
  compared with its move-in side by side, worse lines marked.
- Storage schema 10, export version 11 (D-188); older files import.

Verified (2026-11-28): `cargo fmt --check`; clippy (workspace, all
targets; `housewright-web` and `housewright-binder-web` for wasm32);
`cargo test` for every workspace package, including
`crates/sync/tests/links.rs` (server security: ciphertext only on disk,
stopped and expired links, quotas, sizes, replies, other households, the
page's headers), `crates/api/tests/landlord.rs` (two properties, costs and
the CSV, a tenant report end to end over a real server, forged, moved and
damaged submissions, a job confirmed via the link, inspections, export
version 11) and `crates/crypto/tests/link_vectors.rs`; `cargo deny`
(advisories, licences, sources); svelte-check; vitest (with
`app/src/lib/link-crypto.test.ts`, the page's cryptography against Rust's
vectors); the web build and all 23 Playwright specs, including
`app/tests/landlord.spec.ts` (evidence in
[phase-12-evidence/](phase-12-evidence/)); the Android emulator
([phase-12-evidence/android/](phase-12-evidence/android/README.md)). The
bridge changed only where it builds a task (two new empty fields), so the
Home Assistant Python tests were not re-run.

Sizes: the web's main WebAssembly module is 13.52 MB (4.97 MB gzip) with
the link cryptography (P-256 and AES-GCM); it was not measured on main
before this phase. The tenant page is about 40 KB of plain files compiled
into the server.

Not built in Phase 12: per-property members and roles (D-187), costs and
tasks per unit (Q-43), proof-of-work on links, a tenant account or
anything a tenant can do besides report and read replies, push
notifications when a report arrives (it is fetched at each sync while the
app is open), SMS or e-mail to tenants, a printed QR poster layout, and
and an Android check of making a task and replying (the emulator check covered the switcher, the portfolio and receiving a report: [phase-12-evidence/android/](phase-12-evidence/android/README.md)).

## Phase 11 notes

Built (Owner D-195 to D-206, the build's D-207 to D-220, owner questions
Q-44 to Q-54; design and what the operator sees in
[SECURITY.md](SECURITY.md), "Phase 11: Housewright hosting"; what the
owner must create and decide, in order, in [GO-LIVE.md](GO-LIVE.md)):

- **Hosted mode** behind `--hosted` (`crates/server/src/hosted/`): e-mail
  magic-link accounts with a match number and a code (D-212); plans
  (`trial`, `active`, `past_due`, `read_only`, `deleted`, D-209) with
  quotas of 2 GB, 25 GB and 50 GB blocks; Paddle checkout, portal, cancel,
  resume, blocks and signed, replay-proof, idempotent webhooks; read-only
  enforcement; the 60-day deletion with two warning e-mails; account
  deletion; the operator-readable `accounts.db` apart from the encrypted
  space (D-213). A self-hosted server is unchanged.
- **Extras** (D-198, D-208, D-210, D-211, D-214, D-215): e-mail, web push
  (contentless by default) and text reminders, and AI label reading;
  disclosure screens written once in Rust and versioned; destinations
  confirmed with codes; titles only when ticked; caps with fallbacks and
  top-ups, never a surprise bill.
- **The tenant page release** (D-204, D-216): manifest, digest, optional
  Ed25519 signature; the app checks a hosted server's copy before every
  link and daily.
- **Download everything** (D-217): readable backup from the device, and
  the server's encrypted copy as a tar; `import-archive` and "The
  household moved to another server" carry a household to a self-hosted
  server.
- **App**: Settings, Sync offers hosting, your own server and this device
  only as equals; the hosting card (sign-in, trial, plan, storage, billing,
  cancel in one confirmation, download, delete); Extras; the AI option in
  label reading after the photo is shown; a calm, dismissible banner on
  Today only when something needs doing.
- **Deployment as files** (`deploy/hosted/`): cloud-init, systemd units
  with credentials, Caddy, nftables, restic to B2; restore drill tested in
  code (`a_backup_snapshot_restores_to_a_working_server`); the restic and
  B2 parts need the real bucket (GO-LIVE step 12).
- **Legal drafts**: `docs/legal/privacy-policy.md` and
  `terms-of-service.md`, marked "draft, needs legal review", with
  `{{SELLER_NAME}}` placeholders, served by the hosted server at
  `/legal/privacy` and `/legal/terms`.

Independent security review (2026-11-28,
[security-reviews/2026-11-28-phase11-review.md](security-reviews/2026-11-28-phase11-review.md)):
"ship after fixes"; every finding (H1, H2, M1 to M5, L1 to L6, N1 to N9)
fixed or documented with regression tests (D-221 to D-228; the review's
"Fixes" section). Notably: texts and AI label reading are paid-plan only,
US area codes only, service-wide daily ceilings, server-made checkouts,
the sign-in number typed rather than e-mailed, a strict CSP on the web
build, append-only backups.

Verified (2026-11-28): `cargo fmt --all --check`; `cargo clippy --workspace
--all-targets --locked -- -D warnings` and the WebAssembly clippy; `cargo
test` for every workspace package (run package by package for disk space),
including 13 hosted security tests in `crates/sync/tests/hosted.rs`, the
API test `crates/api/tests/hosting.rs` over a real socket, RFC 8291's web
push vector and the page release tests; `cargo deny check advisories
licenses sources`; `npm run wasm`, `npm run check`, vitest (91), the web
build, and the full Playwright suite (24, including the new
`app/tests/hosting.spec.ts` against a local hosted server with fake
providers). Screenshots in `docs/phase-11-evidence/`. Not done: anything live (no accounts, keys, domain or server);
the restic/B2 half of the restore drill; push delivery through a real
push service (the encryption is checked against RFC 8291's vector, the
browser side only with a stubbed subscription); iOS; an independent
review of the hosted design; the Android emulator (not run for this phase:
the hosting screens are the same Svelte code, and push is web-only).

## Phase 10 notes (iOS)

Built on branch `phase-10-ios` (2026-11-29), with no Mac and no paid Apple
account: everything runs on GitHub's macOS runner (Xcode 26.6, iOS 26.5
Simulator) in the `ios` CI job. Decisions D-233 to D-240, questions Q-56
to Q-61; what waits on the owner, and how to sign and ship from CI later,
is in [IOS-RELEASE.md](IOS-RELEASE.md).

- **Language** (D-233, Proposed): Swift only in
  `app/src-tauri/plugins/reminders/ios/` and the Simulator smoke test
  `app/src-tauri/ios-uitests/`; CLAUDE.md names the exception.
- **Reminders** (D-234): the plugin's Swift half mirrors the Kotlin one:
  the core's plan as `UNUserNotificationCenter` requests (the nearest 62
  of iOS's 64), Done in the background through a C bridge into the core
  (`app/src-tauri/src/ios.rs`), Reschedule opening the app, a test flag so
  a test Done records nothing, permission asked only from Settings, and a
  refill on every start, return, Done, clock or time zone change, plus a
  background refresh that also runs the recall check.
- **The project** (D-236): `gen/apple` as generated by `cargo tauri ios
  init` on the runner and committed; `Info.ios.plist` with the usage
  texts, the `housewright` scheme and background refresh; minimum iOS
  16.4; bundle id `app.housewright`; no signing.
- **Interface**: one shared change: `reminders.ts` picks the native
  service on iOS as on Android (`phonePlatform`, with a vitest), and the
  app refreshes when the plugin says a notification was answered while it
  was on screen.

Verified in the Simulator (run
[46245918652](https://github.com/holdTheDoorHoid/housewright/actions/runs/46245918652),
artifact `ios-screenshots`, with `smoke.txt` and the app's log; the
result bundle is `ios-smoke-xcresult`): an
unsigned debug build installs and launches (`00-first-launch.png`); first
run, ten skipped questions, the starting plan and Today
(`01`-`04`); Settings asks for notification permission only when "Allow
reminders" is tapped, and the system prompt appears (`05`, `06`); after
"Allow", Settings says how many reminders iOS holds ("4 reminders
planned" in this run, 8 in an earlier one at another time of day), read
back from iOS's pending notification requests, and the app's log agrees
("scheduled 4 of 4 planned reminders") (`07`); "Try a reminder now" schedules a test
reminder (`08`) which arrives as a banner after the app is sent home,
long-pressed it shows **Done** and **Reschedule**, and Done logs "test
reminder done ... nothing recorded" (`09`, `10`); a sticker link opens
the app from cold and from the background, and the thing's screen opens
(`11`-`13`; the test link's id is made up, so it says "not found"); the
binder is typeset on the device and opens in Quick Look (`14`, `15`); the
plan is refilled on each launch and return ("replaced ..."). The job takes
about 50 minutes with a warm cache. Also in the job: `swift test` for the plugin's rules (11 tests), the core and API Rust
tests on macOS, and clippy for `aarch64-apple-ios-sim` with `-D
warnings`. The Linux jobs (check, deny, web with the full Playwright
suite, Home Assistant) stay green.

Drafted but not verified: Done on a real reminder recording a completion
from the notification with the app closed (the Simulator test uses the
test reminder); Reschedule and tap routing; background refresh (iOS's
Simulator refuses it: "BGTaskSchedulerErrorDomain Code=1"); photos and the
camera (no camera in the Simulator); the share sheet for backups (Quick Look's own share button was not driven); opening
phone, mail and web links; sync and hosting sign-in against a server; the
app icon is still Tauri's placeholder, as on desktop (Android has its own
launcher icon). Blocked on the owner: the Apple Developer account as the
business, signing, APNs (not needed for reminders), TestFlight, the store
listing and privacy answers (drafted), and a real iPhone.

