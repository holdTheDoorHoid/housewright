# Decision log

This file is the source of truth for what Housewright is and why. When a decision
changes, add a new entry that supersedes the old one; do not edit history.

- **Owner** = decided by the project owner in the founding interview (2026-11-27).
- **Proposed** = proposed by the design agent, not yet confirmed by the owner.
  Proposed entries can be changed freely until confirmed.

## Product

**D-01 Purpose (Owner).** An open source app that reminds people of, and keeps
records of, home maintenance: recurring tasks, an inventory of the things in the
house with their manuals and warranties, who did what and when, and the
contractors who help. It should take someone who knows nothing about their house
and help them keep track, and scale up to landlords with several houses or large
households with several people.

**D-02 Name (Owner).** Housewright (an old word for a builder of houses). A
formal trademark search is still to do before any store listing (see Q-01).

**D-03 First user (Owner).** The first release is built for an *engaged
household*: people who already look after their house and want it organised
(inventory, manuals, logs, several family members sharing). Novice guidance and
landlord features are designed into the data model from day one but are polished
later.

**D-04 Platforms (Owner).** Android, iOS and a web page. Android and web ship
first; iOS follows once an Apple developer account and Mac build path are sorted.

**D-05 License (Owner).** AGPL-3.0 for all code. Anyone can use and self-host it;
anyone who runs a modified copy as a service must publish their changes. This
protects the paid hosted option from closed competitors.

**D-06 Region (Owner).** US first (US recall data, US climate zones, imperial
units by default, English), but units, languages, hemisphere and climate data are
designed in from the start so other countries are additions, not rewrites.

**D-07 Public repository (Owner).** Public on GitHub from day one.

## Architecture

**D-10 Stack (Owner).** A Rust core does the real work (data model, schedules,
storage, sync, encryption). The user interface is one Svelte web interface shared
by Android, iOS and desktop through Tauri 2, and by the web page through the same
core compiled to WebAssembly. The server is Rust.

**D-11 Local-first (Owner).** Every device holds a full copy and works offline.
The app works on a single device with no account and no server. Syncing is
optional: to a self-hosted server, or to the paid hosted server.

**D-12 Merge model (Owner).** Edits made offline on different devices merge
automatically when they reconnect. Completion records are append-only, so they
never conflict.

**D-13 Sync mechanism (Proposed).** An operation log: every change is a small
signed operation stamped with a hybrid logical clock. Ordinary fields merge as
"last writer wins" per field; completions, notes, photos and audit entries are
append-only sets; deletes are tombstones. The server only stores and relays
encrypted operations and never needs to understand them. Chosen over a full
CRDT document library (Automerge, Loro) because per-field last-writer-wins is
easy to explain to users, keeps SQLite as the real database, and encrypts
naturally one operation at a time. Revisit if rich collaborative text editing
becomes a need.

**D-14 Encryption (Owner).** Data on the hosted server is end-to-end encrypted:
the server stores only data it cannot read.

**D-15 Encryption design (Proposed).** Each household has a random household key.
Each member device has its own key pair; the household key is wrapped to each
member's public key. A printable recovery key is generated at setup and belongs in
the binder's sealed volume (D-41). Operations and files are encrypted with
XChaCha20-Poly1305. Losing every device *and* the recovery key means the data is
gone; the app must say so plainly at setup.

**D-16 Paid extras under encryption (Owner).** Everything stays encrypted. A paid
extra that needs to see data (email/SMS reminders, recall alerts, AI label reading)
is switched on per household, and the app shares only what that extra needs, for
example a task title and due date for email reminders, or the make/model list for
recall checks. The app shows exactly what is shared. Share links for contractors
and tenants carry their own key in the link, so the server still cannot read them.

**D-17 Storage (Proposed).** SQLite everywhere: native SQLite on Android, iOS and
desktop; SQLite compiled to WebAssembly with browser storage (OPFS) on the web.
Photos and documents are stored as encrypted files beside the database, referenced
by content hash.

**D-18 Reminders without a server (Proposed).** Reminders are scheduled as local
notifications on each device, so they work with no server at all. Server push is
an optional extra for the hosted tier.

## Features

**D-20 Schedules (Owner).** Tasks support all four schedule kinds:
- *fixed calendar* (every 3 months on the 1st; every October);
- *floating* (90 days after it was last done);
- *seasonal / climate-aware* ("before first frost", adjusted by zip code and
  hemisphere);
- *usage / sensor based* (after N hours of runtime or N loads, or on a sensor
  event; manual counter entry where there is no Home Assistant).
One-off tasks are also supported.

**D-21 Templates (Owner).** An open community library of maintenance templates:
generic ("washing machine") and make/model specific ("LG WM4000HWA"), as plain
text files anyone can propose by pull request, reviewed before merging. Apps ship
a copy and update it. The generic starting set is written from public guidance.
No scraped manufacturer content; manuals are linked or attached by the user, never
redistributed.

**D-22 Custom fields (Owner).** Templates define fields for items (filter size,
capacity) and for completing a task (pressure reading, parts used, pass/fail).
Users can add their own fields to any template or a single item. Field types:
text, number with unit, date, yes/no, choice, photo.

**D-23 Roles (Owner).** Owner/admin; household member; limited (sees only tasks
assigned to them); and contractor/tenant links (no app needed: view one task or
report a problem).

**D-24 Onboarding (Owner).** A short core questionnaire (about 10 questions: home
type, age, heating, water, climate/zip, who lives there) gives a starter plan in
about 3 minutes. Optional room-by-room walks follow over the next weeks,
photographing labels as you go.

**D-25 Floor plans (Owner).** Full measured floor plans: walls with real
dimensions, angles, windows and doors, area calculations, several floors, item
pins, export to PDF. Built in stages: rooms and pins first, then measurements
(see ROADMAP). Phone scanning (LiDAR) is a later stretch goal.

**D-26 Home Assistant (Owner).** All four:
1. tasks appear in Home Assistant (to-do and calendar entities, due/overdue sensors);
2. Home Assistant data triggers tasks (runtime hours, leak sensors, low batteries);
3. import devices (make, model, room) from Home Assistant;
4. the sync server can be installed as a Home Assistant add-on.

**D-27 Record-keeping (Owner).** Costs and spending per task, item and house;
warranty-expiry and product-recall alerts (US CPSC data); an insurance inventory
export (PDF/spreadsheet with photos, serials, values, receipts); a home facts
sheet (filter sizes, paint colours, bulbs, shutoffs, breakers, codes).

**D-28 Contractors (Owner).** Contacts and trades; job history and costs linked
to items and rooms; licence and insurance expiry tracking; a private rating
that is never shared.

**D-29 Label scanning (Owner).** Photograph an appliance sticker and the app reads
brand, model and serial on the device (free, private, offline) and matches a
template. On the paid tier, an opt-in AI reads messy labels and drafts a
maintenance plan from the manual for the user to review.

**D-30 QR labels (Owner).** Printable QR sticker sheets for appliances. Scanning
opens the item's manual and history and logs a task in one tap. Each sticker also
shows a short human-readable code that matches the binder page. NFC tags later.

**D-31 Paid tier (Owner).** Every app feature is free, including self-hosted sync.
Paying buys hosted sync, backups and storage, plus server-run extras (email/SMS
reminders, recall alerts, AI label reading) under D-16. Pricing is per household,
not per property or per seat (see Q-03).

**D-32 Research data (Owner).** Opt-in, anonymous, off by default: counts and
timings only ("reminder sent; task done 4 days later"), never item names,
addresses or photos. Results are published. Its purpose is to find better reminder
defaults, which the research says nobody knows (see DESIGN-PRINCIPLES P12).

## The house binder

**D-40 House binder (Owner).** The app produces a printable house manual to keep
in a binder in the house. Its purpose is to preserve knowledge if someone dies
suddenly, the house changes hands, or the person who knew is not there. It must
stand on its own without the app.

**D-41 Two volumes (Owner).** The main binder holds everything about running the
house and is safe to leave on a shelf. A separate *sealed volume* holds codes,
account details, the recovery key (D-15) and where valuables are kept; it is
printed separately for a safe, sealed envelope or an estate lawyer, and the main
binder has a page saying where it is. Every field is marked normal or sensitive,
and the app files it into the right volume.

**D-42 Binder editions (Owner).** All four:
- an *emergency first page*: water, gas and electric shutoffs with plan snippets
  and photos, breaker map, who to call;
- a *sale/handover edition* for a buyer or new tenant: systems, ages, service
  history, manuals, transferable warranties, with personal items left out;
- a *succession/estate edition* for someone inheriting the house: contractors,
  what's due next, accounts and utilities to transfer, quirks only you know;
- *stays current*: pages carry a printed-on date; the app tracks what changed
  since the last print and asks you to reprint just the changed pages.

*Owner, 2026-12-05: the main volume opens with a cover, and the emergency page is page 2. The cover points to it ("In an emergency, turn to the next page").*

**D-43 Binder rendering (Proposed; detailed by D-80).** Generate the binder with Typst, a Rust
typesetting engine (Apache-2.0) embedded in the core, so it renders identically
and offline on every platform. Loose-leaf layout: each section starts on its own
page, and pages are numbered by section (e.g. "Water 3") so single sections can be
reprinted.

## Phase 1 core (proposed by the Phase 1 build, 2026-11-27)

**D-50 Date and time library (Proposed).** The core uses `jiff` for dates, time
zones and date arithmetic. All schedule arithmetic is on calendar dates in the
property's time zone, never on instants, so clock changes cannot move a due date.
Month arithmetic clamps (Jan 31 + 1 month = Feb 28 or 29), and repeating dates
are always counted from the anchor so they do not drift to the 28th.

**D-51 Storage layout (Proposed).** One SQLite table per kind of thing, each row
holding the entity as a JSON object, plus a table of every operation and a table
recording which operation last set each field. The tables are rebuilt purely from
operations, so local edits and synced edits go through the same code. Typed
columns and indexes can be added later by migration if queries need them.

**D-52 Merge details (Proposed).** Refines D-13. "Last writer" is decided by the
hybrid logical clock, then the author's member id, then the operation id (the
same member on two devices can, rarely, produce the same clock). A delete is
final: a later edit does not bring a deleted thing back. Completions and snoozes
cannot be deleted at all; a completion logged by mistake is cancelled by a later
"void" record, so the history is never rewritten. Snoozes are stored as
append-only records rather than a counter, so two people snoozing on two phones
both count. The author of an operation is the member; devices get their own
identity with encryption in Phase 6.

**D-53 Due windows (Proposed).** Every due date is a window: from *earliest* (the
task shows as "due soon" and doing it counts) through *due* to *overdue after*.
By default the lead and grace are each a sixth of the interval, capped at 14 days
of lead and 30 days of grace (monthly: 5 and 5 days; yearly: 14 and 30). A task
can override this. For a fixed-calendar task, doing it on or after a window's
earliest day satisfies that occurrence and any missed earlier ones; missed
occurrences are shown as one overdue task, never a pile. A task created while an
occurrence's window is still open owes that occurrence.

**D-54 States and first due dates (Proposed).** Adds a *completed* state for a
one-off task that has been done. A floating or usage task never done counts from
the item's install (or purchase) date when known; otherwise it is due when it is
added, because nobody knows when it was last done. A usage task is "due soon" at
90% of its threshold and cannot be "due" until the meter actually reaches it.
After three snoozes since the last completion the task is flagged for review
(P7). Snoozing to a date before the current due date changes nothing but still
counts.

**D-55 Seasons (Proposed).** Seasons are meteorological (whole months: spring is
March to May in the north, September to November in the south). A seasonal task
is due from the start of its season and overdue after the end, and is "due soon"
two weeks before. "Before first frost" is the six weeks before the property's
average first-frost date; "after last frost" the six weeks after the last-frost
date. Without frost dates: September-October and April-May in the north, shifted
six months in the south. Frost dates are stored as days of a non-leap year, so
the same day number is the same calendar date every year.

**D-56 Template rules (Proposed).** Template files are TOML, one per file, named
by id, format version 1 (see `templates/README.md`). Every task has 3 to 7 steps,
a one-line why (at most 200 characters) and the kind of source; no URLs or
statistics. Tasks may apply only when an item field has a value (gas vs electric).
Tasks created from a template start switched off as suggestions; "start small"
switches on the top five (P3). A copy of the template is stored in the household
so the data stands alone.

**D-57 Export format (Proposed).** A full export holds both the current state
(readable) and the complete operation log (so history and the audit trail
survive). Import needs an empty database and checks that the log reproduces the
state; a file with state only imports as new history. See `docs/FILE-FORMAT.md`.

**D-58 Audit wording (Proposed).** The audit view says who did what and when
("Alex marked 'Test the smoke alarm' done on 2026-11-27") and names the fields
changed, but never shows values, so sensitive values (D-41) cannot leak through it.

## Phase 2 app shell (proposed by the Phase 2 build, 2026-11-27)

**D-59 Reminder times and the reminder plan (Proposed).** Each member can set
quiet hours and a preferred maintenance window (days of the week and a start
and end time). They are stored on the member record, so they sync and merge
like any other field. The core plans reminders with a pure function: one
reminder on the day a task becomes due, at most one follow-up (half the grace
period later, between two and seven days), and one reminder on the date a
snoozed task was moved to. A reminder goes at the start of the person's
maintenance window (on the first allowed day on or after the date), otherwise
at 9:00, and never inside quiet hours (it moves to when they end). The plan
lists only future reminders, so it can be recomputed after any change without
repeating one that has already fired. It looks 60 days ahead and holds at most
64 reminders. Reminders go only to the task's owner (P8), on their own devices.
The weekly digest (P5) is not built yet.

**D-60 When someone has lapsed (Proposed).** The welcome-back view (P10)
appears when this device has not been used for 21 days or more and something
is overdue. "Last used" is a local setting on the device, not synced data.
Showing the full list, or marking anything done, counts as being back.

**D-61 SQLite on the web (Proposed).** Refines D-17. The web build compiles
the same Rust core to `wasm32-unknown-unknown`. rusqlite uses the
`sqlite-wasm-rs` SQLite build on that target, and the database lives in the
browser's private file system (OPFS) through the `opfs-sahpool` storage layer
from `sqlite-wasm-vfs`. That layer needs synchronous file handles, which
browsers only give to dedicated workers, so the core runs in a Web Worker and
the page sends it messages. The storage layer holds the files exclusively, so a
Web Lock lets only one tab own the database. A second tab gets a plain "already
open in another tab" message instead of an error. If OPFS is missing, the app
falls back to an in-memory database and says plainly that nothing will be
kept. We chose this over the official SQLite WebAssembly JavaScript package
because it keeps a single Rust core and no second SQLite binding. The cost is
a WebAssembly file of about 5 MB (1.5 MB compressed), most of it SQLite and the
time-zone database.

**D-62 Reminders on Android (Proposed).** Reminders use a small custom Tauri
mobile plugin (`app/src-tauri/plugins/reminders`), not
`tauri-plugin-notification`. Its source code was not checked, but that plugin
sends notification button taps to JavaScript listeners. Recording "Done" that
way needs the app's WebView running, and P1 needs Done to work from the
notification when the app is closed. The plugin's Android code is in Kotlin
because Tauri mobile plugins and Android broadcast receivers need it; this is
the only Kotlin in the project, and it makes no decisions of its own. It asks
the Rust core for the reminder plan and records Done through JNI calls into
the same command surface the interface uses (D-63), so every rule lives in
Rust.
- Alarms are inexact (`setAndAllowWhileIdle`), so the app needs no
  exact-alarm permission. Android may deliver a reminder a few minutes late in
  Doze, which is fine for home maintenance.
- Notifications carry Done and Reschedule buttons. Done records the
  completion in the background without opening the app. Reschedule opens the
  app at the reschedule choices, because P6 and P7 want a choice of moment,
  not a fixed delay.
- After a reboot, an app update, or a time or time zone change, a boot
  receiver plans everything again.
- Android 13 and later ask for notification permission. The app asks from
  Settings rather than at first launch.
- Limit: if someone force-stops the app in Android settings, Android cancels
  its alarms and blocks its receivers until the app is opened again. No app
  can work around this, so the app explains it in Settings.
- "Done + photo" waits for attachments (Phase 4).

**D-63 One command surface for every front end (Proposed).** The new crate
`housewright-api` exposes the core as named commands that take JSON in and
give JSON out ("today", "complete", "snooze" and so on). The Tauri `api`
command, the WebAssembly worker and the Android JNI bridge all call it, so the
web page, the app and a notification button run identical code. The bundled
templates are built into it at compile time. Its TypeScript mirror is
`app/src/lib/api/types.ts`; tests on both sides check that the command lists
match. The Tauri crate (`app/src-tauri`) is kept outside the Cargo workspace,
so `cargo test --workspace` does not need Tauri's desktop system libraries.
Each process holds exactly one open `Store` per database file, so a background
receiver and the open app never have competing clocks.

## Phase 3 onboarding (proposed by the Phase 3 build, 2026-11-27)

**D-64 Climate from a ZIP code, offline (Proposed).** Refines D-06 and D-55.
The app ships a table of every US ZIP Code Tabulation Area (33,144) with the
average first autumn frost, the average last spring frost, whether a hard
freeze is normal, and the hemisphere. The values come from NOAA's 1991-2020
climate normals (the dates by which a 32 °F night has happened in half of
years; a 28 °F night for "hard freeze"), each ZIP taking its nearest
temperature station, located by the Census Bureau's 2020 ZCTA centroids.
Both sources are US government works in the public domain. USDA hardiness
and PRISM data were not used because their redistribution terms were not
clear. The table is 199 KB (95 KB compressed), is built by a deterministic
Rust tool (`tools/climate-build`), and is documented in
[DATA-SOURCES.md](DATA-SOURCES.md). The lookup runs on the device; the ZIP
code is never sent anywhere. A ZIP that is not a ZCTA takes the nearest one
with the same first three digits and is marked approximate. `Climate` gains
`hard_freeze`; where hard freezes are not normal (Phoenix, Miami), frost jobs
such as winterising outdoor taps are not suggested. Known limit: the nearest
station ignores elevation.

**D-65 The home profile (Proposed).** The answers to the home questions are
a `Profile` entity, one per property, whose id is the property's id, stored
and merged through the operation log like any other entity (each answer is
its own last-writer-wins field). A missing answer means "Not sure" and
creates nothing; on the checklist, an unticked box also means "not sure", so
a just-in-time question can come back to it. Only counts are kept about the
people at home. The ZIP code carries a sensitivity flag, set to normal. The
answers create things from templates (in a room where it is obvious:
kitchen, laundry, basement, bathroom, living room), with every task switched
off. Answering again ("Redo the home questions" in Settings) only adds:
things already recorded (by template) are never changed or removed, and
nothing is switched on or off. The brief's "electric/heat pump" heating
answer is split into "heat pump" and "electric baseboard", because only one
of them needs servicing. Database schema 2 adds the `profile` and
`suggestion_answer` tables; export format version 2 adds the two kinds, and
version 1 files import unchanged.

**D-66 The starting plan (Proposed).** Refines D-56 and P3. After the first
answers, four tasks are switched on, or five when children or older adults
live there (the extra place goes to the next safety task). The chooser
(`priority::starting_plan`) ranks by priority class (life safety first);
within a class, the smoke and CO alarm tests first, then things where water,
fire or gas do the damage, then the outside of the house; then routine tasks
(yearly or more often) before once-a-decade replacements; then urgency, due
date and the more frequent task. It picks at most one task per thing until
every thing has had a turn, and keeps one place for the most important
property-loss task (the human factors review's "then the riskiest water
item") when safety tasks would fill them all. A floating task that has never
been done is "due" only because nobody knows when it was last done (D-54),
so for this choice it ranks as scheduled. For a typical gas-heated house with
a sump pump the plan is: test the CO alarm, test the smoke alarm, book the
furnace service, test the sump pump. The older `start_small` (Add a thing)
is unchanged.

**D-67 One suggestion a week (Proposed).** Just-in-time growth (P3) is a
pure function (`suggest::propose`). It proposes at most one thing: nothing
if any suggestion was answered in the last seven days. Order: a missing
smoke alarm, then a missing CO alarm where something burns fuel; then
whatever the season makes relevant (a seasonal task or question whose window
opens within 30 days or is open), with direct questions and suggested tasks
before re-asking checklist items answered "Not sure"; then everything else;
within each, by priority class, questions about new things before more
tasks for things already covered. Answers are append-only records: "Add"
adds the thing and switches on its most relevant task (the seasonal one the
question was about) or switches the task on; "Not for us" is permanent,
and a later "Later" cannot undo it; "Later" hides that suggestion for four
weeks and uses up the week. The card sits on Today with Add, Not for us
and Later.

**D-68 Template library and categories (Proposed).** Refines D-56. The
bundled library grows to 45 generic templates. Categories are a fixed list
with labels the interface shows: safety, heating and cooling, plumbing and
water, appliances, electrical and power, outside the house, roof, attic and
structure, yard, garden and pool. A quality test checks every task: 3 to 7
steps of real length, a one-sentence why, a source, an interval between a
week and ten years, minutes, no URLs and no percentages. A job that is risky
for someone who is not a professional (gas appliances, panel internals,
roofs, chimneys, garage door springs, septic pumping) is a reminder to book:
its title starts "Book" and its first step says whom to hire. Intervals that
are our judgement rather than a named guideline are listed in
`templates/README.md` for review.

**D-69 The questionnaire screens (Proposed).** Your name and the home's name
come first, on a screen that says "about 10 questions, about 3 minutes, every
question can be skipped". Then one question per screen with "Question 3 of
10", a progress bar, Back, Not sure and Next; a single-choice question moves
on when you tap an answer. Order, highest value first: kind of home; smoke
and CO alarms; heating; water heater; ZIP code; water and sewer; the
checklist; cooling; when built; who lives here. The main tabs are hidden
while answering. It ends on "Your starting plan", which shows each switched-on
task with its why, its source and when it is due, the line "Your home, so
far: N things recorded", the frost dates used, and a link to "See everything
we suggested" (never the landing page).

**D-70 Batched writes (Proposed).** Refines D-51. `Store::batch` runs a
group of changes in one SQLite transaction: all are written or none. Every
change is still its own operation with its own clock stamp, so merging is
unchanged. Onboarding (twenty-odd things and their tasks, several hundred
operations), answering a suggestion and adding a thing use it. Without it,
the first onboarding took about 20 seconds in the browser on a loaded
machine, because OPFS makes each separate transaction slow.

## Phase 4 records (proposed by the Phase 4 build, 2026-11-27)

**D-71 Attachment storage (Proposed).** Refines D-17. A photo or document is
stored once, as a *blob* named by the SHA-256 of its bytes, beside the
database: one file per blob in a `blobs/` folder next to the database on
Android and desktop; on the web, a second SQLite file
(`housewright.db-blobs`) in the same browser storage (OPFS) as the database,
because the web's storage layer already gives synchronous SQLite files and
nothing else. An `Attachment` record in the operation log names the hash,
the kind (manual, receipt, warranty, photo, other), what it is about (a
thing, a completion, a fact, later a contractor), who added it and when.
The same file added twice is stored once. Deleting an attachment is a
tombstone in the log; then every blob no live attachment uses is removed
(garbage collection), so a blob shared by two attachments survives until
both are gone. All storage goes through one `BlobStore` trait, so Phase 6
can wrap it in encryption (D-15) without changing callers. Blobs are not
operations; syncing them is Phase 6's job.

**D-72 Photos are made smaller on the device; documents are not (Proposed).**
A photo (JPEG, PNG or WebP) is turned upright (EXIF orientation), shrunk so
its long edge is at most 1600 pixels, and saved as JPEG at quality 80, with
a 320-pixel thumbnail at quality 70. A 12-megapixel phone photo becomes
about 300 KB. Re-encoding drops the camera's metadata, including any GPS
location, which is a privacy gain. This runs in Rust (`housewright-media`,
the `image` crate) so Android and the web do exactly the same. Photos over
50 megapixels are refused rather than risk running out of memory. A PDF is
kept byte for byte, up to 25 MB (a scanned manual is usually 5 to 15 MB).
Other file types are refused with a plain message.

**D-73 The full backup (Proposed).** Refines D-57. Besides the plain JSON
export (unchanged, still importable, and now carrying attachment metadata),
Settings makes a *full backup*: one ZIP file holding
`housewright-export.json`, `README.txt`, and `blobs/<sha256>` for every file
a live attachment uses. Restoring needs an empty database, like an import;
every blob is checked against its name before anything is written, so a
damaged backup is refused whole. The same "restore" accepts either a ZIP or
a JSON export. Database schema 3 adds the `completion_detail` and
`template_fields` tables; export format version 3 adds those kinds, and
version 1 and 2 files import unchanged (tested with fixtures written by
the Phase 2 and Phase 3 code).

**D-74 Label reading on the device: ocrs (Proposed).** Implements D-29's
free tier. Text is read with `ocrs` (MIT/Apache-2.0) on the `rten` runtime
(MIT/Apache-2.0), both pure Rust, with the ocrs project's two pre-trained
models (12.2 MB, CC BY-SA 4.0 inherited from Google's HierText dataset;
attribution in `models/ocr/README.md` and Settings, About). The models are
committed to the repository (the ocrs project says its download URLs may
not last and apps should bundle their own copy) and are never fetched from
anywhere at run time:
- Android compiles them into the app (`include_bytes!`, Cargo feature `ocr`,
  on by default).
- The web build serves them beside the app, from the app's own origin, and
  the worker loads them the first time a label is read, so people who never
  read a label never download 12 MB. This is the same server the app itself
  came from, not a third party, and nothing about the photo leaves the
  browser. Offline use of label reading on the web needs the page to have
  read one label while online (or a future offline cache).
A plain, tested heuristic picks candidates from the lines read: values after
MODEL, MODEL NO, M/N, MOD, SERIAL, SER NO, S/N, SN (same line, or the next
line), at least one digit, 3 to 30 characters; a brand from a list of about
50 appliance makers (whole words only, so "GE" is not found in "GENERATOR");
and a matching bundled template from words such as WATER HEATER or FURNACE.
The person always sees every line read and the candidates, corrects them
(OCR confuses 0 and O), and nothing is saved until they choose "Use these".
On a synthetic plate it takes about 3 seconds natively; see the Phase 4
notes for the web and Android timings and the size cost.

**D-75 QR stickers (Proposed).** Implements D-30. Each thing has a short
code, `HW-` and five Crockford base-32 characters (no I, L, O or U; typing
O for 0 is forgiven), derived from a hash of its id, so every device
computes the same code with nothing stored or synced. Two things in one
home sharing a code is very unlikely (25 bits); if it happens, typing the
code offers both. A sticker's QR code holds `housewright://item/<id>`. On
Android the app registers that scheme, so the phone's own camera app opens
the thing, which shows its most pressing task with a one-tap Done (P1, P4).
On any platform "Scan a sticker" reads the QR code from a photo with
`rqrr` (pure Rust), and the code can be typed. The sticker sheet is a PDF
(written with `pdf-writer`), because the Android WebView cannot print a page
and a PDF prints the same everywhere. The grid is fully configurable; three
presets are offered (US Letter 3 x 10 at 2⅝ x 1 in, US Letter 4 x 6 squares
of 1½ in centred, A4 3 x 8 at 70 x 37 mm) and described by their sizes, not
by any label maker's product name, with advice to test on plain paper
first. We have not checked them against a manufacturer's template.

**D-76 Costs (Proposed).** Implements D-27's spending. After Done (never
before, P1), a completion can get *details*: costs split into parts, labour,
contractor and other, and the task's completion fields. Details are a new
append-only record (`completion_detail`) because completions are never
edited (D-12, D-52); a later detail's costs replace an earlier one's, so a
typo is corrected by saving again. A voided completion's costs no longer
count. Costs are kept in minor units in the household's currency (default
USD, D-06; Settings offers USD, CAD, EUR, GBP, AUD and NZD, all two-decimal
currencies). The Costs view is a plain table: by calendar year (in the
home's time zone), by thing, and by home when there are several. Amounts in
another currency are left out of the totals and counted, not converted.

**D-77 Custom fields and conditional tasks (Proposed).** Implements D-22's
editing. A thing's fields are its template's, then the household's own
additions to that template, then fields added to that one thing. The
household's additions are a separate `template_fields` entity, because the
stored template copy is replaced whenever a thing is added from the bundled
library. Keys come from labels ("Gate code" becomes `gate_code`). A new
field's sensitivity comes from its name unless chosen (codes, passwords,
PINs, combinations, accounts, policies, safes, Wi-Fi: sensitive). After a
thing's fields change, its template's conditional tasks are compared again:
a task that now applies (the boiler's fuel is now known to be gas) is added
switched off and *offered* on the screen; a switched-on task whose
condition no longer holds is listed with a "Switch off" button. Nothing is
switched on or off by itself. Completion fields (pressure, pass/fail) are
offered after Done with the note, photo and cost.

**D-78 The home facts sheet (Proposed).** Implements D-27's facts sheet.
One sheet per home, in fixed groups: Shutoffs and safety; Sizes and
supplies; Finishes; Access; Utilities and accounts; Other. Access and
Utilities facts are sensitive by default, and so is any fact whose name
says code, password, PIN, combination, account, policy, safe or Wi-Fi.
A sensitive value is not sent to the screen at all until someone taps
"reveal", and only the household's owner may reveal it (D-23,
`Role::can_see_sensitive`). The same applies to sensitive fields on a
thing. Values never appear in History (D-58) or in a reminder. The sheet
asks one question at a time from a short list chosen from the home
profile (water main, electrical panel, gas shutoff if something burns gas,
well switch, septic lid, filter size if there is ducted heating or
cooling, smoke alarm battery, Wi-Fi, electricity account); an answered
question is not asked again. A fact can carry photos (the panel, the
shutoff). The binder (Phase 5) prints normal facts in the main volume and
sensitive ones in the sealed volume.

**D-79 Opening and sharing files on Android (Proposed).** The Android
WebView cannot show a PDF or download a file. The core writes the file to
the app's cache folder and the reminders plugin hands it to the phone's own
viewer (`ACTION_VIEW`) or share sheet (`ACTION_SEND`) through the existing
FileProvider. The same plugin notices `housewright://item/...` links. The
plugin's name now undersells it; renaming it is left for a quiet moment.
Photos are taken or picked through the WebView's ordinary file input (on
Android 15 this opens the system photo picker, which gives the app only the
photo chosen). File bytes cross the Tauri bridge as base64 text, because
Android's WebView cannot hand a raw request body to the app; this costs a
third more bytes in memory for the moment of the transfer. On the web the
worker passes bytes directly, and files open in a new tab or download.

## Phase 5 house binder (proposed by the Phase 5 build, 2026-11-28)

**D-80 Binder rendering: Typst, embedded, a closed world (Proposed).**
Confirms and details D-43 after measuring the alternative. The binder is
typeset by Typst 0.15 (`typst`, `typst-layout`, `typst-pdf`, Apache-2.0)
inside the new `housewright-binder` crate, on Android, the web
(WebAssembly) and the desktop alike. Extending the sticker sheet's
`pdf-writer` code was the other option; it would have meant writing our own
line breaking, tables that split across pages, image placement and per-page
footers, which Typst already does well. Typst sees a closed "world": one
source file, the photos we hand it by name, and two fonts compiled in
(Lato Regular and Bold, SIL Open Font License 1.1, in
`crates/binder/fonts/`). It has no file system, no network and no packages,
so `#import`, `#read` and `#include` fail. The Typst source is generated
from a document model; **user text is only ever written as a Typst string
literal** (only `\` and `"` are special inside one, and both are escaped)
and shown by fixed functions, so `#set`, `$`, `*`, `_`, `` ` `` and `\`
print as themselves (tested with hostile strings through the whole
renderer). **On the web, Typst is a separate WebAssembly module, loaded
only when someone prints.** Measured 2026-11-28: with Typst inside the main
module the web app's WebAssembly grew from 8.56 MB (3.23 MB gzipped) to
38.3 MB (14.2 MB gzipped), more than four times its size, for a feature
used once or twice a year. So the main module builds the binder and makes
a *bundle* (the Typst source, the photos, and a receipt of section
fingerprints, as one ZIP); `web-binder/` (Typst only) is fetched from the
app's own origin the first time someone prints, turns the bundle into a
PDF, and the receipt is then recorded as the print. Rendering is identical
on every platform, and the web still works offline once that module has
been fetched once (like label reading's models, D-74). Android and the
desktop typeset in-process. With the split, the main module is 9.41 MB
(3.46 MB gzipped, +0.24 MB gzipped for the binder's own code) and the
binder module, fetched on first print only, is 30.9 MB (11.6 MB gzipped).
Android's native library carries Typst directly (see the Phase 5 notes for
its size). Typst's crates are
compiled optimised in debug builds too (`[profile.dev.package]`), because
unoptimised a 30-page binder takes tens of seconds.

**D-81 The emergency page (Proposed).** Implements D-42's first edition.
One page, large type, page 1 of every main volume and printable alone:
shutoffs (the water main, gas and electrical panel facts first, then any
other fact in "Shutoffs and safety" and anything about breakers, with up to
three of their photos), who to call (911 "or your local emergency number",
contractors marked *for emergencies*, and non-sensitive facts in
"Utilities and accounts" such as the gas company's emergency line), and
four short action boxes: gas smell, carbon monoxide alarm, water leak, no
power. The wording is our own, generic and widely published (leave first,
call from outside, do not operate switches; turn off the water main;
never run a generator indoors), with the household's own locations filled
in; no statistics. If a household has recorded a lot, very long entries are
cut with an ellipsis and the type shrinks in steps until it fits: it is
always one page (tested on Letter and A4 with a crowded household).
Contractors gain an `emergency` flag for this, and the binder screen gains
a small "Who to call" editor (name, what they do, phone, email, notes,
private notes, emergency). The private rating is not edited there and is
never printed (D-28): it is dropped when the binder's data is gathered.

*Owner, 2026-12-05: the main volume opens with a cover, and the emergency page is page 2. The cover points to it ("In an emergency, turn to the next page").*

**D-82 Change tracking: binder prints (Proposed).** Implements D-42's
"stays current". Each section has a fingerprint: a hash of exactly what it
prints (never of the printed-on date). Generating a binder PDF records a
`binder_print` record (append-only, synced like any other): edition,
volume, who, when, the printed-on date, and the fingerprint of each section
in it. A section has changed when its fingerprint differs from the one in
the latest print that included it, or it was never printed. Editions are
tracked separately. The screen says "3 sections have changed since you
printed on Nov 2" and offers "Print the 3 changed sections", which makes a
PDF of only those (main and sealed separately). Making the PDF counts as
printing it: the app cannot know whether the paper came out, and asking
every time would be a chore. Storage schema 4 adds the table; export
version 4 adds the kind.

**D-83 How the main volume is kept free of sensitive values (Proposed).**
Implements D-41. The main volume's builders take a `Public` value, and the
only way to make one is `Public::of`, which removes every sensitive value
first: sensitive facts; whole things marked sensitive (a safe), with their
tasks, history and notes; sensitive serials, locations, warranty references
and custom values (sensitive by value or by field); sensitive notes,
attachments and contractor notes or licence numbers; a sensitive address.
The main volume says only how many were left out and which sealed section
holds them. As a last check, before a main volume is typeset, every
sensitive value of six characters or more with a digit, or twelve
characters or more, is looked for in its text; if one is found nothing is
printed. Tests build every edition from a household full of sensitive
values and check the document model, the laid-out pages and the PDF text
(`pdftotext`) of every main volume. The sealed volume holds: a cover
("SEALED — keep in a safe place"), the recovery key page (a placeholder,
"Recovery key: set up when you turn on sync", until Phase 6), codes and
access, accounts and utilities, and valuables and private details.

**D-84 What the editions hold (Proposed).** Implements D-42.
*Household binder*: emergency page, about this binder (with where the
sealed volume is kept, from a fact the owner fills in, or a line to write
on), the house (profile answers, rooms, quirks), home facts, one section
per kind of thing (safety, water, heating, electrical, appliances,
structure, outside, yard, other: make, model, serial, ages, warranty, last
serviced, next due, sticker code, fields, a photo, quirks, documents, and
each switched-on task with how often, last done, next due, who looks after
it, why with its source, and the steps), the next 12 months (monthly jobs
listed once, then month by month), maintenance history (60 most recent),
manuals and documents, who to call. *Handover*: the same without the
sealed volume, the sealed-volume page or who looks after each task;
household members become "Previous owner" (a contractor who did the work
is still named), contractor notes are left out, warranties say whether
they transfer, costs are off unless asked for, notes about things are on
but can be switched off. *Succession*: the household binder plus
"Accounts and utilities to transfer", a tick list of non-sensitive
utilities that says how many more are in the sealed volume's "Accounts to
transfer" section, itself a tick list. Only the owner may print a sealed
volume (D-23); members may print main volumes; limited members neither.

**D-85 Photos in print (Proposed).** Photos are shrunk again for print, to
900 pixels on the long edge at JPEG quality 78 (about 3 inches at
300 dpi, as large as the layout prints one): one photo per thing, up to
six per facts group, three on the emergency page.

**D-86 Quirks only you know (Proposed).** Free-text notes about the house,
a room or a thing are the existing append-only `note` record, about a
`property`, `room` or `item`. Removing one is a tombstone; changing one is
remove and add. A note's sensitivity comes from its words like a fact's
label (a spare key's hiding place is sensitive) unless the person ticks
"Private". Quirks are added on a thing's page and, for the whole house, on
the binder screen; rooms have no screen of their own yet (the API and the
binder support them).

**D-87 The yearly reprint reminder (Proposed).** After the first print a
task "Reprint the house binder" (every year, low priority, 15 minutes) is
created *switched off*. The binder screen offers it once, calmly
("Want a reminder every year or two?", with "Remind me once a year" and
"Every two years"; D-370), and as a switched-off task it can also
come up as the weekly suggestion. It is never switched on by itself (P3,
P5, P10). Choosing two years makes it an ordinary every-2-years task,
first due two years from that day.

**D-88 Paper size (Proposed).** US Letter by default (D-06), A4 on request;
the choice is a setting on the device, not synced. The emergency page
fits on either.

## Phase 6 sync and encryption (proposed by the Phase 6 build, 2026-11-28)

**D-89 Cryptographic building blocks (Proposed).** Refines D-15. Only
mainstream audited-family crates: Ed25519 (`ed25519-dalek`), RFC 9180 HPKE
with X25519, HKDF-SHA256 and ChaCha20-Poly1305 (`hpke`), XChaCha20-Poly1305
(`chacha20poly1305`), HKDF and HMAC over SHA-256. Each device has its own
Ed25519 and X25519 keys; the household has a chain of random 256-bit keys,
one per epoch; operations and files are encrypted with XChaCha20-Poly1305
under purpose keys derived with HKDF, random 192-bit nonces, and associated
data binding household, epoch, device and sequence number; every batch is
signed by its device. Refinement with reason: the household key is wrapped
to each device with standard HPKE (which uses ChaCha20-Poly1305 with derived
nonces) instead of our own X25519+HKDF+XChaCha composition, so a reviewer
checks a standard with test vectors. Exact layouts: SECURITY.md.

**D-90 Device-signed requests, no sessions (Proposed).** Every request is
signed by the device over method, path, time, a random nonce and the body's
hash; the server accepts a five-minute window and remembers nonces (in
SQLite, so a restart does not reopen it). Chosen over challenge-response
session tokens: nothing secret is issued or stored by the server, nothing
leaks from logs or proxies, each request is bound to its body, and restarts
lose nothing. No accounts, e-mail or passwords anywhere.

**D-91 The recovery key (Proposed).** Refines D-15. 160 random bits written
as nine groups of four Base32 characters (32 + a 4-character checksum); no
word list, so no licence question. It derives a recovery identity that sits
in the roster with owner powers (envelopes are wrapped to it; it can add a
fresh device) and an anchor key that seals the genesis roster hash on the
server. Shown once at setup with the warning that losing every device and
the key loses the data; never stored on any device or the server. It is
printed on the sealed volume's recovery page only by the print made while
it is on screen; later prints say it was printed at setup, and the page's
change fingerprint ignores the key, so nobody is nudged to replace the page
that has it. "Make a new recovery key" rotates the household key and stops
the old one.

**D-92 The roster decides membership, not the server (Proposed).** The list
of devices is a hash chain of versions, each signed by an owner device (or
the recovery identity) listed in the previous one. Entries never change;
removals are permanent; removing anyone starts a new epoch. Clients verify
every step; the server applies the same checks. Member ids and roles are
visible to the server; device names are encrypted.

**D-93 The clock guard (Proposed).** Fixes the Phase 1 gap (remote clock
drift unchecked). An operation more than five minutes ahead of the server's
receive time is refused: by the server on push (so the sender can say
"this device's clock looks wrong") and by every receiver. The reference is
the server's time, never the receiver's own, because receivers with
different clocks would otherwise accept different operations and diverge.
A wrong clock does not stop sync; requests are signed with the corrected
time, and the app warns when the clock is more than five minutes off.

**D-94 Pairing (Proposed).** Implements D-23's adding of devices and
people. An owner's device shows a one-time code (24 Base32 characters: a
40-bit invitation id and an 80-bit secret the server never sees) as text and
QR, valid ten minutes. Both devices then show a six-digit safety number,
committed before the new device's keys are known (the ZRTP trick), and the
person confirms on both. Then the owner's device signs a roster version
adding the device and wraps the key chain to it. Owners and members are
fully implemented; scanning the QR with the new device's camera is not built
(typing the code, or pasting the QR text, works).

**D-95 Keys at rest and what sync stores on the device (Proposed).** The
device secret, key chain, verified roster and sync cursors live in a
`sync_state` table of the app's database (schema 5), in app-private storage,
never in an export or backup. The household data next to them was already
unencrypted on the device, so wrapping the keys alone would add little;
Android Keystore wrapping (and WebCrypto on the web, which helps less) is a
TODO. Files on the device stay plain (D-71); they are encrypted for the
server only, which is what D-17's "encrypted files" needs to mean while the
database itself is plain.

**D-96 Server addresses must be HTTPS (Proposed).** The app refuses plain
`http://` except for this computer (`localhost`); debug builds also allow
the Android emulator's host (`10.0.2.2`) and private networks for testing.
Content is end-to-end encrypted regardless, but TLS hides metadata. Sync uses
the core's own HTTP client on Android (rustls with the Mozilla roots), so
Android's cleartext setting is not involved; release builds simply cannot
use plain HTTP. See Q-09.

**D-97 When sync runs (Proposed).** While the app is open: on start, on
coming back to the front, three seconds after a change, every two minutes,
and on "Sync now". Pushes are batched, sealed and saved before sending
(resumable, idempotent); pulls are paged with a cursor. Files: thumbnails and
files up to 4 MB come with sync, bigger ones when opened. On the web, sync
runs in the database worker with synchronous requests. Background sync on
Android (WorkManager) is not built: reminders never depend on it (D-18).
Superseded in part by D-316.

**D-316 Background sync on Android (Proposed, 2026-11-29).** Refines D-97.
While sync is on and the device is still in the household, an inexact,
non-waking hourly alarm gives the core up to 25 seconds of `sync_step`
(at most 20 steps; each stops at a clean point, so nothing is ever left
half done), then re-plans this phone's reminders. It is the recall check's
pattern (D-154), so no new library (WorkManager) is needed. Each of those
steps is a background step (review B1): the phone gives it at most 5
seconds (`{"background": true, "allowance_ms": n}`, n from 1 to 10
seconds), and the core holds the whole step to that time: every request is
given only what is left of it, no request starts with under half a second
left, at most 8 requests are made, and a request that runs out of time
leaves the sync to resume at the next step. A background step never does
the work after a sync (fetching tenants' reports and their photos, posting
replies, the hosting plan, reminder uploads and the tenant page check):
that waits for the next time the app is open. So a slow or hostile server
can hold the phone, and the core's lock, for seconds, not minutes. A server
sees each phone connect about once an hour while sync is on, even with the
app closed; whether this needs its own switch is Q-78. Also, in the app,
a sync that brings another device's changes now re-plans reminders, and so
does the first sync of each session (which switches the alarm on or off): a
task finished on another phone stops reminding here. Reminders still never
depend on sync (D-18).

**D-98 Limited members are limited in the interface only (Proposed).**
D-23's "limited (sees only tasks assigned to them)" cannot be enforced with
one household key: a limited person's device holds the key and could read
everything. The honest, simple option for now: the existing core filter
(limited members see only tasks they own) plus a plain note when inviting
someone as Limited. A scoped key per assignee (only the operations of their
tasks encrypted to it) would also need scoped items, rooms, attachments and
history, and is left for later (Q-10).

## Phase 6 security review fixes (proposed 2026-11-28)

After the independent review
([security-reviews/2026-11-28-phase6-review.md](security-reviews/2026-11-28-phase6-review.md)).

**D-99 Each device's batches form a hash chain (Proposed).** Fixes H1.
Every batch names the hash of its device's previous batch, inside the
signed header and the AAD. Receivers accept only the next link, and refuse
a second batch under a used number everywhere, not only on the server.
Removing a device records the hash of its last batch; that device's batches
are held until the chain ending there is complete, so a removed device and
a colluding server cannot add anything. Nobody, owners included, writes
operations in another member's name; the founding device's history from
before sync is the one exception.

**D-100 Size limits that cannot wedge sync (Proposed).** Fixes H2. The
server refuses batches over 1 MiB of ciphertext and pages pulls by bytes
(8 MB) as well as count; clients halve the page size when a page cannot be
read, skip (and count) a stored batch too big to send, and keep a single
change too big to send on the device with a calm notice.
*Refined (2026-11-29) by D-245, D-247 and D-252: loops, per-answer limits and batches per push.*

**D-101 Destructive device changes need the recovery key (Proposed).**
Answers M3. A roster version that removes an owner's device or replaces the
recovery key must carry a second signature by the current recovery identity
(the person types the recovery key); the recovery identity itself may only
add devices. Enforced by every client and the server. Every device shows a
notice for each device added or removed elsewhere. Chosen over a cool-off
window (which needs trustworthy time and more machinery) because it stops a
stolen phone outright. Remaining risk, documented: the paper is the master
key; a lost (not stolen) paper cannot be replaced, and the way out is a
backup and a fresh sync setup. Revisit with platform unlock (biometric/PIN)
before these actions when Keystore wrapping lands.

**D-102 The new device confirms first (Proposed).** Fixes L6. The new
device sends a sealed "numbers match" before the owner's device can add it;
the owner's screen names the device and says to say no if the new device
shows an error or another number.

**D-103 Roster gossip (Proposed).** Answers M1. Each sealed batch carries
its author's newest roster version and hash. A device that sees a version
the server will not give it stops sealing new changes (RosterHidden) and
says so; a different hash for a version it has is flagged as a fork.
Restoring devices get the same check from the batches they pull. Not
covered: a server hiding a version from every device at once.

**D-104 Records are written once and bound to their author (Proposed).**
Fixes M2; refines D-52. A record's `by` must be the writing device's
member, and a second record for an id that already has one is ignored
(first applied wins, whatever clock it claims) and counted as tampering,
as is an op id reused with different content. Honest devices never collide
because record and op ids are random.

**D-105 The server needs a registration token by default (Proposed).**
Answers Q-08 provisionally (the owner may revisit). The server makes a
token on first start, keeps it in its data folder and prints it;
`--open-registration` turns it off. Each household has a storage quota
(2 GB by default), and the rate limiter counts IPv6 by /64, keeps at most
10,000 addresses, and has a global bucket per purpose.
*Superseded in part by D-297 (2026-11-29): the Home Assistant add-on no
longer prints any token; it keeps them in files. Run on its own, the server
still prints a token it makes. Pairing and recovery limits: D-254.*

## Verification-pass fixes (proposed 2026-11-28)

After the reviewer's verification pass (same report, "Verification pass").

**D-106 Roster claims must be signed (Proposed).** Fixes N1; revises
D-103. A batch carries its author's newest *signed* roster version, not a
bare number. A version newer than the receiver's counts only if one of the
household's current owner devices signed it; a different version under a
number the receiver has counts as a fork only if an owner of the version
before signed it. Anything else is that author's tampering: counted and
shown, and it never stops anyone sending. The "newer version" state clears
by itself when the version arrives; a fork warning clears when the person
presses OK.

**D-107 Gaps are filled, not fatal; a restored server is repaired
(Proposed).** Fixes N2. A batch ahead of a device's chain is held (one per
number, signature checked) and the missing numbers are fetched by device
and number. Each device keeps every batch it sealed (`sent:<n>`) and, on
each sync, asks the server which of its numbers it lacks and sends those
again. A server restored from a backup is noticed (its newest batch number
is below the device's cursor): devices read everything again (duplicates
ignored), send what it lost, and an owner's device sends back lost roster
versions with fresh key envelopes. Still refused everywhere: a second,
different batch under a used number; anything not on a removed device's
recorded chain. Cost: each device keeps its sent batches, roughly doubling
the space its own history takes.

**D-108 Files are never deleted on a device's say-so (Proposed).** Fixes
N3; replaces the delete of D-102's era. A device that lacks the key for a
file's epoch fetches the keys and tries again. A file that decrypts wrong
with the right key is *marked* bad on the server, not deleted; a device
holding the real file sends it again and that copy replaces it. Any member
may mark (it costs nothing but a re-upload); nobody can delete.

**D-109 Rate limits: per address first (Proposed).** Fixes N4. A request
spends the global allowance only after passing its own address's limit.
Removed-device batches are held only when signed by that device, at most
four per number and within its recorded count (N5).

**D-110 The founder's history is committed at setup (Proposed).** Fixes
N6. At setup the founding device seals the household's existing history as
its first batches; the genesis roster records how many and the hash of the
last. Only those batches may hold operations in other members' names.

**D-111 The new device's confirmation is bound to the safety number
(Proposed).** Revises D-102 (L6). The new device seals a hash of exactly the
safety number's inputs (invitation, `r`, both devices' keys); the owner's
device accepts it only if it matches its own view. A middleman's keys make
the two views differ, so the owner's device cannot finish even if both
people tap "they match".

## Second verification-pass fixes (proposed 2026-11-28)

**D-112 A newer roster claim must link to the device's own chain
(Proposed).** Fixes P1; revises D-106. Batches carry the author's last
eight signed roster versions. A device believes a newer version only if
those link to its own verified chain, each step checked exactly as a roster
update (owner signature, the recovery key's co-signature for removing
owners). A claim not signed by an owner device is counted as tampering; one
that cannot be linked (far behind) is ignored. A verified version the
server lacks pauses sending, with a notice naming the device that claimed
it; the person can press OK to send anyway. So a stolen owner phone can at
worst cause a pause the person clears.

**D-113 One copy of a file per uploading device (Proposed).** Fixes P2;
revises D-108. The server keeps each device's upload of a file separately
and never overwrites one device's copy with another's. Receivers try every
copy against the hash in the signed record and keep the first that
matches. A "bad" report only marks the name, so a device holding the real
file adds its own copy. Copies are bounded by the number of devices and
are not collected (the server cannot tell good from bad).

**D-114 Repairing a server restored from before a removal (Proposed).**
Fixes P3; refines D-107. Roster versions sent again after a restore skip
the "removal is stale" check (the signed last batch number and hash already
bind what devices accept) and re-apply revocations. A device whose batches
use a key the restored server does not know yet waits (keeping everything)
until an owner's device has repaired the server, and says so.

## Third verification-pass fixes (proposed 2026-11-28)

**D-115 Each device can pause sending at most once (Proposed).** Fixes Q1;
refines D-112. A claimed different version under a number this device has
must be a valid successor of the version before (`verify_next`) and come
from a device still in the newest roster; a removed device's old forks are
ignored. A given device's claims (fork or newer) can pause sending once;
after the person presses OK, later claims from that device only add a
notice. A stolen owner phone without the paper can therefore cause one
pause, then only notices, until it is removed.

**D-116 The quota counts replaced copies, atomically (Proposed).** Fixes
Q2 and the quota race. A device replacing its own copy of a file is charged
the difference; the check and the write happen under one database lock, so
parallel uploads cannot both pass. Shrinking a copy is always allowed.
`restore: true` on a roster version still refuses a removal if the server
holds *more* batches from the device than the removal names (only fewer is
excused), so it cannot reopen the removal race.

## Phase 7 Home Assistant (2026-11-28)

**D-117 Home Assistant through a Rust bridge and a small Python
integration (Owner, 2026-11-28).** Home Assistant gets a small Python
custom integration (installable via HACS), confined to
`integrations/home-assistant/`, that talks to a Rust "bridge" over a local
HTTP/JSON API. All Housewright logic stays in Rust; Python is only Home
Assistant glue. This is the one exception to the language rule in
CLAUDE.md. Because sync is end-to-end encrypted (D-14), Home Assistant can
only see data through a Housewright device that holds keys: the bridge.

**D-118 Triggered schedules (Proposed).** Completes D-20's "on a sensor
event". A new schedule kind, `triggered` with an event name (`leak`,
`battery_low`; lowercase letters, digits, underscores). It is quiet until
the event is reported on the task's item; then it is due that day and
past due three days later; doing it quiets it until the next event. Each
event is stored as a reading of the item's meter whose key is the event
name, so no new record kind, file format or sync change was needed, and
the engine stays pure. Five templates gained such tasks (smoke and CO
alarms after a low-battery alert; washer, dishwasher and tank water
heater after a leak alert).

**D-119 An event switches on its suggested task (Proposed).** When an
event arrives for an item whose matching triggered tasks are all only
suggestions (P3), the bridge switches them on, since a sensor reporting it
is a clear sign the household wants it. Paused or "not for us" tasks stay
as they are. The same event on the same item within ten minutes counts
once.

**D-120 Devices from Home Assistant become things with suggested tasks
(Proposed).** The options flow lists Home Assistant devices whose name or
model matches a template (a short keyword table, then template names);
devices with no match (lights, phones) are not offered. Picked devices
become items with make, model and the area as the room; their tasks are
suggestions, switched on in the app. Home Assistant's device id is not
stored; a device already recorded under the same name, make and model is
skipped.

**D-121 Meter readings from Home Assistant (Proposed).** Automatic pushes
(sensor links) are throttled by the bridge: an unchanged value is
skipped, and at most one reading per meter is stored every 30 minutes
(the latest value is sent again after each poll, so the last one is not
lost). Every stored reading syncs to every device for good, so this
bounds growth to under 50 a day per meter. A value lower than the last is
taken as a counter that restarted from zero and keeps counting up.
`delta` adds to the last reading (one more washer cycle). Refines the
engine: a usage task's baseline is the meter at the reference *instant*
(the last completion, or the start of the day counted from), not the
latest reading on that date, so readings taken on the start day count.

**D-122 The bridge is a member device that records for people
(Proposed).** The bridge joins with role Member (never Owner: it refuses
an owner's "another device of mine" code) and a member record whose kind
is `home_assistant`, made by the owner choosing "Home Assistant" when
adding a device. Completions it records keep `by` = the bridge's member
(D-104 forbids writing in another member's name); a new optional field
`done_by` names the person it was done for. History and the completion
list say "Ana marked ... done, via Home Assistant", or "Recorded ..., via
Home Assistant" when no person was named. `done_by` is only the bridge's
word, like any member's claim about who did a chore.

**D-123 Home Assistant needs sync (Proposed).** Answers the brief's
question. The bridge joins a household through a sync server like any
device; there is no "bridge is the only device" mode for real use,
because the household would then live only on the Home Assistant
machine, with no app to look at it and the Home Assistant machine as the
owner. Households not syncing yet can use the add-on as their server.
`housewright-bridge demo` makes a sample household with no sync, for
trying the integration and for tests only.

**D-124 The bridge's local API (Proposed).** HTTP/JSON on 127.0.0.1:8788
by default (configurable; a warning is printed for anything else). Every
route except `/api/v1/health` needs `Authorization: Bearer <token>`: 32
random bytes in Base32, made on first start and kept in the data folder
(`api-token`, mode 0600), or given in `HW_BRIDGE_TOKEN`; compared as
SHA-256 hashes in constant time. No CORS headers, bodies up to 256 KB,
inputs with unknown fields refused. Responses are built field by field:
task titles, states, due windows, items' names, rooms, make and model,
meters, and people's names. Never: serial numbers, custom fields, notes,
costs, contacts, facts, locations, attachments, or anything on an item
marked sensitive (such items and their tasks do not exist as far as the
API is concerned). Polling, not push: `iot_class: local_polling`, every
60 seconds by default (15 at least).

**D-125 Assist through the to-do list for now (Proposed).** The
"Maintenance" to-do list works with Home Assistant's built-in list
intents (what is on a list, check an item off), so no custom intents or
sentences were written. Dedicated intents ("what maintenance is due") are
left for later.

**D-126 The Python tests run against the real bridge (Proposed).** The
integration's tests start `housewright-bridge` (with the demo household)
on 127.0.0.1 in a fixture instead of a fake. A Rust test writes the keys
of every response object to
`integrations/home-assistant/tests/fixtures/bridge-schema.json` and fails
when they change; a Python test checks the running bridge against the
same file.

## Appliance library (Owner, 2026-11-28)

**D-127 Manuals: links and our own words, never the manual (Owner,
2026-11-28).** Refines D-21. The app and the library store *links* to the
manufacturer's official manual and support pages, plus maintenance facts
written in our own words: intervals, sizes, part numbers and paraphrased
procedures, each with a citation of where it came from. No manual text and
no manual PDFs are kept in any repository. When someone adds an appliance,
the app may fetch the official PDF onto that person's own device for their
records; it is stored there like any attachment they add themselves and is
never redistributed.

**D-128 The appliance library is its own public repository, CC BY 4.0
(Owner, 2026-11-28).** The library lives in a separate public repository,
`holdTheDoorHoid/housewright-library`, licensed CC BY 4.0 (it is data, not
code). The app's bundled templates (`templates/`) will move there later;
until then they stay where they are. Settles Q-02 (licence: CC BY 4.0) and
Q-05 (a separate repository).

**D-129 First pass of the library (Owner, 2026-11-28).** The first pass
covers the top US brands across about 25 categories. Research is done by
Sonnet sub-agents, and an Opus pass checks every entry for accuracy and for
copyright (our own words, a citation for each fact, nothing copied). The
library is not wired into the app yet (not in Phase 8).

## Phase 8 floor plans (proposed by the Phase 8 build, 2026-11-28)

**D-130 Plan geometry in whole millimetres, merged per wall (Proposed).**
Implements D-25. A new pure crate, `housewright-plan` (no I/O, no clock),
holds the geometry: points and lengths are whole millimetres (`i64`), so
two devices merging the same edits hold byte-identical plans and no
float drift accumulates; x points right and y points down, as on screen.
It computes areas (shoelace, exact), perimeters, wall lengths, angles
between walls, polygon validity (at least three corners, no repeated
corner, some area, no edge touching another except at its own corners),
point-in-room, a label point, snapping (an existing corner first, then a
90° or 45° direction from the last point with the length on the grid,
then the grid; the grid may be fractional, 6 inches = 152.4 mm, without
drifting), rooms found from walls (the closed spaces, with walls meeting
at their ends or in a T; walls crossing in an X are not split), and
lengths read and written as people do (`12' 6"`, `12 6`, `6 1/2"`,
`3.81 m`, `3 m 81`; a bare number is feet or metres by the household's
setting; feet and metres cannot be mixed). The editor mirrors the same
functions in TypeScript for live readouts; both are tested against one
file of shared vectors (`crates/plan/tests/vectors.json`).
*Storage and merging:* each wall, opening (door, window or gap), pin and
label is its own record (new kinds `wall`, `opening`, `plan_pin`,
`plan_label`), so two people editing different walls at once both keep
their edits. Within one record, fields merge last-writer-wins as usual: a
wall's two ends are separate fields, so one person moving its start and
another its end both survive. A room's outline is **one** field on the
existing `room` record: mixing corners from two reshapes could make an
outline that crosses itself, so the later reshape wins whole. Rooms
without an outline work exactly as before (P3). Moving a corner shared by
several walls writes each wall's end; if two people move the same corner
at the same moment to different places, the walls can end up apart; the
plan shows the gap and snapping closes it with one drag. What a merge can
leave behind is shown forgivingly: a door on a wall deleted elsewhere is
not shown; a door that no longer fits a wall shortened elsewhere is
clamped onto it; a pin whose wall went stays where it is. Deleting a wall
deletes its doors and windows; deleting a floor deletes its drawing but
keeps its rooms, things and tasks. Storage schema 6, export version 6.

**D-131 Undo and redo restore one step (Proposed).** The editor keeps up
to 50 steps per visit, each as the floor's stored plan before and after.
Undo sends both to the core (`plan_restore`), which puts back only what
that step changed, so a change someone made meanwhile on another device
(or elsewhere on the floor) is kept. Because deletes are final (D-52),
undoing a delete makes the thing again under a new id, and the editor
renames it in its remembered steps. Undo history is not saved: it ends
when you leave the page.

**D-132 Pins put things in rooms; one pin per thing (Proposed).** A pin
holds a thing, or a name with no thing ("Water main"). Dropping a thing's
pin inside a room's outline puts the thing in that room (the smallest
room, where outlines nest), and says so; outside every room nothing
changes. A thing has one pin: placing it again moves it. A pin dropped
near a wall sits on the wall. A home fact can be linked to a pin
(`fact.pin`); the emergency page then says where it is ("Basement plan,
pin 2") and the plan prints that pin dark. The thing's page shows a small
plan with its pin; a thing with no pin offers "Show where it is on the
floor plan" only once some floor is drawn.

**D-133 Floor plans in the binder; private pins stay out (Proposed).**
Refines D-42 and D-83. The main volume gets one section per drawn floor,
after the home facts, keyed `plan:<floor id>` so it is tracked and
reprinted like any section: the plan drawn by Typst from numbers only
(rooms with name and area, walls at their thickness, doors with their
swing, windows, numbered pins, labels, a scale bar), the rooms' areas and
the total, and a legend of pins (number, what, room). Pins are numbered
top to bottom, then left to right. Left out of the main volume: pins and
labels marked private, pins of things marked sensitive, and pins of
things whose location note is sensitive (the pin would give the place
away); the plan says how many were left out, and the last-chance check
(D-83) also looks for private pin and label text. Printing one floor
(`binder_pdf` with that one section, not recorded as a binder print) is
the plan's own "Print this floor (PDF)". Labels whose words look private
(a code, a safe, a password) default to private, like facts (D-78).

**D-134 Tracing over a picture (Proposed).** A floor can have one
background picture: a photo or screenshot of an existing plan, attached
to the floor like any photo (shrunk on the device, synced encrypted),
shown dimmed behind the plan. Its place, real-life width and strength are
one field on the floor, so a move and a resize made at once on two
devices never mix. A PDF cannot be shown behind the plan yet (the web
view cannot draw a PDF page into the drawing); the app says to use a
photo or screenshot of the page instead.

**D-135 The editor (Proposed).** One screen per floor with a floor
switcher. Tools: Move (tap to see or change, drag to pan, pinch or scroll
to zoom, drag corners, room corners and pins), Room (drag a rectangle or
an L, then name it, choosing an existing room or a new one), Walls (tap
corner by corner with a live length, direction and corner angle; type a
length to place the next corner along the pointer's direction; tap the
last corner again to stop; snapping to corners, square and 45° and the
grid), Door and Window (tap a wall; then type width and position, flip the
swing), Pin, Label. Spaces closed by walls show as "Tap to name". Undo and
Redo; keyboard shortcuts on desktop (V R W D N P L, Ctrl+Z, Ctrl+Shift+Z,
+, -, 0). Everything drawn is also listed under the plan (rooms with
areas, pins, walls, doors and windows, labels), each opening the same
panel, so nothing needs the drawing to be reached. Limited members see
the plan and cannot change it. Lengths and areas follow a household
setting: feet and inches (default, D-06) or metres. Phone scanning
(LiDAR) is not built (D-25: a later stretch goal).

## Phase 9 contractors and alerts (proposed by the Phase 9 build, 2026-11-28)

**D-136 Contractors and their private fields (Proposed).** Implements
D-28. A contractor has a name, company, trades (several), phone, email,
website, the area they work in, notes (normal, or kept to the sealed
volume), the emergency flag (D-81), a licence and an insurance
certificate (number and end date each; the certificate itself is attached
on their page as a file about the contractor, D-71). Three fields are the
household's own opinion and are **private**: the rating (1 to 5), "would
you hire them again?" and private notes. Private fields are shown to the
owner and members, never to limited members; never printed (the binder
drops them when it gathers its data, and its tests look for them in every
edition); never part of the insurance inventory; never read by the Home
Assistant bridge (a bridge test asserts that no contractor data reaches
any of its responses); never sent to any server extra (D-16); and they
travel between devices only inside end-to-end encrypted operations (D-14),
like every field. The screen marks them "Just for you · Private". Saving
from a screen that does not show a field (the binder's short "Who to
call" form) leaves that field as it was: absent means unchanged, empty
means cleared. A website is kept only as an http or https link with a
real host ("example.com" becomes "https://example.com"). Call and Email
open the phone's dialer (with the number filled in, nothing dialled) and
mail app (D-145).

**D-137 "Who did it" after Done; jobs and spend (Proposed).** Refines
D-76. Completions are never edited (D-12), so "who did it: a contractor"
is a field on the append-only completion detail: `contractor` names one,
`contractor_cleared` says "not a contractor after all"; the latest detail
that says either wins, otherwise the completion's own `contractor` (other
programs, older data) counts. It is offered only after Done, in "Add
details", with "A contractor not listed yet…" adding one by name (P1).
Saving the form again without a change records nothing. A contractor's
page lists their jobs (task, thing, room, date, cost) and the total in the
household's currency; an undone (voided) job does not count. Removing a
contractor keeps their jobs in the history without the name. The binder's
history uses the same rule.

**D-138 Licence and insurance reminders (Proposed).** One notice 30 days
before a contractor's licence or insurance ends, and only for contractors
marked "would hire again: yes" (asking someone you would not hire again
for a renewed licence is noise; P5). It goes to the household's owners
and says what to do: ask for the renewed licence, or for a current
certificate before they next work on the house (P9). The contractor's
page shows "Ends soon" or "Ended" against each.

**D-139 Warranty end dates (Proposed).** Refines D-27. A warranty is
given either as an end date or as a length ("5 years", stored as months).
A length counts from the earlier of the install and purchase dates
(warranties usually run from whichever came first, and an early reminder
is better than a late one). The end date is always stored in `expires`,
so older readers keep working, and it is worked out again whenever the
dates change. A warranty also carries an optional registration page
(https only, shown as a button) and, as before, who gives it, whether it
transfers, and a reference that may be sensitive. Within 60 days of its
end a warranty is "ending soon"; the end day itself is still covered. A
"Warranties" view (Home) lists ending soon, covered and ended.

**D-140 Notices in the reminder plan (Proposed).** Refines D-59. Dated
notices that are not tasks (a warranty ending, D-138's licences) are
planned by a pure function (`core::alerts`) and placed in the person's day
exactly like task reminders: in their maintenance window, never in quiet
hours, only in the future, within the 60-day horizon, and counted in the
same cap of 64. A warranty gets one notice about 60 days and one about 7
days before it ends (one is skipped if its day has passed), naming the
thing and its room and saying "Book a check-up while it is covered",
plus a pointer to the registration link when there is one (P9). It goes
to whoever looks after the thing's switched-on tasks (P8), or to the
owners when nobody does. A thing marked private is not named (notifications
show on a locked screen). A notice has no Done or Reschedule button; tapping
it opens the thing or the contractor. On Android the plugin shows it
without buttons (`kind: notice`); on the web it opens the same page.

**D-141 Recall checks on the device (Proposed).** Implements D-27's recall
alerts without D-16's paid extra. Off by default, switched on per device
from Home, Recalls: "Check my things against US product recalls. Your
phone downloads the public recall list from the US Consumer Product
Safety Commission; nothing about your home is sent." The source is the
CPSC Recalls API, `https://www.saferproducts.gov/RestWebServices/Recall`
(JSON; checked live on 2026-11-28; no key; data.gov lists it under the
US public domain label). The only request is
`?format=json&RecallDateStart=…&RecallDateEnd=…`: two dates, no cookies,
no referrer, no make, model or anything else (tested in Rust, and in the
browser by intercepting every request). The first check fetches the last
ten years in yearly windows (about 1.3 MB of JSON each, about 13 MB in
all), oldest first with a 1.5-second pause between requests, so an
interrupted first check resumes; later checks start 14 days before the
last one ended, to catch late publications. A compact copy (number, date,
title, official link, products, models, companies, description, hazard,
remedy) is kept in a device-only table (`recall_cache`): public data, not
exported, not backed up, not synced; switching recall checks off deletes
it. **The API sends `Access-Control-Allow-Origin: *`, so the web build
calls it directly**; no proxy through our server was needed (one would
need D-16's disclosure, so it stays a possible paid extra for automatic
checks, not built). The Android and desktop app's content security policy
allows exactly this one origin for fetches (`connect-src`). Checks run
when switched on and when "Check now" is pressed; they do not run by
themselves yet (Q-21).

**D-142 How recalls are matched (Proposed).** Conservative, on the device,
always with the evidence shown (`core::recalls`). Make and model are
compared written without spaces, dashes or case. *Model*: the thing's
model is named in the recall's model list, product name, title or
description (as one to three adjacent words, so "S1 Pro" matches); it must
be at least 4 characters with a digit when the brand also matches, 6
otherwise. *Model series*: the recall names a series written in capitals
or with a digit that the model starts with (NTI "FTVN" and "FTVN199"),
and the brand matches. *Brand and kind*: the brand matches and the recall
is about the same kind of thing (the thing's name or template, singular,
against the product name, type or title): shown as "Same brand and kind of
thing: check the model numbers". A thing with neither make nor model is
never matched. Each match shows why (where the brand and model were
found, with a short quote) and the official notice's link, hazard and
remedy. "Not mine" is an append-only `recall_dismissal` record (synced, so
every device stops showing it; removing it is a tombstone, "Show it
again"). Today shows one calm card while possible matches are waiting.
Tested against a recorded CPSC response (seven real recalls, in
`crates/core/tests/fixtures/cpsc/`; public domain).

**D-143 The insurance inventory (Proposed).** Implements D-27's export.
Home, Insurance inventory makes one PDF (typeset by Typst like the binder,
D-80; on the web by the same separately loaded module, not recorded as a
binder print) and one CSV. The PDF has a cover (property, address if not
private, date, count, estimated value and price totals), then the rooms one
after another with a 30 mm photo per thing (shrunk to 400 pixels) and its
make and model, serial, purchase date, price paid, estimated value,
warranty and receipts; things with nothing recorded about them (the roof,
the gutters) are named in one line per room instead of a box each; then
totals by room and the list of receipts (the receipt files themselves are
in the app and its full backup). The CSV (UTF-8 with a byte order mark,
CRLF, RFC 4180 quoting) has one row per thing and a total row; a cell that
starts with `=`, `+`, `-`, `@` or a tab gets an apostrophe so no
spreadsheet reads it as a formula. **Sensitive things and fields are left
out unless the owner ticks "Include sensitive items"**, with the warning
that insurers do need serials of valuables but such a copy says what you
have: a thing marked private, and a private serial, warranty reference,
photo or receipt of a normal thing. The cover says how many were left out.
Without that tick the binder's last check (D-83) runs over the document
too. Members may export; limited members may not; only the owner may
include sensitive items. Contractor details are never part of it.

**D-144 Item price, value and privacy (Proposed).** Items gain `price`
(what it cost) and `value` (the household's own estimate of what it is
worth now), as money in the household's currency (D-76), typed like costs
("1,299.99"). The owner can now mark a whole thing private (a safe,
jewellery) and a serial private from the thing's edit form; before this
only other programs could set them.

**D-145 Links that leave the app on Android (Proposed).** The WebView does
not open `tel:`, `mailto:` or web links by itself, so the reminders plugin
gains `open_link`: `tel:` opens the dialer with the number filled in
(`ACTION_DIAL`, no call permission, nothing dialled), `mailto:` the mail
app (`ACTION_SENDTO`), `https:` (and `http:`) the browser (`ACTION_VIEW`);
anything else is refused. The web uses ordinary links.

**D-146 Storage schema 7, export version 7 (Proposed).** Schema 7 adds the
`recall_dismissal` table and the device-only `recall_cache` table. Export
version 7 adds `recall_dismissal`, item `price` and `value`, warranty
`months` and `register_url`, contractor `company`, `website`,
`service_area`, `would_hire_again` and `private_notes`, and completion
detail `contractor` and `contractor_cleared`. Older files (the Phase 2 and
Phase 3 fixtures and versions 3 to 6) import unchanged.

## Library hookup (proposed by the library hookup build, 2026-11-28)

**D-147 The library ships as a vendored, pinned snapshot (Proposed).**
Implements D-127 to D-129 in the app. `library/` holds a copy of the
appliance library's data files (`categories/`, `brands/`, `families/`,
`reference/`, its CC BY 4.0 `LICENSE`) at one library commit, recorded in
`library/SNAPSHOT.toml` (version, full commit hash, source, publication
date, licence, credit line). `tools/library-sync` (Rust) is the only way to
change it: `copy --from <checkout>` (the checkout must be clean; the commit
is read from git) or `fetch --tag <tag>` (GitHub's tarball; the commit is
read from the tarball's header), and both refuse a library that fails the
app's checks. `crates/api/build.rs` packs the files into one
gzip-compressed bundle compiled into every build: about 470 KB of TOML
becomes 89 KB (measured). A git submodule was not chosen: CI and offline
builds would need a second fetch, a submodule's change shows in review as
a hash rather than as the data that changed, and D-128 keeps the
templates here for now. `core::appliances` parses and checks the library
in Rust with the same rules as the library's own validator (libcheck) plus
the app's: every family's template must be one of `templates/`, every
task override must name one of its tasks. The snapshot is loaded on first
use, not at start (so Android's notification receivers do not pay for it).
A test keeps the shipped snapshot free of problems; a file that ever fails
is left out rather than stopping the app.

**D-148 Library updates: off by default, "Check now", nothing about the
home sent (Proposed).** Settings, Appliance library, "Get appliance
library updates" (off by default; when on, a check at most weekly when the
app is open) and a "Check now" button. A check reads two public files from
the library repository's `published` branch through GitHub's raw file
host, `https://raw.githubusercontent.com/holdTheDoorHoid/housewright-library/published/`:
`latest.json` (the release note: version, commit, file name, size,
SHA-256) and the bundle it names. The requests are the same for every
user: plain GETs, no query, no cookies, no referrer (checked in
Playwright). The raw host allows any origin, so the web build checks too;
GitHub's release downloads do not, which is why releases are not used. A
downloaded bundle is used only if: it is at most 2 MB compressed and 8 MB
unpacked, its size and SHA-256 match the release note, every path is one
a library may hold, every file passes every check (one problem refuses the
whole update), its version and commit are the ones the note names, and it
is newer than the one in use. It is kept in this device's `meta` table
(never exported, backed up or synced; each device checks for itself), and
"Go back to the version that came with the app" removes it. An app update
with a newer snapshot wins over an older download. The release note comes
from the same host as the bundle, so the checksum protects against damage,
not against someone who controls the library repository; signing is Q-24.
The app's content security policy adds exactly this origin for fetches.
*Superseded by D-281 (2026-11-29): releases are now signed, and until the
owner makes the key no update is accepted at all.*

**D-149 Matching a make and model to a family; the person confirms
(Proposed).** Conservative, on the device, always with the reasons shown
(`core::appliances::matching`). Brand: the make as uppercase letters and
digits must equal the brand's name or a label spelling (`aliases`); a make
that starts with a spelling of four or more characters ("Whirlpool Corp")
is only a possible match; no make, no match (a model number alone never
suggests a family). Model: the library's model patterns (`#` digit, `@`
letter, `?` either, `*` any run; whole number, case, spaces and dashes
ignored), narrowed to the thing's kind when known (only families
extending its template; so Bosch dishwashers and Bosch boilers stay
apart). Up to two of the swaps labels cause (0/O, 1/I/L, 5/S, 8/B, 2/Z)
are tried; a match that needed one is "possible" and shows the corrected
reading. The pattern with the most fixed characters wins; "the model
number matches" only when the brand is exact, no swap was needed, the
family's patterns are confirmed and no other family fits as well;
otherwise "possible" (with "more than one family fits" for ties). When
the brand matches but no pattern does, the brand's families of that kind
are listed by name with "None of these". Suggestions appear while adding a
thing (typed or from a label photo, D-29), and on a thing's page whenever
it has a make but no family (which covers things imported from Home
Assistant and things edited later; the bridge is unchanged). Nothing is
applied without a tap. A thing records the accepted family as
`item.family` (`"rheem/endeavor-central-ac"`), or `"none"` after "None of
these", which is cleared when the make or model changes so suggestions
return.

**D-150 Manufacturer or usual advice, per task, the person's choice
(Proposed).** Implements P2 for model families. Where a family overrides
one of its template's tasks (interval, steps, title), the thing's page
shows both, each with where it comes from ("Whirlpool: every month";
"Usual advice: every 3 months (common manufacturer guidance)"), the
library's note, its source link and when it was checked, and buttons
"Use Whirlpool's" and "Keep the usual". Choosing the manufacturer's
rewrites the task's schedule, window, steps, minutes and title from the
override, with the reason's source "manufacturer guidance (Whirlpool)" and
a link to the page (`why.link`); choosing the usual one restores the
template's values. Either way the choice is recorded on the task
(`task.guidance = {family, follows: "maker" | "generic"}`), synced like any
change, and can be switched later. An override marked "not confirmed" is
never offered for a life-safety task or a life-safety category. Whole new
tasks from a family are not offered yet (the library has none).

**D-151 Saving the official manual onto the device (Proposed).**
Implements D-127's fetch. On Android and desktop, "Save the official
manual to this thing" downloads one of the thing's family's `manual-pdf`
links straight from the manufacturer, only on that tap: https only; the
link and every redirect (at most 5, each followed by hand) must be on the
brand's own domains (never the shared government domains, never another
host: a redirect elsewhere is refused with "open the page in the browser
instead"); at most 25 MB (the existing document limit); the answer must
start with `%PDF` and must not be labelled as something else. The request
carries only the public URL, `Accept: application/pdf` and the user agent
"Housewright (saving an appliance manual)"; no cookies are kept. The file
becomes an attachment of kind `manual` with its source link
(`attachment.source`) in the existing blob store, so it is on this device
and in the household's own end-to-end encrypted sync, and nowhere else.
The download runs outside the database lock (`save_manual` in the Tauri
shell, checks in `api::library::download_manual`). On the web a page
cannot download another site's file (the manufacturers do not allow other
origins), so the button opens the manufacturer's PDF in a new tab and says
so plainly, with "Add the PDF you saved". No manual is ever bundled or
stored in a repository.

**D-152 Credit, stored fields and export version 8 (Proposed).** The
library's CC BY 4.0 credit (title, repository, licence, version, commit)
is in Settings, About, at the foot of every "From <Brand>" section, and in
THIRD-PARTY.md; every fact keeps its own source link and checked date.
No storage migration was needed. Export version 8 adds `item.family`,
`task.guidance`, `task.why.link` and `attachment.source`; version 7 and
older files import unchanged.

## Phase 9b: recalls, ratings and the inventory (2026-11-28)

The owner answered Q-18 to Q-22 on 2026-11-28. D-153 to D-157 record those
answers (*Owner*); D-158 onwards are the build's own design choices
(*Proposed*).

**D-153 Recall alerts are tiered (Owner).** Answers Q-18 and Q-19;
refines D-141 and D-142.
- The thing has a model and a recall names that exact model, or the
  model fits a recalled series by a confirmed match (the brand matching
  too): a real notification on the reminder channel, respecting quiet
  hours, once per recall per thing, saying the hazard, what to do and
  where the official notice is (P9).
- The thing has a model and no recall names it: nothing, even when the
  brand and kind of thing match (no "maybe" noise).
- The thing has no model and a recall matches its brand and kind: a
  quieter notice in the app only (no notification), one card per thing
  (not one per recall), with a prompt to add the exact model ("photograph
  the label", the existing label reader) that explains that the model
  stops unrelated recall notices.
- A gentle, one-time prompt on things with a brand but no model, even
  before any recall, so recalls can be matched exactly; one at a time,
  through the weekly suggestion slot (P3), not a flood.

**D-154 Recall checks as often as is cheap; the sync server keeps the
list (Owner).** Answers Q-21; supersedes D-141's "only on Check now".
The household's sync server (`housewright-server`: self-hosted now, the
paid hosted service later) downloads the CPSC recall list on a schedule
(hourly by default, configurable; politely: conditional requests where
the source supports them, date-range deltas, back-off) and serves a
compact, versioned recall feed (the changes since a cursor) to the
household's authenticated devices. Devices download the feed and match on
the device: the server never learns what anyone owns (D-14 stands; the
feed request carries only a cursor). Devices without sync keep fetching
from the CPSC directly, now automatically about once a day (Android: the
reminders plugin's inexact alarm; desktop and web: while the app is
open). The switch stays, off by default, but "on" now means automatic.
The feed must be robust: size limits, checked by the device (at least its
shape and size), and a device still works when the server's feed is
stale (it falls back to fetching directly after a few days).

**D-155 Contractor ratings belong to the whole household (Owner).**
Answers Q-20; refines D-28 and D-136. Ratings and notes are seen by
everyone in the household (owners and members). Each person rates
separately (1 to 5, and "would hire again"); the contractor shows a
household score (the average, with how many ratings) and each person's
rating. Notes are shared household notes, each with its author and date.
Limited members (outside helpers) do not see ratings or notes, unless an
owner switches that on. They are still never printed in the binder or
the handover editions, never sent to the Home Assistant bridge or any
server extra (the tests stay).

**D-156 Outside ratings are links, not data (Owner).** Each contractor's
page has one-tap searches for them on Google Maps, Yelp and the BBB,
built from the name (the company's when there is one) and the area they
work in, opened outside the app; nothing is fetched or stored, and the
page says that opening one shows the search to that site. Google Places
and Yelp's APIs are not called: live ratings need a paid key and come
with storage terms, so they are a possible hosted extra for Phase 11
that needs the owner's decision on billing (Q-28).

**D-157 The insurance inventory is the master inventory (Owner).**
Answers Q-22; refines D-143. The inventory lists everything relevant to
insurance, not only maintained systems: belongings too (furniture,
electronics, jewellery, art, tools, bikes, instruments, collections,
clothing totals and so on). Adding belongings is quick: a set of
belongings kinds that need no maintenance template, with photo, value,
receipt and serial optional. A master inventory view lists every thing,
filters by room, kind and value, and totals them. Each thing has an
"include in the insurance inventory" choice, on by default for anything
with a value or a belongings kind, which the owner can switch off; the
insurance PDF and CSV follow it. The "include sensitive items" opt-in
stays for sensitive things.

**D-158 The recall feed's shape and checks (Proposed).** Implements
D-154. The server keeps one row per recall (the compact form of D-141)
with a sequence number that grows each time a recall is new or changes
(a SHA-256 of its stored form tells). `GET /v1/recalls?since=N`, signed
like every sync request by any registered, not removed device of any
household on the server, answers a page (`version` 1, `cursor`, `more`,
`covers_to` (the last day the server's copy covers), `fetched_ms` (its
last good download), the recalls, and a SHA-256 of them): at most 1,000
recalls and 1 MB; any query other than `since` is refused, and a cursor
ahead of the server's (its list was started again) gets
`recall_cursor_reset`, after which the device asks from 0. The device
refuses a page over 2 MB, of another version, with a cursor that went
backwards, a repeated recall, an over-long field or list, a number not in
the CPSC's form, a link that is not https on cpsc.gov or saferproducts.gov,
or a checksum that does not match; it keeps nothing from a refused page.
The server runs the same per-recall checks before serving anything. The
checksum catches damage, not a server that lies (Q-29). The parsing and
these checks live in a small shared crate, `housewright-recalls`, so the
server does not depend on the household data model.

**D-159 How the server downloads (Proposed).** Implements D-154. The
first download is ten years in yearly windows, oldest first, 1.5 seconds
apart, each finished window moving the mark on (so an interrupted
download resumes); later rounds ask from 14 days before the mark, as the
devices do. The same request as last time carries `If-None-Match` and
`If-Modified-Since` when the source gave validators. An answer may be at
most 32 MB; a round that fails leaves what is served as it was, and the
next round waits twice as long, up to a day. The interval is
`--recall-every-minutes` (default 60, at least 5); `--no-recall-feed`
switches it all off. The user agent is "Housewright sync server (recall
feed)"; no cookies.

**D-160 When a device checks, and from where (Proposed).** Implements
D-154 (`housewright_recalls::check`, pure). With sync set up, the feed is
asked at most hourly; a server that says it has no feed is asked again
daily. The device downloads from the CPSC itself when the household does
not sync, when the server has no feed, or when the server's copy (its
last good download, or before any, the device's first question) is more
than three days old; then at most every 20 hours ("about daily"), from
the later of its own and the feed's last covered day. "Check now" runs
whatever applies at once. The web and desktop app check on opening and
every hour while open; Android also gets a daily inexact alarm
(`RecallReceiver`, set only while recall checks are on and left alone
once set) that runs `recall_check_background` within 25 seconds (it
resumes next time) and then re-plans reminders.

**D-161 The one notification (Proposed).** Implements D-153. A strong
match (D-153's first tier) is placed, the first time it is seen, at the
next moment D-59 allows for the person who looks after the thing (P8; the
owners when nobody does): in their maintenance window, never in quiet
hours, today or within two weeks. That moment is remembered on the
device; the reminder plan carries the notification until the moment has
passed, and never again for that recall and thing. It is a notice
(D-140: no Done or Reschedule), titled "Recall: your <thing>" with the
recall's title, the hazard, what to do and "Tap for the official
notice", and opens the Recalls screen; a thing marked private is not
named. "Not mine" before the moment cancels it. Each device remembers on
its own (Q-30).

**D-162 Per-person ratings and older ratings (Proposed).** Implements
D-155. A rating is one `contractor_rating` record per person and
contractor whose id is worked out from the two (a SHA-256 made into a
version 8 UUID), so a person rating from two devices edits one record
(last writer wins per field, like any record). A note is an append-only
`contractor_note` (author, date, text, at most 4,000 characters); its
author or an owner may remove it (a tombstone). "Would hire again" for
the household (D-138's licence reminders) is more yes than no, a tie
with a yes counting as yes. A rating or private notes saved before this
(on the contractor itself) still count: the rating as one more voice,
shown as "Saved before ratings were per person", the notes as an
undated note. The contractor form now edits only the viewer's own
rating; notes are added on the contractor's page. The owner switch for
limited members is `household.limited_see_opinions`, on the Contractors
screen.

**D-163 Belongings and the default (Proposed).** Implements D-157.
Belongings are things with one of thirteen kinds in `item.category`
(furniture, electronics, small appliances, jewellery and watches, art and
decor, tools and equipment, bikes and sports gear, musical instruments,
collections, clothing (a total), books and media, kitchenware, other
belongings) and no template, so they have no tasks. "In the insurance
inventory" is `item.insure` (absent follows the default): on for a
belonging or for a thing with a price paid or a value (a price counts
too: an insurer asks what it cost), off otherwise, so the roof and the
gutters leave the inventory unless switched on. Switching a thing to
what the default would be clears the choice, so a later value is
followed again. The inventory's cover says how many things are not
listed. Belongings are added from the master inventory (Home) in one
short form (name and kind; value and photo shown; price, receipt, make,
model and serial behind "Add …"), with "Save and add another".

**D-164 The model prompt (Proposed).** Implements D-153's last point. A
thing with a make and no model (and not marked private) can be this
week's suggestion: "Add the model number of your <thing>", saying why;
one thing at a time, after urgent and seasonal suggestions, ranked as
property-loss; "Add the model" opens the thing with the label reader,
"Not for us" stops it for that thing, "Later" asks again in four weeks.
The thing's own page shows the same prompt while the model is missing.
The quiet recall card offers "Photograph the label", "Type the model"
and "None of these are mine" (one answer for every recall on the card). Refines D-142's "brand and kind": the kind is
also looked for as the last words of the thing's name ("Bedroom space
heater" is a "space heater"), since names often start with a room; the
brand must still match, and the result is only ever a quiet card.

**D-165 Storage schema 8, export version 9 (Proposed).** Schema 8 adds
the `contractor_rating` and `contractor_note` tables. Export version 9
adds those kinds, `item.insure` and `household.limited_see_opinions`.
Version 8 and older files import unchanged (a thing without `insure`
follows the default, which can leave a roof out of an inventory that
listed it before; the cover says how many are not listed).

## Tools and supplies (2026-11-28)

The owner asked on 2026-11-28 for each task to say what tools and
supplies it needs, and for the app to track what the household has, so
whoever does a task knows beforehand what to grab or buy. D-166 to D-168
record the owner's answers (*Owner*); D-169 onwards are the build's own
design choices (*Proposed*).

**D-166 What is tracked about each tool or supply (Owner).** Each one is
"have it", "running low" or "out", with where it is kept. Counts only for
things used up one at a time (furnace filters, 9V batteries, water filter
cartridges, bags of softener salt). The household's own products count as
the generic kind a task needs: "WD-40 Specialist Silicone" is a silicone
lubricant, so the window task says "you have it — garage shelf".

**D-167 The heads-up, in four places (Owner).** (1) Each task has a
"What you'll need" list marking each item "you have it (where)", "running
low" or "need to buy". (2) A shopping list of everything missing for
tasks due in the next few weeks (default three weeks, a setting), grouped
by kind of store (hardware store, grocery or pharmacy, appliance parts or
online, pool supply...), ticked off at the store. (3) The reminder
notification mentions missing supplies ("You'll need silicone lubricant
(you're out)"). (4) Missing items also go onto Home Assistant's shopping
list.

**D-168 Exact parts from the thing and its model family (Owner).** Built
after the library hookup: a furnace filter's size from the thing's own
field, or a part number from the appliance library's consumables for the
thing's confirmed family, becomes the exact thing to buy.

**D-169 The vocabulary of kinds (Proposed).** `supplies/types.toml`
(76 kinds, in our own words, no brands) lists the generic kinds a
task can need. Each has an id, a name, how it reads in a sentence, a kind
(`tool`: kept and reused; `supply`: used up a little at a time;
`counted`: used up one at a time, so it has a count), the kind of store
it is bought at, optional "most households have one" (`common`), an
optional attribute that must match (a size, such as 16x25x1 or 9V, or a
part number), other kinds that also do the job (`accepts`: white lithium
grease does for garage door lubricant) and synonyms that only help
suggest a kind while typing. Typed product names are matched by whole
synonym phrases first, then by shared words (plurals too), with a size
or usual value read out of the text ("16 x 25 x 1 air filters" is a
furnace filter, 16x25x1). It is only a suggestion; the person picks. The
file is checked by tests (ids, attributes, `accepts`; every kind used by
a task, accepted by another, or a deliberate spare).

**D-170 Templates declare needs (Proposed).** A template task has
`needs = [{ type = "...", qty, optional, note, size_from, size }]`.
`size_from` names a field of the thing (a filter size, a fridge filter's
part number, a smoke alarm's battery type) and `size` fixes one. Every
shipped task says what it needs, even if `needs = []`; "Book" tasks need
nothing (a professional brings the tools); lists stay at most six; a
`qty` is only for counted kinds. A new task was added to windows and
doors, "Clean and lubricate window and door tracks" (spring), for the
owner's example. Needs are read from the template when shown, so a
household's existing tasks get them at once; a task the household made
itself has none (not editable yet).

**D-171 The household's tools and supplies (Proposed).** A new
synced record, `supply`: the household's name for it, the kinds it
counts as (up to four), have it / running low / out, where it is kept
(free text and, optionally, a room), a count for counted kinds and an
optional size or part number. Where a shelf is not sensitive, so it has
no sensitivity flag; nothing about supplies goes into the binder or the
insurance inventory. The Tools and supplies screen (from Home) adds one
in a single short form: the name, with suggested kinds as one-tap
buttons (or any kind from a list), the size if the kind has one, a count
if it is counted, and where it lives, all optional but the name. Each
record can be set to have it / running low / out, and counted ones
counted up and down.

**D-172 Matching a need to what the household has (Proposed).**
`core::supplies::match_need`, pure. A record meets a need when one of its
kinds is the need's kind or one the kind `accepts`, and its size or part
number matches: compared without case, spaces, dashes or a trailing
"in" (16 x 25 x 1 in = 16x25x1); the library's alternate part numbers
count as the same part; a different size never matches. Where one side
has no size recorded, it still counts but says "check it fits". Records
that are out never count. For a counted kind the counts of every match
are added (a record with no count counts as enough); fewer than needed is
"need to buy N more"; exactly enough is "this uses your last one"
(running low). For other kinds, any "have it" record is have it, else
any "running low" is running low, else need to buy ("you're out" when a
record exists). A kind not recorded at all is "check you have one", not
"need to buy", when it is optional or most households have one, so the
shopping list does not fill with ladders and rags. Nothing ever blocks
Done. Each line has "I have this" (adds a record in one tap).

**D-173 The shopping list (Proposed).** Over the person's switched-on,
live tasks due within the window (household setting
`shopping_days`, default 21, 1 to 120), plus tasks waiting for a store
trip. The needs of all of them are added up by kind and size before they
are matched (two filter tasks and one filter on the shelf: buy one more;
two tasks needing silicone lubricant: one line), optional needs and
"check you have one" left out, running low shown as a second kind of
line ("running low"), each line saying which tasks it is for. Grouped by
kind of store in a fixed order, then by name. Ticking a line bought makes
the matching record "have it" (a counted one goes up by the number
bought) or makes a new one named after the line, and then asks once,
optionally, where it will be kept; Undo puts the record back. When
several library parts fit (three hood widths, three charcoal filters),
none is guessed: the line lists them.

**D-174 "Next hardware-store trip" (Proposed).** P7's snooze. Offered in
Reschedule and under "What you'll need" when something needs buying. It
is an ordinary snooze record with the reason `store_trip`, 30 days ahead
so a task can never wait for ever. When the last thing it needs is
bought (ticked on the shopping list, from Home Assistant, or recorded as
have it), a second record, `store_trip_done`, dated today, ends it; the
schedule engine sees the two as one snooze ending today, so it does not
count towards "moved too often". The engine stays pure: the folding is in
`repo::fold_store_trips`.

**D-175 The reminder's clause (Proposed).** When a task's reminder is
planned and something it needs is to buy, the body adds one sentence
after the item, place and minutes: "You'll need silicone lubricant
(you're out).", "You'll need a 16x25x1 furnace filter and a caulk
gun.", or with more than two, "..., and 2 more." No extra notification.
The reminder path does not load the appliance library (D-147), so the
clause names sizes from the thing's own fields but not library part
numbers; the task's page has those.

**D-176 "Used up" after Done (Proposed).** After Done, the toast offers
at most two one-tap actions beside Add details and Undo: "Used up: 1 ×
<counted thing>" (takes it off the count; at zero it is out) and "<supply>:
running low now" for a used-up-a-little supply that was "have it".
Nothing is asked as a question, and nothing changes without a tap (P1).

**D-177 Home Assistant's shopping list, both ways (Proposed).** The
bridge's `GET /api/v1/shopping` (also in the snapshot) gives only what is
missing (no running low lines, no places, nothing from tasks on things
marked private): a key per kind and size, the name, the number and the
text for a to-do item ("Furnace filter 16x25x1 ×2"), and the kind of
store; `POST /api/v1/shopping/bought {key}` marks it bought. The
integration copies the list to a to-do entity (default
`todo.shopping_list`, an option, switchable off), without duplicates (an
item already on the list with the same text is adopted), remembering
what it added in Home Assistant's storage. Ticking an item off in Home
Assistant marks it bought in Housewright; buying it in the app ticks it
off in Home Assistant; an item deleted in Home Assistant is not added
again until it is bought and goes missing again. A to-do entity that does
not exist is skipped quietly.

**D-178 Storage schema 9, export version 10 (Proposed).** Schema 9 adds
the `supply` table. Export version 10 adds the `supply` kind and
`household.shopping_days`. Version 9 and older files import unchanged
(no supplies, the default window).

## Phase 12: landlord depth (proposed by the Phase 12 build, 2026-11-28)

**D-179 Several properties: the property in view (Proposed).** Refines
D-01 and D-03. Each device remembers which property is in view (local, not
synced: two people can look at different houses), or "All properties". With
one property nothing changes and no switcher is shown. With two or more, a
switcher sits at the top of every screen; lists (Today, Things, rooms,
warranties, recalls, the master inventory, the shopping list, inspections,
links and reports) show the property in view, or every property with each
row named. Screens about one house (the home facts sheet, the house binder,
floor plans, the insurance inventory, the home questions, the starting
plan, adding a thing, stickers) ask "Which property?" while "All
properties" is in view instead of quietly using the first (the command
surface answers `choose_property`). Reminders always cover every property
and name the property after the room when there are several. Members and
roles stay household-wide; giving someone access to one property only is
D-187.

**D-180 Report and job links: how they work (Proposed).** Implements D-16
and D-23 for links. A link is 32 random bytes carried only in the URL
fragment of `https://<the household's sync server>/l/#…`, which browsers
never send. The page is a small static page served by the household's own
`housewright-server` (one page for every link, plain JavaScript, Web Crypto
only, a strict Content Security Policy): no app, no account, no install.
What the page shows (the manifest) is encrypted under a key from the link
secret; what is sent is encrypted to a P-256 key whose private half only
household devices hold, and tagged with a key from the link secret, so the
server can neither read nor forge it, and someone holding only the link
cannot read what others sent. The server keeps a hash of a token derived
from the link (to refuse strangers and enforce quotas), an expiry, and
ciphertext. Chosen over serving the page from the web app's build: one
origin, `connect-src 'self'`, nothing for the household to host. Full
design: SECURITY.md, "Phase 12: report links and job links".

**D-181 What arrives is untrusted and changes nothing by itself
(Proposed).** A report or job update is decrypted and checked on a
household device (size, tag, decryption, version, kind matches the link,
at most four photos), its text kept as plain text (controls and direction
overrides removed, capped), its photos decoded and saved again by the
household's device (no camera metadata), and shown as text only. It is a
"Problem report" in the inbox. "Make it a task" makes a one-off task (an
owner chosen, a contractor optional, due today for an emergency, in three
days for "soon", in two weeks otherwise, counted as a repair). Opening a
report tells the sender "Seen". Reports are fetched after every sync and on
"Check for new reports". Two devices importing the same report make one
record (its id comes from the link and the report's id).

**D-182 Replies, expiry, stopping and limits (Proposed).** The sender's
browser makes a reply secret per report and sends it inside the encrypted
report; the household's status changes and messages are encrypted to it,
and the page shows them when the link is opened again on that phone.
Report links run for a year by default (3 months to a year), job links 30
days (a week to 90 days), never more than 400 days; "Extend" renews.
"Stop this link" works at once on the household's devices and on the
server (retried when offline); a stopped link's page says "This link is no
longer active". Limits: 10 reports per link per day, 300 in all, 4 photos,
about 3 MB per report, 50 replies per report, per-address rate limits.
Proof-of-work is not built: the quotas bound one leaked link, and stopping
it ends it.

**D-183 Cost categories and the yearly report (Proposed).** Owner D-27.
Every completion's costs count as maintenance, a repair or an improvement:
said after Done ("Counts as"), otherwise the task's default (repairs for a
task made from a report), otherwise maintenance. Costs shows a year per
property by category and by contractor, and downloads that year as a CSV
(one row per job: date, property, category, task, thing, contractor, parts,
labour, contractor charges, other, total, currency, "recorded via link"),
with cells that cannot start a spreadsheet formula. The words are plain
and the screen says it is not tax advice; a mapping to US Schedule E lines
is Q-38.

**D-184 Contractor job links and confirmed completions (Proposed).** From a
task, "Send this job to a contractor" makes a job link that shows only
that task: its title, and only if ticked the room and thing and the steps,
plus a note and up to four photos the household picks (never one marked
sensitive), and what the task needs. The contractor can send notes, photos
and "The job is done". That arrives as a job update; "Confirm it is done"
records an ordinary completion by the confirming member, with the
contractor named, their notes and photos attached, and `via_link` set, shown
as "via Rivera Plumbing's link, confirmed by Ana". It is never applied
without that tap, and only once.

**D-185 Units (Proposed).** A property may list units (apartments in one
building), each with the rooms that are its own; rooms in no unit are
shared. A report link and an inspection can be for one unit (the room list
is that unit's rooms plus the shared ones). Tasks, things and costs stay
per property; costs per unit would need a unit on each task (D-188).

**D-186 Move-in and move-out inspections (Proposed).** An inspection is
per property (or unit): rooms from the property (or a starting set), each
with lines from the room's name (walls, floor, ceiling, windows, doors,
lights and outlets, smoke alarm, plus kitchen, bathroom, bedroom or laundry
lines), each line with a condition (good, fair, poor, damaged, not
applicable), a note and photos. People sign by name and date in the app,
and the PDF (typeset like the binder) has lines to sign by hand. A
move-out made "compared with" a move-in starts with the same rooms and
lines, and its PDF and screen list every changed line side by side, marking
those that got worse. One record, edited in place (concurrent edits of the
same inspection keep the later list of rooms).

**D-187 Per-property access: not built (Proposed for later).** Roles stay
household-wide (D-23). Letting a member or limited member see only some
properties needs a property list on the member and filters in every
command, and real protection needs per-property keys (like Q-10). Until
then a property manager who should see one house only belongs in a
separate household.

**D-188 Storage schema 10, export version 11 (Proposed).** Schema 10 adds
the `share_link`, `link_report`, `link_reply` (append-only) and
`inspection` tables. Export version 11 adds those kinds,
`property.units`, `task.contractor`, `task.cost_category`,
`completion.via_link` and `completion_detail.category`. Version 10 and
older files import unchanged. Exports contain link secrets and private
keys (marked sensitive), like every other household secret: whoever has
an export can open and answer the household's links (FILE-FORMAT.md).

**D-189 Link traffic cannot crowd out tenants or stop sync (Proposed;
from the Phase 12 security review, M1 and M2).** The server checks a
link's id and token before spending any rate-limit budget or reading a
report's body. Requests to unknown links or with wrong tokens draw only on
their own per-address and server-wide buckets; requests with a valid token
draw on per-address buckets only (each link already has its own quota of
10 a day and 300 in all). Link data has its own quota per household
(`--link-quota-mb`, default 256 MB), apart from the sync quota. Household
devices acknowledge a report only for outcomes every device would reach
(imported, already here, after a synced stop, refused for what it is), and
the server then drops its contents at once (the row stays so the sender can
read replies); never after a local failure (review pass 2, P1). Each link
also has its own ceiling of 120 page loads and reply reads a minute (P2).

**D-190 Link photos and sizes (Proposed; review M3 and L2).** Photos from
links are JPEG only (the page always sends JPEG from a canvas, so this
breaks nothing), at most 2048 px on a side checked from the header before
decoding, decoded with a 64 MB memory ceiling; anything else is dropped and
the report's text kept. The household's own photos are checked from the
header: at most 16384 px, 50 megapixels and 256 MB of decoded pixels. A
device counts each inbox item before importing it and skips (without
acknowledging) one whose import never finished twice. One size limit everywhere: 3.3 MB of ciphertext per
report and 2.5 MB per manifest on the server and the household; the page
keeps photos to 1.5 MB each and 2.4 MB together and refuses before sending
anything over 3.3 MB sealed, saying so plainly.

**D-191 Stopping a link is every device's job (Proposed; review L3).** The
stop (`revoked_at`) syncs; each household device sends it to the server
until the server has confirmed it to that device once (a device-local
mark; a link the server no longer knows counts as stopped). Refines D-182.

**D-192 Sensitive things stay out of job links (Proposed; review L1).** For
a task on a thing marked sensitive, a job link never names the thing or
says where it is, and no photo of a thing marked sensitive (or a photo
itself marked sensitive) can be included; the screen says why. Confirming a
contractor's "done" needs an update that says done, and a second
confirmation through the same link asks first ("only if the job was done
twice"). Refines D-184.

**D-193 What a job link for a sensitive thing still shows (Proposed;
review pass 2, P4).** Warn rather than block (DESIGN-PRINCIPLES: P9 and
"warn rather than block"): for a thing marked sensitive the job link leaves
out its name, where it is, its photos and the parts list (which can name
the model); the steps start unticked; the screen says, in the household's
own words, that the task's title (and the steps, if ticked) still go out as
written, and suggests renaming the task first. Refines D-192. Photos
attached to a sensitive home fact are refused like a sensitive thing's.

**D-194 Links that cannot be read, stops not yet on the server (Proposed;
review pass 3, Q1 to Q4).** A link whose saved secret or key cannot be
opened stops only its own reports, not everyone's; the Reports and Links
screens show a calm notice naming it ("Other links still work. Stop that
link and make a new one."). Server addresses are compared in one form. A
stopped link shows "Stopped here, not yet on the server" until the server
confirms, or "Stopped here, not on the server" with the old address when it
lives on a server the household no longer uses. Acknowledgements the server
did not take are sent again at the next check. A device passes over,
without acknowledging, a report received after its own copy of the link's
expiry, leaving it for a device with a newer record.

## Phase 11: hosting and paid extras (Owner, 2026-11-28)

The owner's answers to Q-03, Q-04, Q-28, Q-33 and Q-42, and the shape of
the hosted service. Implemented on branch `phase-11-hosting` (D-207 to
D-220 are the build's own proposals).

**D-195 Payments through a merchant of record (Owner, 2026-11-28).**
Paddle sells the plan, takes payment and handles US sales tax and VAT.
The code keeps billing behind a provider trait so Lemon Squeezy (or
another merchant of record) could be swapped in.

**D-196 Price (Owner, 2026-11-28).** Answers Q-03. Per household, not
per person or property: $5 a month or $50 a year, with 25 GB of storage.
Extra storage is sold in blocks (D-207).

**D-197 Sign-up by e-mail link, no password (Owner, 2026-11-28).** The
account only identifies who pays. The e-mail address and billing
records are kept apart from the household's encrypted space and linked
only by an opaque id (D-213).

**D-198 The extras in the first release (Owner, 2026-11-28).** E-mail
reminders, web push reminders (including a contentless "You have
something due" option), text-message reminders and AI label reading.
Each is opt-in per household under D-16, and the app shows exactly
what each one shares before it is switched on (D-214).

**D-199 When a household stops paying (Owner, 2026-11-28).** The server
copy goes read-only for 60 days. Devices keep working on their own
copies and the server offers a full download. Two warning e-mails, then
the encrypted copy is deleted.

**D-200 Allowances, never surprise bills (Owner, 2026-11-28).** Texts and
AI label readings are included up to monthly caps, with paid top-ups
(numbers in D-208). Past a cap the app falls back: reminders go by
e-mail or push, labels are typed. Nobody is ever charged for going over.

**D-201 The trial (Owner, 2026-11-28).** 30 days, no card, up to 2 GB.

**D-202 Where it runs (Owner, 2026-11-28).** One Hetzner server in the
US, with encrypted off-site backups to Backblaze B2 (D-219).

**D-203 The seller (Owner, 2026-11-28).** Answers Q-04. A business the
owner has or will form; the same entity publishes on the app stores. Until
it exists, code, receipts and legal pages use the placeholder
`{{SELLER_NAME}}` (and `{{SUPPORT_EMAIL}}`, `{{SELLER_ADDRESS}}`).

**D-204 The tenant page on hosting (Owner, 2026-11-28).** Answers Q-42.
The `/l/` page is published as a fixed, checkable, signed release. The
household app checks that the hosted copy matches (by hash, or by a
signature it trusts) and warns if it ever differs; hosted links are
offered only while it matches (D-216).

**D-205 Outside ratings (Owner, 2026-11-28).** Answers Q-28. Not now; the
look-up links of D-156 stay.

**D-206 Recall alerts on hosting (Owner, 2026-11-28).** Answers Q-33.
Included at no extra cost, from the server's feed (D-154); matching stays
on the device.

## Phase 11 build (proposed by the Phase 11 build, 2026-11-28)

**D-207 Storage blocks (Proposed).** Owner D-196 left the size and price
open. Proposed: blocks of 50 GB at $2 a month or $20 a year (following
the plan's own period, as Paddle needs), at most 20 per household
without asking. Hetzner volume storage costs about $2.40 per 50 GB a
month and B2 about $0.30 more, so the block about covers its cost at
first; the price leaves room to move to cheaper disks. Q-45.

**D-208 The allowances and top-ups (Proposed).** Implements D-200. A
paid plan includes 50 texts and 30 AI label readings a calendar month
(UTC); the trial includes 10 texts and 5 readings (enough to try, not
enough to farm). Top-ups: 100 texts for $3, 50 readings for $2, bought
through Paddle on paid plans only, kept until used. A confirmation code
sent by text counts as a text; a label reading counts only when it
worked. Past the cap: a text reminder goes to the same person's e-mail
address if they set one up, else their push destination, else nothing
(the device's own notification remains), and the month is marked so
the app can say so calmly. Q-46.

**D-209 Plan states (Proposed).** Implements D-199 and D-201. States:
`trial`, `active`, `past_due`, `read_only`, `deleted`. `past_due` (Paddle
retrying a failed payment) keeps full service: a card expiring is not
"stopped paying". Read-only starts when the trial ends unpaid or Paddle
reports the subscription cancelled or paused. While read-only: pulls,
downloads, removing devices and turning extras off still work; pushes,
new files, new links and replies are refused with a calm message;
extras stop; tenant reports to existing links are still accepted (a
lapse should never silence a tenant reporting a leak). The first warning
goes when read-only starts, the second seven days before deletion. One
trial per account (*superseded by D-262, 2026-11-29: one trial per
mailbox*): after a deletion the account stays and starts again
with a plan. Paying at any point before deletion restores everything.

**D-210 Default providers (Proposed).** Implements D-195 and D-198.
Postmark for e-mail (transactional only, no tracking pixels or link
rewriting, switched off in the request); Twilio for texts, through a
Messaging Service, US mobile numbers only for now (D-06; Q-49); Web
Push with VAPID, implemented here from RFC 8291 and RFC 8292 with the
same RustCrypto crates as the link encryption (the existing web push
crates pull in OpenSSL), checked against the RFC's own test vector;
Claude API for label reading (D-211). Each sits behind a trait with a
fake that records what would be sent, for tests and demos; the server
prints "TEST MODE" for every fake at start.

**D-211 AI label reading (Proposed).** Implements D-29 and D-198. The
server sends the one photo the person chose (JPEG, PNG or WebP, at
most 5 MB) to the Claude Messages API with a short fixed instruction
and a JSON schema (brand, model, serial, kind, date, short notes,
confidence), structured output, effort `low`, and Anthropic's
server-side refusal fallback. The model is `claude-opus-5-5`, the
reference default; at about one cent a photo, 30 a month cost about
30 cents per household. A much cheaper model would do for most labels
(Q-44). The result is returned as the same draft the on-device reader
gives (D-74) and the person corrects and confirms it. Neither the photo
nor the result is stored or logged by the server; the API key lives in
a file on the server, never in the repository.

**D-212 Signing in (Proposed).** Implements D-197. The app sends an
address; the answer and the e-mail are the same whether or not an
account exists (no enumeration), and no account is made until a
sign-in is confirmed. The e-mail holds a link (the token in the URL
fragment, never in a log) and an 8-character code. The link's page
shows a four-digit number that the app shows too, and confirms only on
a button press (mail scanners that open links sign nobody in; someone
else's sign-in request is easy to spot). Tokens, codes, poll secrets and
sessions are random, stored only as SHA-256 hashes, single use; links
and codes last 15 minutes, codes allow five tries, sessions 90 days.
Rate limits: 5 starts per address then one every two minutes, and 3 per
mailbox an hour (keyed by a hash of the address).

**D-213 What the operator can read lives in its own database
(Proposed).** Implements D-197. `accounts.db`, beside the unchanged
`housewright-server.db`, holds e-mail addresses, sign-in and session
hashes, plans, Paddle references, usage counts and what extras were
given. The household's encrypted space is joined to its plan only
through `households.space`. Both databases run with SQLite's
`secure_delete` in hosted mode and are checkpointed after a deletion, so
deleted rows do not linger in free pages; a test checks that no byte of
a deleted household's ciphertext is left in the data folder.

**D-214 Disclosure, and only what was disclosed (Proposed).** Implements
D-16 and D-198. The disclosure screens are written once, in Rust
(`crates/api/src/hosting.rs`), and carry a version; the server refuses
to switch an extra on for any other version, so a future extra that
shares more needs a new screen. Every extras request type refuses
unknown fields. Reminders are shared per person and per device: a
destination (e-mail, number or browser) belongs to the device that added
it, e-mail and text destinations are confirmed with a six-digit code
first, and titles are off unless ticked for that destination (the server
refuses a title for a destination set up without them). Each device
shares only its own person's reminders for the next 60 days, as due
times (and titles where chosen), and only when they change. Turning an
extra off (any owner) deletes every destination and reminder of it at
once; removing a destination deletes its reminders.

**D-215 Web push (Proposed).** Implements D-198. Subscriptions may point
only at known push services (Google, Mozilla, Apple, Microsoft), so the
server can never be made to fetch an arbitrary address. Contentless
means an empty push body: the service worker shows "You have something
due". With titles, the title is encrypted for that browser (RFC 8291)
before it leaves the server. A browser that unsubscribed (HTTP 404/410)
is forgotten. The Android app does not offer push: it already schedules
its own notifications (D-62).

**D-216 The tenant page release (Proposed).** Implements D-204. The page
has no build step, so its release is its bytes: a manifest of the
SHA-256 of each file and of the exact Content Security Policy header,
hashed into one digest, optionally signed with an Ed25519 key kept
offline by the owner (`housewright-server release-key`, `page-release
--sign-key`). Both the server and every household app compile the same
files in, so an app knows its own release's digest without trusting
anyone. The app fetches the served files and `/l/release.json` and
accepts the page if it is byte for byte its own release, or a newer
release signed by a key compiled into the app
(`TRUSTED_RELEASE_KEYS`, empty until the owner makes one). It checks
before every new link on a hosted server and about daily during sync; if
the page differs, new links are refused and the Links screen says so.
Self-hosted servers are the household's own and are not checked.

**D-217 The full download (Proposed).** Implements D-199. "Download
everything" offers two things: the app's readable backup (D-73) from the
device, and the server's encrypted copy, as a plain tar file (rosters,
envelopes, anchor, device keys, batches, file copies), streamed from a
one-time address that a household device asks for with a signed request
(browsers cannot sign). `housewright-server import-archive` loads it
into a self-hosted server, and the household's devices carry on there
by changing only the server address. Links are left out.

**D-218 Cancelling and deleting (Proposed).** Implements the owner's
"cancelling must be as easy as signing up". Cancel is one button and
one confirmation, with no questions or offers; the plan runs to the end
of the paid period and can be resumed until then. "Manage billing" opens
Paddle's own portal. Deleting the account needs the address typed again,
cancels the subscription immediately (if the payment service cannot be
reached nothing is deleted, so nobody is billed for a deleted account),
then deletes the household's encrypted copy, everything extras were
given, the sessions and the account. Stopping sync on a device keeps its
hosting sign-in so the payer can still cancel or delete from it.

**D-219 The hosted deployment (Proposed).** Implements D-202. One Hetzner
Cloud server (Ashburn or Hillsboro) set up by `deploy/hosted/cloud-init.yaml`:
the server under systemd with secrets as systemd credentials, Caddy for
TLS, nftables allowing only 22 (from an address the owner sets), 80 and
443, and a daily restic backup of a consistent snapshot
(`housewright-server snapshot`) and `blobs/` to Backblaze B2, encrypted by
restic, kept 7 daily, 4 weekly and 3 monthly copies (so a deleted
household is gone from backups within about 90 days; Q-48). No
Terraform: the owner creates the server in Hetzner's console with the
cloud-init file (docs/GO-LIVE.md).

**D-220 The hosting address in the app (Proposed).** Set at build time
(`VITE_HOSTING_URL`); until the owner has a domain it is the placeholder
`https://hosting.housewright.example`. Settings, Sync has a small
"Hosting address" field for testers. Hosting is one of three equal
choices on the Sync screen (hosting, your own server, this device only);
nothing in the app pushes people towards paying.

## Phase 11 security review fixes (proposed 2026-11-28)

From the independent review in
[security-reviews/2026-11-28-phase11-review.md](security-reviews/2026-11-28-phase11-review.md)
(its "Fixes" section maps every finding to its fix and test).

**D-221 Texts and AI label reading come with a paid plan (Proposed;
review H2).** Supersedes D-208's trial allowance (10 texts, 5 readings):
the trial has e-mail and push reminders only. A trial costs nothing but an
e-mail address, so anything in it that costs money per use could be
farmed with throwaway addresses. Changes a Proposed decision; the Owner
decisions D-200 and D-201 stand.

**D-222 US numbers only, and service-wide daily ceilings (Proposed;
review H2).** Refines D-210. Texts go only to area codes of the 50 states
and DC (an allow-list in `crates/server/src/hosted/nanp.rs`, checked
against the Canadian, Caribbean, territory and non-geographic codes);
territories wait for Q-49. The whole service sends at most
`[limits] daily_texts` texts and `daily_labels` AI readings a UTC day
(2,000 and 1,000 by default); past a ceiling texts fall back to e-mail or
push and label reading asks to type, as at a household's cap (D-200).
Allowances and ceilings are reserved before the provider is called and
given back if it fails, so concurrent requests cannot overspend.
Provider-side spend limits and Twilio's US-only geo-permissions are go-live
steps.

**D-223 What a payment grants (Proposed; review M2, L3).** Checkouts are
created by the server, which records each one's transaction id and what
it is for. A subscription event is applied to the household that already
has that subscription, else to the household whose checkout created it;
the event's custom data never decides. It grants the plan only if its
items hold exactly one of the plan prices (month or year); storage blocks
only from the block price of the same period; top-ups only for a top-up
checkout the server made. A Paddle `trialing` subscription is not paid. A
second subscription for an already-paid household, or one for a deleted
account, is cancelled at once; anything else unexpected is ignored and
written to `billing_flags` for the operator. Cancelling and deleting ask
Paddle when its answer disagrees with the server's record, so a stale
record never blocks either.

**D-224 Codes cannot be used to message strangers (Proposed; review M3).**
A confirmation code goes to one address or number at most 3 times a UTC
day, a household may add at most 10 reminder addresses a day (removed ones
count), and the service sends at most `daily_code_mail` code e-mails a
day. The counters live in `accounts.db` (keyed by a hash of the address),
so removing and re-adding does not reset them.

**D-225 Signing in: the number is typed, never printed (Proposed; review
M4, M5).** Refines D-212. The app shows four digits; the e-mailed page
asks for them, and the e-mail never contains them, so only the person
holding the device that asked can finish a link sign-in. Three wrong
numbers, or "This was not me", end the sign-in at once. A mailbox may have
at most three unused, unexpired links waiting (counted in `accounts.db`,
so it cannot be evicted; a used or expired link stops counting). Sign-in
has no service-wide ceiling (a few addresses must not lock everyone out);
per address (IPv6 per /64) and per mailbox limits remain. Creating a
hosted household spends a rate-limit budget only for a wrong claim.

**D-226 What the app will open, and the web app's CSP (Proposed; review
H1).** The app opens only `https:`, `mailto:` and `tel:` links (and plain
`http:` to this computer, for test servers); a server-supplied address
must also be the hosting server's own origin or a Paddle checkout or
portal host (plus `HW_OPEN_HOSTS`, set at build time for the seller's
payment-link domain). The web build carries a strict Content Security
Policy (own scripts only, WebAssembly allowed, no inline script, no
plugins); the Tauri policy gains `script-src 'self'`, `object-src
'none'`, `base-uri 'none'` and `form-action 'none'`. Plain-http links from
data (a manufacturer page without https) are no longer opened.

**D-227 Backups are append-only from the server (Proposed; review L5,
N7).** Refines D-219. The server's B2 key cannot delete; the backup unit
never prunes; old snapshots are removed monthly from the owner's machine
with a separate key. The restic password is an offline secret too. The
snapshot is written with `UMask=0077`.

**D-228 Tenant page releases are numbered, and unchecked means no link
(Proposed; review L1, N5).** Refines D-216. Each release has a number,
signed with its digest; an app never accepts a signed release older than
the page it was built with or than the newest it has accepted. A server is
treated as hosted once it has ever said so, or when it is the app's own
hosting address; the page is checked before every link on every server,
and on a hosted server (or one that cannot be asked) a page that differs
or cannot be fetched means no link. Push endpoints are parsed with a real
URL parser and checked again at send time (review M1); reminders are taken
only 61 days ahead (review N2); usage counts and sent reminders are pruned
on schedule (review L2).

**D-229 Review pass 2 fixes (Proposed, 2026-11-28).** Refines D-209,
D-224, D-225, D-220, D-227 and D-228.
(1) A household whose server copy was deleted can pay again: the payment
is applied like a return from read-only and the household starts a
fresh, empty space (never cancelled; the "duplicate" rule applies only to
an already-paid household).
(2) Sign-in links are limited per mailbox *and source* (an IPv4 address
or IPv6 /64): each source keeps at most three waiting links, a new start
replaces that source's oldest instead of being refused, and one source
causes at most four e-mails an hour to a mailbox; so other people's
traffic can never take a person's own link or slot.
(3) Confirmation codes: 3 a day per (address, household), 10 a day per
address in all, and trials share a smaller part of the service's daily
code e-mails (`daily_code_mail_trial`, 500 of 5,000); counters are given
back when a code is refused or not sent.
(4) The hosting address is one build setting (`HW_HOSTING_URL`, also read
as `VITE_HOSTING_URL`); both builds stop if the two disagree.
(5) Backups: restic must delete its own lock files, so the server's B2
key has `deleteFiles`, and the protection is the bucket's Object Lock
(6-day compliance retention); prune runs off the server after the lock
passes, without repacking. To be verified with one real backup run.
(6) The tenant page's release minimum is kept per server address; an
older genuine page pauses links on that server only, with a calm notice
and a "Trust this server's page again" action after a confirmation.
Release numbers must never go down, and a new key does not reset them.

**D-230 Backups: an owner's copy the server can never reach (Proposed,
2026-11-29; review pass 3, Q2).** Supersedes D-227 and point (5) of D-229.
Object Lock with a default retention protects each file version only for
its first days, while restic keeps using old packs, `config` and `keys/`
for ever, so a key on the server that can delete can still ruin the
repository after the lock passes. So the server keeps a normal working
repository (it deletes lock files and prunes) in Backblaze account 1, and
**B2 cross-account replication** copies every file into a bucket in a
separate Backblaze account 2 that only the owner can sign in to, with
Object Lock (30 days, compliance) and "keep all versions". No account 2
key ever goes on the server. Chosen because it is set up once in a web
console and nothing has to keep running; the alternatives, documented in
GO-LIVE, are a weekly `restic copy` from the owner's computer, or
`rest-server --append-only` on a second machine. The owner's copy is never
pruned and is replaced yearly. Needs one real run before go-live,
including deleting versions older than the retention window with the
server's key and restoring from the owner's copy.

**D-231 Review pass 3: sign-in mail ceilings, own address, trust again
(Proposed, 2026-11-29).** Refines D-225, D-229 (2), (3) and (6).
(1) Sign-in e-mails are capped per mailbox and network (IPv6 /48, IPv4
/24; 4 an hour), per mailbox in all (10 an hour, 30 a day) and for the
service (`daily_signin_mail`, 50,000 a day, with an ALERT log line); past
any cap the link is still made, without mail, and the app tells the
person to use an earlier e-mail's link or code or try later. Link slots
stay per source (an IPv4 address or IPv6 /64), so nobody can cancel
anyone else's link. During a flood a person may wait for the hour to turn
for a fresh e-mail; sessions keep working, and cancelling is also possible
in Paddle's portal or by writing to support.
(2) The paying account's own sign-in address is exempt from the
per-address code total, so other households cannot use it up for its
owner; strangers' addresses can still be held for a day by several
households (bounded by the trials' share), accepted.
(3) "Trust this server's page again" shows the release served and the one
seen, says that Housewright support will never ask for it, resets only
down to the release being served, and is refused below the app's own
release.

**D-232 How long the owner's copy keeps things, and proving it works
(Proposed, 2026-11-29; review pass 4, R2 and R3).** Refines D-230.
Account 1 deletes hidden versions after a day; account 2's lifecycle
deletes versions 270 days after they are hidden, never current ones.
Because restic's pruning hides packs in account 1 and replication carries
the hide across, account 2 forgets what the working repository forgot,
about 9 months later, so a deleted household is gone from every copy
within about 13 months without anyone remembering a yearly task (if
rehearsal shows hides are not replicated, a yearly bucket replacement
takes its place). The server's key has exactly `listBuckets`,
`listFiles`, `readFiles`, `writeFiles`, `deleteFiles`, so it cannot touch
replication, lifecycle or retention. Before go-live six rehearsals must
pass (a backup; Object Lock on a replicated file; a deletion attack; an
overwrite attack followed by a point-in-time restore from account 2 with
`rclone --b2-version-at`; a hide attack and unhide; the key's limits), and
a staleness alert (a B2 event notification to a dead-man's-switch service)
must e-mail the owner when account 2 receives nothing for 2 days.

## Phase 10: iOS (proposed by the Phase 10 build, 2026-11-29)

The owner has no Mac and no paid Apple developer account yet, so this
phase builds and tests on GitHub's macOS runners, in the iOS Simulator,
with nothing signed. What waits on the owner is in
[IOS-RELEASE.md](IOS-RELEASE.md).

**D-233 Swift for iOS native code, only in the plugins' `ios/` folders
(Proposed; needs the owner's confirmation, Q-56).** iOS native code has to
be Swift: Tauri's iOS plugins are Swift packages, and the notification,
Quick Look, share sheet and background task APIs are Apple frameworks.
The owner has been told and accepts it; this entry records the rule, the
way D-117 does for Python. Swift is allowed only (1) in a Tauri plugin's
`ios/` folder, today only `app/src-tauri/plugins/reminders/ios/`, and only
for what strictly needs native iOS; and (2) in the Simulator smoke test,
`app/src-tauri/ios-uitests/`, which drives the app from outside and ships
in nothing. Every Housewright rule stays in Rust: the Swift code asks the
core for the reminder plan, records Done through the same command surface
the interface uses (D-63), and decides nothing about what to remind or
when. The few choices it does make (which of the plan's reminders fit
iOS's limit, what a tapped button means, which links may leave the app)
mirror the Kotlin code's, and sit in a Foundation-only package
(`ios/RemindersCore`) with unit tests. No other Apple language
(Objective-C, SwiftUI app code) is added; the Objective-C `main.mm` in the
generated project is Tauri's and is not edited.

**D-234 Reminders on iOS (Proposed).** The iOS twin of D-62, in the same
custom plugin, using `UNUserNotificationCenter`.
- The plan comes from the core (`reminder_plan`); the Swift side turns
  each entry into a local notification at that moment (a calendar trigger,
  so a changed clock still fires it on time; a few-second timer for a
  test reminder).
- Notifications carry **Done** and **Reschedule**. Done runs in the
  background without opening the app: iOS wakes the app if it is not
  running, the notification delegate records the completion through the
  core over a C bridge (`app/src-tauri/src/ios.rs`), removes the task's
  delivered notifications and re-plans (P1). Reschedule opens the app at
  the reschedule choices (P6, P7), exactly as on Android. A notice
  (warranty, licence) has no buttons; tapping it opens what it is about.
  Notifications also show while the app is open, as on Android. No badge
  number is ever set (P10).
- A **test reminder** carries a test flag; its Done records nothing.
- **Permission** is asked only from Settings ("Allow reminders", "Try a
  reminder now"), never at launch. Planning never prompts.
- **The 64 limit.** iOS keeps at most 64 pending local notifications per
  app and silently drops the rest. The core already caps its plan at 64
  over 60 days (D-62's horizon); the plugin hands iOS only the nearest 62
  and keeps two free (a test reminder, one spare). The plan is refilled
  whenever the app runs (start, return to the app, a Done, a clock or
  time zone change) and from a background app refresh that iOS runs when
  it chooses, which also runs the daily recall check while recalls are on
  (D-154), as Android's daily alarm does. iOS has no boot receiver and
  needs none: pending notifications survive a restart and an app update.
- **Limits, said plainly.** If the person does not open the app for about
  two months and iOS never grants a background refresh, reminders past
  the ones already handed over do not arrive (the same horizon Android
  has). Swiping the app away does not cancel notifications on iOS (unlike
  Android's force-stop), but it stops background refresh until the app is
  opened again. Settings says: "Your iPhone holds the next few weeks of
  reminders at a time; opening Housewright now and then tops them up."
- Done works on a locked phone after it has been unlocked once since
  starting, because the database keeps iOS's default file protection
  ("until first unlock").

**D-235 Storage on iOS (Proposed).** The database and its photos and
documents (D-71) live in the app's sandbox, in
`Application Support/app.housewright/`, beside each other as on Android.
The Swift side tells the core this path before anything runs, so the
interface's commands and the notification delegate open the same file.
Files the phone opens or shares (PDFs, backups) are written to
`Library/Caches/app.housewright/shared/`, as on Android. As built, the
folder is included in the phone's own backup (iCloud or a computer), like
any app's data, so moving to a new iPhone keeps the household; whether to
exclude it is Q-57.

**D-236 How the iOS project is made and built (Proposed).** The Xcode
project (`app/src-tauri/gen/apple`) is generated once by `cargo tauri ios
init` on a macOS CI runner and committed, as `gen/android` is. We chose
this over writing the files by hand because the generated project then
matches the Tauri version exactly and can be regenerated the same way
(delete the folder; the CI job regenerates it and uploads it as the
`ios-gen-apple` artifact). Everything Housewright adds lives outside the
generated folder so regenerating never loses it: `app/src-tauri/Info.ios.plist`
(merged into the project's `Info.plist` at every build: display name,
camera and photo usage text, the `housewright` URL scheme, background
refresh) and `bundle.iOS` in `tauri.conf.json`. Bundle id `app.housewright`
(the Tauri identifier), display name "Housewright", minimum iOS 16.4 (the
interface is built for ES2022; 16.4 runs on every iPhone that 16.0 does).
Signing settings stay empty: no team is committed; the owner's team id
goes in the `APPLE_DEVELOPMENT_TEAM` secret or `bundle.iOS.developmentTeam`
later (`{{APPLE_TEAM_ID}}` in the docs). Simulator builds are unsigned
(`cargo tauri ios build --target aarch64-sim --debug --no-sign`).

**D-237 Links on iOS (Proposed).** Stickers keep the custom scheme
`housewright://item/<id>` (D-30), registered in `Info.ios.plist`; the
Camera app opens it. Rust passes the opened link to the plugin, which
checks it as Android does (scheme, host, a 36-character id) and reports it
through `pending`. No universal links (associated domains): they need the
paid account's entitlement and a domain, and printed stickers do not use
one. Links that leave the app follow the safe-link rules (security review
H1) and then the plugin's own check: only `tel:` (iOS shows the number and
asks before calling), `mailto:` and `https:` (plus `http:` to this device,
for a local test server) go to `UIApplication.open`.

**D-238 Push on iOS (Proposed; blocked on the owner).** The iOS app does
not need push for reminders: it schedules its own (D-234), as Android
does (D-215). Web push already covers Safari on iOS 16.4 and later for
the web app added to the home screen, through Apple's web push service,
which D-215 allows. Push to the native app would need APNs, which needs
the paid account (a key and the `aps-environment` entitlement); nothing
in Housewright needs it today. Q-59 asks whether it is wanted at all.

**D-239 iOS checks in CI (Proposed).** An `ios` job on GitHub's macOS
runner, on every push and pull request (free for public repositories):
the Swift unit tests (`swift test` in `ios/RemindersCore`); the core and
API Rust tests on macOS; clippy for `aarch64-apple-ios-sim` with `-D
warnings`; an unsigned Simulator build; then a smoke test in a booted
iPhone Simulator. The smoke test is an XCUITest bundle in its own small
project (`app/src-tauri/ios-uitests`, generated with XcodeGen) that drives
the installed app by bundle id: first run, all ten home questions skipped,
the starting plan, Today, Settings, the system's notification prompt, the
count of reminders iOS holds (read back from the notification centre's
pending requests), a test reminder arriving with Done and Reschedule after
the app is sent home, a sticker link from cold and from the
background, and the binder opening in Quick Look. Screenshots and the app's log are uploaded as the
`ios-screenshots` artifact, and the result bundle as `ios-smoke-xcresult`.

**D-240 Photos, files and sync on iOS (Proposed).** Nothing new in Rust.
Photos and label photos come through the WebView's file inputs, which
open iOS's own camera or photo picker (the usage texts are in
`Info.ios.plist`); label reading and QR reading run on the device in the
core (D-74), compiled in as on Android. PDFs (the binder, inspections,
sticker sheets, manuals) open in Quick Look, which has its own share and
print button; backups and sticker sheets go to the share sheet (Files,
AirDrop, Mail). Sync and hosting sign-in use the core's own HTTPS (ureq
with rustls, D-96), which App Transport Security does not touch; the
hosting sign-in number is typed, so no mail link has to reach the app.
Buying hosting opens the web checkout in Safari, which App Review may not
accept as is (Q-58).

## Security review fixes (proposed 2026-11-29)

From the full review before store release
([security-reviews/2026-11-29-full-review.md](security-reviews/2026-11-29-full-review.md)).
What each fix stream changed, and how it was tested, is in
[security-reviews/2026-11-29-fixes/](security-reviews/2026-11-29-fixes/).
A plain bug fix has no entry here; an entry is made where a new limit, a
new rule, a changed format or a behaviour people will notice was chosen.
Every entry is *Proposed* except D-296, which the owner decided on
2026-11-29. Each entry ends with the finding ids it answers. The numbers in
the entries are the ones the fix streams chose; none was checked against
real use yet beyond what the notes say.

### Device keys at rest (SH-1)

**D-304 The sync secrets are sealed in the database under a device-local key
(Proposed; SH-1).** The device secret, the key chain and the hosting session
and pending sign-in are stored as `hwdk1:` followed by a sealed value
(XChaCha20-Poly1305), with the key's name in the associated data so a sealed
value cannot be moved to another key. Counters, hashes, ids, saved batches
(already sealed under the household keys) and the signed device list stay as
they are. Values from earlier builds are sealed on first start, and the plain
bytes are wiped from the file and its log. The household's own data is not
touched by this (Q-57).

**D-305 Where the device-local key lives (Proposed; SH-1).** Android: a
random 32-byte key wrapped by a non-exportable Keystore key (StrongBox when
present, no user authentication so reminders work on a locked phone), the
wrapped bytes in the app's no-backup folder. iOS: a Keychain item readable
after the first unlock and only on this device, never in iCloud Keychain or a
restore onto another phone; the data folder is set to "complete until first
user authentication", in code, not by entitlement, which would need a signing
step. Desktop: a 0600 file beside the database (one code path, not a backup
defence).

**D-306 "No key right now" is not "a key that does not open it" (Proposed;
SH-1).** If the platform cannot give a key now (Keystore error, launch before
first unlock, the bridge or CLI), nothing is changed, sync is paused and the
screen says so; it carries on when the key arrives. A new key is made only
when the platform knows there is none (Android: no wrapped file, or its
Keystore key is gone; iOS: item not found). Only a key that is given and does
not open the sealed values means the database is a copy. The web view cannot
send a key; only the shell's native command can.

**D-307 A restored or transferred copy keeps its data and loses its identity
(Proposed; SH-1).** Records, photos and history stay and work offline; the
sealed values and sync settings are removed, as "stop syncing" does, with a
small note so the app says once, on Today and in Settings, that this phone's
copy came from a backup or another phone and must be added as a new device.
The steps: remove the old phone if lost, make a full backup of anything
changed since the restore, remove Housewright and install it again, join (or
restore with the recovery key). Whether this can be made easier is Q-77.

**D-308 The Home Assistant bridge and the CLI get no device key; the web
build is unchanged (Proposed; SH-1).** A key file beside their database would
sit in the same folder and the same backups, and would only add a way to lose
the pairing. The web build cannot protect a key from script in its own page.
They keep the stored form as before and read sealed values only if a key is
handed to them (it is not, so they pause rather than guess).

**D-309 Android backup rules keep the data in and the keys out (Proposed;
SH-1).** `data_extraction_rules.xml` (API 31 and up) and `backup_rules.xml`
(API 23 to 30), both named in the manifest, leave out `no_backup/` (the
wrapped key), `app_webview/`, `cache/`, `code_cache/` and the launch-token
preferences (made again on a new phone). The database and `files/blobs/` stay
in, as before, until Q-57 is answered.

### Sync protocol and client

**D-241 One spelling for every byte string, and sorted removal lists
(Proposed; CR-1, CR-5).** Hexadecimal is read only as lowercase `0-9a-f`:
a capital letter or a leading `+` is refused everywhere (ids, batch ids,
the `prev` of a batch, link ids, request nonces, roster hashes, the
history head). A roster's `removed` list must be sorted by device id with
no repeats, and each new version's list must be the previous one plus the
devices removed in that version. Why: a repeated "removed" entry could
freeze the device list for good, and two spellings of one value let a
server change a signed field without breaking the signature. A roster
version whose list is not sorted is now refused; honest code always sorts.
Also affects payment webhooks: the `h1=` signature must now be lowercase
hex (Paddle sends lowercase).

**D-242 A second signature only where it is needed (Proposed; CR-4).** The
first roster version carries no co-signature, and a later version carries
one only when it removes an owner's device or the recovery identity (where
it is still required). Why: the co-signature is part of a version's hash,
so an unneeded one could be attached by a server to make honest devices
disagree about the hash.

**D-243 Long dashes in typed codes are read as dashes (Proposed; CR-6).**
Phones and word processors turn "-" into longer dashes (U+2010 to U+2015,
the minus sign U+2212, the wide hyphen U+FF0D). The recovery key and the
pairing code read these, and spaces, as separators; any other character
that is not plain ASCII is refused. Why: a person copying the key from a
note will get such dashes without noticing, and the old code crashed on
one.

**D-244 Reminder consent lives on the device (Proposed; SY-2).** A device
sends reminders only to addresses that this device added (or whose extra
it switched on) and that the server still lists, and takes "include
titles" from its own record, never from the server. The server's list can
only reduce what is sent. Adding an address on a device counts as
switching its extra on there. Consequence people will notice: a device
restored from the recovery key, paired again, or set up again after "Stop
syncing" sends no reminders to any address until the person adds the
address again on that device. Open: Q-69 (titles of sensitive things).

**D-245 Every loop the server can drive has an end, and sync runs in short
steps (Proposed; SY-1).** Pull pages: at most 1000 per sync, batch numbers
must rise, a page that says "more" and holds nothing is an error, one
"server restored" reset per sync. Chain-head missing numbers: 1000. File
copies per file: 32. A removed device's chain: 256 fetches per sync. Gap
filling: 64 fetches per call. Roster and key fetches caused by batches: 16
per sync. Time: stop at the next clean point after 5 minutes, and send no
request after 10. Stopping early is not an error: the sync reports
"unfinished" and carries on from the saved place next time. The app runs
a sync as a loop of steps of at most 4 requests (`sync_step`), freeing
the lock between steps so "Stop syncing" and every other button answer
at once; the loop ends after 1000 steps or 5 minutes. Why: a hostile
server could keep the app's one lock busy for ever. Finishing a join or a
restore still runs one whole first sync (bounded by the 5 and 10 minutes),
so a hostile server can make that one screen wait up to 10 minutes.

**D-246 Sync requests never follow a redirect (Proposed; SY-6, SH-3).** A
redirect answer becomes the error `redirect` ("check the server address"),
and the native transport refuses any address that is not `https://` or
plain `http://` to this device. A server behind a proxy that redirects
(http to https, a trailing slash) fails until the person types the final
address. The web build cannot stop its browser following redirects.

**D-247 A size limit per kind of answer (Proposed; SY-9).** Small answers
(health, chain head, file lists, plans, extras, devices, acknowledgements,
account requests) 1 MiB; pull pages, one batch, roster lists, keys,
invitations, recovery 9 MiB; one file 26 MiB plus 8 KiB; a tenant page file
or a recall feed page 4 MiB; a public download 32 MiB. A larger answer is an
error shown as "can't reach the server". Why: every answer was read into
memory up to 64 MB.

**D-248 Held batches are bounded, and the founder's history waits for its
proof (Proposed; SY-4, SY-5).** A device's batches ahead of its chain are
held only up to 64 numbers ahead, within 32 MB per device and 64 MB in all;
a removed device keeps at most two candidates per number; a removed device's
held batches are deleted. The highest number seen is remembered and the gap
counts as open until the chain reaches it, so an honest server that lost
more than 64 batches still recovers, 64 fetches at a time. The founding
device's history is held and applied only when the chain back from the
genesis roster's history head is complete (about 160 MB of history is the
most that completes in one go; no real household is near that).

**D-249 Words from the server or a member are never shown as app
messages (Proposed; SY-7).** Each server error code has a fixed sentence;
an unknown code shows only "(code: ...)", and a code is kept only if it is
1 to 32 letters a-z and underscores. A response that does not parse says so
without quoting the server. Device names from the roster and the joiner's
name are shown as one clean line of at most 64 characters (no control or
direction-changing characters). Some honest messages are replaced by
slightly more general sentences.

**D-250 "Stop syncing" keeps the tenant page safety floor (Proposed;
SY-12).** Stopping sync or deleting a hosting account keeps the newest
tenant page release accepted from each server and the "this server is
hosted" mark; everything else goes. Why: otherwise stopping and starting
again forgot the floor that stops a server serving an older page.

**D-251 A new device adopts the household its invitation names (Proposed;
CO-1).** The invitation (the sealed offer) and the recovery anchor each
carry an optional household id, sealed so the server cannot change it. A
joining or restoring device adopts that household. Without the id (an offer
or anchor from before), it falls back to the household whose first
operation sorts earliest, then the lowest id. A household restored from an
anchor made before this change falls back until an owner makes a new
recovery key. Why: a hostile member could plant a forged household record
and steer a new device into it.

### Server

**D-252 A running storage total, and at most 64 batches per push
(Proposed; SV-1).** The server keeps each household's byte total in a table
the database itself updates (triggers), so the total cannot drift and no
push recounts the household. A push over 64 batches is refused (`413
too_many_batches`); the app sends one batch per push, so no honest client
meets it. The database lock is no longer held while a body is hashed, a
signature checked or a file written. Why: one upload into a big household
stopped the whole server for tens of seconds.

**D-253 Timeouts, connection limits and a check before the body (Proposed;
SV-3, SV-2).** Header read 15 s; first request on a connection 15 s; a body
that stalls for 30 s is cut (the timer restarts with each piece, so a slow
but moving upload lives); whole request 5 minutes (1 hour for files), then
`408`. At most 64 requests with a body at once (8 for file uploads), else
`503 busy` with `Retry-After: 5`; a request with no body never needs a slot.
Flags `--max-bodies` and `--max-uploads`. Every household route checks the
signature headers, the clock and the device before the body is read, and
only a valid signature learns that a device was removed. Creating a hosted
household checks the claim before reading the roster. A real claim holder
whose address made five wrong claims in the last hour waits about 12
minutes per attempt. `LimitNOFILE=65536` in the service file.

**D-254 Junk spends its own budget, never the real one (Proposed; SV-4).**
Pairing: an unknown or expired invitation spends `pair-bad` (30 then 10 a
minute per address, 300 then 100 in all); a real one spends the address's
30 a minute and the invitation's own 120 a minute, with no server-wide
ceiling. Recovery: a failed signature spends `recovery-bad` (10 then 5 a
minute per address, 100 then 50 in all); a valid one spends 10 a minute per
address. Creating a household on a server with a token: only a wrong token
spends `create`. With open registration every attempt still does. Looking up
an invitation no longer writes to the database.

**D-255 The client address is believed only from a trusted proxy (Proposed;
SV-5).** `X-Forwarded-For` counts only with `--behind-proxy` and only when
the connection comes from this machine or from a `--trusted-proxy` range
(`HW_TRUSTED_PROXY`); the last entry of the last header line is used, and it
must be an address. The Docker image trusts 172.16.0.0/12, so the documented
recipe (a proxy on the host, port published on 127.0.0.1) keeps working. A
self-hoster with a proxy elsewhere must name it, or every limit sees only the
proxy.

**D-256 Protective headers on every answer; a recall too large to serve is
passed over (Proposed; SV-6, SV-8).** Every answer carries
`X-Content-Type-Options: nosniff`; `X-Frame-Options: DENY` and a closed
`Content-Security-Policy` unless the answer sets its own (the link page and
hosting's pages keep theirs). A recall whose JSON is over 512 KB is refused
when stored and passed over if already stored, and a feed page always holds
at least one recall.

**D-257 Open registration refuses other web origins (Proposed; SV-7).** On
a server with open registration (no token, not hosted), a browser page from
an origin not named in `--app-origin` (`HW_APP_ORIGIN`) gets no permission to
create a household. The desktop and phone apps and every server with a token
are unaffected; the browser web app can create a household on an
open-registration server only if its origin is named.

### Hosted service

**D-258 Payment notices: signature first, lost ones recovered (Proposed;
HO-1).** A signed notice is never rate limited; only a failed one spends
`webhook-bad` (30 then 10 a minute per address). A refusal logs an `ALERT`,
at most 50 a day. A notice for a subscription the server has no record of
makes it ask Paddle for that subscription's transactions and match them to
its own checkouts. Once a UTC day the server asks Paddle about every
monthly or yearly checkout of the last 7 days whose household still has no
subscription (at most 200 a day) and applies what it finds like a
notice, with an `ALERT`. These Paddle calls are written from the
documentation and have never run against Paddle.

**D-259 Server-copy downloads: four at once, 60 seconds without progress
(Proposed; HO-2, HO-8).** At most 4 downloads at once service-wide and one
per household, else `503 busy` (the ticket stays valid); a reader that takes
nothing for 60 seconds ends the download. A real ticket spends nothing; a
wrong one spends `archive-bad` (30 then 10 a minute per address, 300 then
100 in all).

**D-260 Fair reminder sending and hard caps (Proposed; HO-3).** At most 5
due reminders per household per minute's round (500 in all, then by due
time). A reminder more than 10 minutes in the past is refused (`400`);
reminder uploads are limited per destination (20, then 2 a minute). Daily
caps: 50 sends per destination, 200 per household (past them that day's
reminders are dropped). Service-wide daily ceilings: 20,000 e-mails
(fallbacks from texts count) and 100,000 push messages; at a ceiling an
`ALERT` is logged once a day and reminders wait unsent (the 6-hour stale
rule still applies). A full round logs an `ALERT` once a day. Owner numbers
(price, trial, quota, monthly caps, 60 days read-only) are untouched.

**D-261 A household has one payment customer, fixed at the first checkout
(Proposed; HO-4).** The server makes (or finds) the customer at the payment
service from the account's verified e-mail, stores it and names it on every
checkout; a checkout without one is refused. An event can never replace the
stored customer (the rest of the event applies and an `ALERT` is logged).
"Manage billing" opens only the subscription's own payment-method page, and
answers `409` without a paid subscription. The Paddle calls have never run.
Open: Q-66.

**D-262 One free trial per mailbox, a daily limit on new trials, and a
disk watermark (Proposed; HO-5).** Supersedes D-209's "one trial per
account" (the trial length, 2 GB and the other Owner numbers stand). A
mailbox's trial is remembered as a keyed hash, also after the account is
deleted: signing in again makes a household with no trial (`402 plan_needed`,
"This e-mail address has already had a free trial") and the account can pay.
At most 300 new trials a UTC day, then `503 trials_paused`. Below 10 GB free
disk, trial households can no longer add data; below 2 GB nobody can (`507
server_full`; the device keeps the change and sends it later). Open: Q-73.

**D-263 Strict e-mail addresses and one key per mailbox (Proposed; HO-6).**
Only plain addresses are accepted (no quotes, comments, spaces or
non-ASCII local parts; international domains become `xn--`). For counting
limits, the `+tag` is dropped and, for gmail.com and googlemail.com, so are
the dots. The mailbox key is used for sign-in mail counters, reminder code
counters, wrong codes and trials; it is never mailed.

**D-264 Sign-in mail per network, and sign-in routes only for the app and
its pages (Proposed; HO-7).** Each network (IPv6 /48, IPv4 /24) may cause
200 sign-in e-mails a UTC day (past it the sign-in is made without mail,
with the same answer). The sign-in routes need `content-type:
application/json` (`415 json_only`), and only the app's own origins and
`--app-origin` may start a sign-in from a browser. A web app on its own
origin must be named with `--app-origin` in the hosted service file.

**D-265 Billing calls are limited, a household paying at the last second is
not deleted, and wrong codes are capped per mailbox (Proposed; HO-9, HO-10,
HO-11).** Per account: 10 checkouts a day, 30 billing-page sessions an hour,
20 plan changes a day (`429 rate_limited`). A monthly or yearly checkout
opened in the last hour is offered again; checkouts are pruned after 90
days. The deletion tick claims a household before deleting it, and a
payment for a household being deleted gets `503` so Paddle retries and the
household starts fresh. Each code try is counted before it is compared;
wrong codes are capped at 50 a UTC day per mailbox (the e-mailed link still
works).

**D-266 Refunds take top-ups back, and a changed subscription keeps its
cancellation (Proposed; HO-13, HO-14).** An approved refund or chargeback of
a top-up takes its units back (never below zero) and is flagged; each top-up
credit is kept 400 days. A purchase holding a top-up and anything else
credits nothing and is flagged. For a subscription whose items are not
exactly one plan price, the status (cancelled, paused, past due) still
applies, never the period or blocks. The refund fields are from Paddle's
documentation, not run.

**D-267 Test mode must be asked for (Proposed; HO-15).** A settings file
naming a fake provider is refused unless the public address is this machine
or `test_mode = true`; `paddle.environment` must be exactly `sandbox` or
`live`.

**D-268 Addresses are stored only as keyed hashes, and not in backups
(Proposed; HO-12).** Addresses (IPv4, IPv6 /64), networks, mailboxes and
phone numbers in counters and sign-in records are HMAC-SHA-256 under a
server key, `hash-key` in the data folder (made at first start, mode 0600,
not copied by a snapshot). A snapshot empties the sign-in and counter
tables. On upgrade every counter resets once. If the key is lost, counters
reset and the one-trial memory is lost; keep an offline copy with the backup
password. The privacy policy wording is corrected to match.

**D-269 Hosting's deployment files are hardened (Proposed; HO-16).** At most
128 connections at once per address to ports 80 and 443; Caddy header and
body timeouts; the firewall rules checked before they are installed and an
IPv6 admin address; automatic reboot at 04:30 when an update needs it;
tighter sandbox settings for both services. None of these files has been
run.

### Core data

**D-270 The household, its members and its properties cannot be deleted,
and unreadable ones are read with safe defaults (Proposed; CO-1).** A
deletion of one of these is logged and ignored on every device (the app has
no command that sends one). A record that no longer decodes is rebuilt from
safe defaults plus whatever still decodes: household "Household" in UTC,
member "Member" with role *limited*, property "Home" in UTC. A time zone
that is not real is read as UTC. "Limited" is chosen because showing someone
with less than they were given is safer than more. Open: Q-70.

**D-271 A rule that refuses an operation looks only at the operation
(Proposed; CO-1, CO-2, CO-7).** Every device must end in the same state
from the same operations in any order, so a new refusal may depend only on
the operation's kind, field and value, never on what the device holds or
its clock. Refused operations are not stored, exported or re-sent. A test
(`hostile_convergence.rs`) checks this with honest and hostile operations in
any order.

**D-272 Values are at most 32 levels deep, and every backup is read back
(Proposed; CO-2).** Why 32: the deepest value the app writes is under 10;
an export adds 5 levels and the reader stops at 128. An export, and a
backup file, is read back before it is offered; if it would not restore,
there is an error and nothing to save. A database already holding a
too-deep value gets that error on every backup (no repair command).

**D-273 Attachment records: a real hash, and only photos and PDFs
(Proposed; SY-3, CO-7, WE-1).** An attachment record's `sha256` and
`thumb_sha256` must be 64 lowercase hex characters and its type exactly
`image/jpeg` or `application/pdf` (what the app makes: photos re-encoded as
JPEG, PDFs, manuals). Refused on every path. Adding a type later needs every
device updated first, because an older device refuses a type it does not
know.

**D-274 Restoring a backup is bounded (Proposed; CO-5).** One file inside
at most 25 MB; all files together at most twice the zip's size; the export
at most 40 times the zip's size, capped at 512 MB; a small backup always
gets 64 MB of each. Read as it is inflated, whatever the header claims.

**D-275 An import is all or nothing, and checks clocks (Proposed; CO-6).**
The whole import is one transaction. A change dated more than 5 minutes
after the file's own `exported_at` is left out and counted; a file whose
`exported_at` is more than a day ahead of this device's clock is refused.
`exported_at` is never earlier than the newest change in the file.

**D-276 Work on attacker-sized data is bounded (Proposed; CO-9, CO-12).**
Room suggestions look at no more than 2,000 walls (a large house has a few
hundred; past it "name this room" suggestions stop, rooms can still be
drawn). A completion dated more than one day after "now" does not count
until its date is within a day. Plan records out of range are dropped or
clamped on read (wall thickness 10 to 2000 mm, a background 500 to 200,000
mm wide).

**D-277 Today says when it left tasks out (Proposed; CO-1).** One quiet
line, only when above zero: "N tasks could not be shown because part of
their records could not be read. Everything else here is up to date."

### Appliance library

**D-278 Model patterns have at most 3 stars and 40 characters (Proposed;
CO-3, TL-3).** The matcher also remembers partial answers, so its work no
longer grows with the number of stars. A longer model (over 40) never
matches. The bundled library has at most 1 star and 14 characters, so
nothing real is refused. A library update with such a pattern is refused
like any bad update.

**D-279 Brand and shared domains are public names only (Proposed; SH-7).**
Refused: a single label, anything whose last label is all digits (so any IP
address), `localhost`, and names that are or end in `.local`, `.lan`,
`.home.arpa`, `.internal`, `.localhost`, `.test`, `.invalid`, `.example`.

**D-280 A library version must be a real recent date (Proposed; TL-2).**
Form `YYYY.M.D` or `YYYY.M.D.N` (a real date in 2000 to 9999, release number
1 to 999), at most 7 days after the device's clock and at most 3653 days
(about ten years) after the version the app shipped with. A kept update
that fails is ignored at start and the shipped library is used. A device
whose date is set more than a week in the past cannot take updates until the
date is right.

**D-281 Library updates are signed (Proposed; TL-1).** Supersedes the "no
signing" of D-148 and answers Q-24. The release note carries `not_after`,
`sig` and `key`; the owner signs offline with an Ed25519 key kept for this
alone (never the tenant page key). The app accepts a note only when its key
is exactly one of at most two keys compiled into the app (a main key and an
offline spare). `published` may be at most 7 days after the device's clock;
`not_after` is from `published` to 180 days after it (90 by default); a
device does not re-check `not_after` for a library it already uses. The
kept update is stored exactly as downloaded and checked again at every
start against the app's current key list. Until the owner makes the key and
ships it, the list is empty and the app accepts and looks for no update
("Library updates are not available in this version of the app yet"). A
test key exists only in builds with a feature that cannot compile for
release. Open: Q-63, Q-64.

**D-282 Some things only an app release may change (Proposed; TL-1).** An
update may not add a domain to a brand the app shipped with, change or add
its support phone number, add a shared domain, or add a brand named like a
shipped brand or alias (removing a domain or phone is fine). An update that
does is refused whole. Why: with a stolen signing key, links, manual
downloads and phone numbers of known brands still cannot be moved. If the key
is stolen the owner ships an app release without it.

**D-283 Stored photos print with the link budget, and a missing photo is a
note (Proposed; CO-7, CO-8, CO-4).** Photos are decoded as JPEG only, at
most 2,048 px a side and 64 MB; a photo that is missing, damaged or too big
is left out and the section ends with a quiet note ("N photos in this
section could not be printed: ..."). The household currency is printed only
when it is three capital letters (else USD), and the insurance CSV's Total
line is escaped like every other cell.

**D-284 What an attachment is called comes from its bytes (Proposed; WE-1).**
Only `image/jpeg` and `application/pdf` are reported as such; any other
stored type is reported as `application/octet-stream`. Bytes are checked by
their first bytes when handed out: a thumbnail must be a JPEG, a photo or a
PDF must be one, or the app says "this file is not the photo or PDF its
record says it is" and refuses.

### Links

**D-285 Link pages are signed by the household, and the fingerprint is in
the link (Proposed; CR-2, CR-3).** Each link has its own ECDSA P-256
signing key made on the household device. The link's fragment is 64
characters: the secret plus a 16-byte fingerprint of the signing key. The
page uses nothing from a manifest until its key matches the fingerprint and
its signature verifies. A manifest has a number that only grows (time in
milliseconds at creation, then the larger of the previous plus one and the
time); the page keeps the highest it has accepted in `localStorage` and
refuses a lower one ("This page is out of date"). ECDSA P-256 is used
because Web Crypto has it in every browser. A browser that never saw the
link, cleared its storage or uses a private window can still be served an
older genuine manifest. The tenant page is release 2.

**D-286 Links made before signing must be made again (Proposed; CR-2).**
Links from test builds show "needs making again", cannot be extended and can
still be stopped; reports already sent through them are still imported. The
page refuses a 43-character link ("It was made by an earlier version of the
app. Ask for a new one."). Nothing has shipped, so only test builds are
affected.

**D-287 Job links take only the task's own thing's photos (Proposed;
CO-10).** A photo goes in only if it is an image, not marked sensitive, and
attached to the task's own thing, which is not marked sensitive. A thing
whose location note is marked sensitive is treated as sensitive for "where
it is": the place is left out, at creation and again at Extend. A photo that
cannot be read is left out and the screen says how many. A PNG photo of the
thing is left out (links take JPEG only). Open: Q-71.

### App shell and interface

**D-288 Another app is handed only a file from the app's own shared folder,
by name (Proposed; SH-2, SH-4, SH-5).** The shell gives the plugin a file
name, never a path; the plugin looks only in its own `shared` folder and
refuses links and anything that is not a plain file in it. Names are
letters, digits, `.`, `-`, `_`, at most 120 characters, and an openable type
gets its extension added (`receipt.html` as `image/png` becomes
`receipt.html.png`). Viewing accepts only PDF, JPEG, PNG and WebP with a
matching extension. The folder is emptied at start and when the viewer or
share sheet closes; on Android, where no "closed" signal exists, files older
than 2 minutes are deleted on return to the app. The file provider covers
only that folder.

**D-289 The app's window stays on the app (Proposed; SH-6).** A navigation
guard allows only the app's own addresses (`tauri://localhost`,
`http(s)://tauri.localhost`), `about:blank`, and the development server in
debug builds. Links that open outside the app are limited again on the
native side: https with a host, `mailto`, `tel`, plain `http` only to this
device, never with a user name.

**D-290 The manual downloader reaches only public addresses (Proposed;
SH-7).** A link written as an IP address is refused; the name is looked up
and only public addresses are used (private, carrier-NAT, link-local,
loopback, multicast, documentation and similar ranges are refused; IPv6 forms
that carry an IPv4 address are judged by it). The downloader uses no proxy,
so a desktop person behind an HTTP proxy can no longer save manuals through
it.

**D-291 Secret screens are hidden from screenshots and the app switcher
(Proposed; SH-8).** While a recovery key, a pairing code or QR, or a
revealed sensitive value is on screen: Android blocks screenshots, screen
recording and the recents thumbnail; iOS covers the window in the app
switcher (iOS cannot block a screenshot). A screenshot on those screens is
refused on Android.

**D-292 Other apps cannot steer the main screen or overlay it (Proposed;
SH-9, SH-10).** Notifications open the app with a secret token made once per
install; "open this task" requests without it are ignored. A notification
posted by the version before the update opens the home screen instead of the
task. The main screen has no shared task affinity, and touches are dropped
while another app draws over it, so with a screen-dimming or chat-head
overlay on top, taps do nothing until it is moved.

**D-293 The window may call only the commands the app uses; the desktop
database is private (Proposed; SH-14, SH-16).** Five app commands and the
reminders plugin are granted; the general core permission set is gone (a
missed permission shows as a console error naming it). On desktop Unix the
database folder is 0700 and the file 0600. No guard stops two desktop windows
opening the same database. Open: Q-72.

**D-294 The web build refuses its own address, framing and unusual files
(Proposed; WE-1, WE-2, WE-3, WE-4, WE-5, WE-7).** The web app refuses a
sync server at its own origin ("Use a different address for the sync server,
so the two stay apart"); it does not stop a sync already set up there. If it
finds itself in a frame it shows "Open Housewright in its own tab" and starts
nothing. Only `image/jpeg`, `image/png`, `image/webp` and `application/pdf`
open; anything else downloads under a cleaned name, and opening uses
`opener = null`. A crash inside the WebAssembly core stops further calls and
shows "Housewright stopped. Reload this page to carry on. Anything already
saved is kept." Downloads check their size before reading (recall page 2
MiB, library file 2 MiB, library note 4096 bytes); the worker's sync answers
are checked as soon as they arrive. A "Website" button shows only for links
the app will open.

**D-295 A stricter content policy for the web build (Proposed; WE-6).**
`worker-src 'self'`, `frame-src 'none'`, and no `'unsafe-inline'` for
styles (the one inline style became a style binding). Chosen from reading
the code, not from a browser run; the revert is one line. The host must also
send `frame-ancestors 'none'`, `X-Frame-Options: DENY`,
`Cross-Origin-Opener-Policy: same-origin`, `X-Content-Type-Options: nosniff`
and `Referrer-Policy: no-referrer` (a page's own policy cannot forbid
framing).

**D-296 Reminder text can be hidden on the lock screen (Owner,
2026-11-29).** The owner's words: "Reminder text should be offered as a
setting to be able to hide it on the lock screen. The default setting
should be for it to stay on the notification lock screen." Built as a
checkbox, "Hide reminder details on the lock screen", shown only in the
phone apps, off unless switched on, kept on this device (never synced, not
in a backup file). When on, a reminder shows "Housewright" and "A reminder
is due. Open Housewright to see it." and the buttons keep working. On
Android the app uses the "secret" visibility, so nothing shows on a locked
phone when the setting is on: "private" notifications still show in full
under most phones' default settings, so "private" would change almost
nothing. The cost is that no plain line shows on the lock screen itself
(the reminder still sounds and appears in full after unlocking). On the
iPhone an app cannot hide text on the lock screen only, so reminders say "A
reminder is due" everywhere; the help text points to the iPhone's own
"Show Previews" setting for lock-screen-only hiding. Closes the question
SH-13 raised. The Android choice (secret rather than private) is the
stream's reading of Android's documented behaviour, not checked on a phone,
and the owner has been asked to confirm it (Q-68).

### Home Assistant

**D-297 The add-on keeps its tokens in files, not in its log (Proposed;
BR-1).** Supersedes the part of D-105 that says the server prints the
registration token (when run by the add-on). The add-on makes the
registration token itself (15 random bytes, shown as `XXXX-XXXX-...`), keeps
it in its data folder and hands it to the server alone; it writes the bridge
token and the registration token (mode 0600) into a folder `housewright/`
(mode 0700) inside Home Assistant's own configuration folder, and the log
says where they are. The integration's setup reads the bridge token from
there when the box is left empty. This needs the add-on to have write access
to Home Assistant's configuration folder (`homeassistant_config:rw`). The
server, run on its own, still prints a registration token it makes. Open:
Q-67.

**D-298 The bridge's writes are bounded (Proposed; BR-2, BR-6).** Floor
between readings on one meter 5 minutes; at most 100 readings or events per
meter in any 24 hours; at most 16 meters and alert counters per thing; an
event name is accepted only if a task on the thing, or its kind of thing,
follows it; at most 300 changes per clock hour (marked done, snoozed,
readings, events, bought); at most 250 devices imported per UTC day. The
hour and day budgets are fixed windows kept in the bridge's own local table,
so a restart does not reset them. A refusal is `429 too_many` (the event name
and meter cap are `400`), and the status shows a warning for 24 hours. A
completion may be at most 7 days back. Why: every stored change syncs to
every phone for ever.

**D-299 Bridge hardening (Proposed; BR-3, BR-4, BR-5, BR-7).** A sensitive
thing can no longer be found by guessing its name (a device named like one is
added as a new, ordinary thing). The bridge's data folder is 0700 and its
token file 0600 from the start. The add-on adds `--behind-proxy` only when
the new option `behind_proxy` (off by default) is on; someone who uses a
proxy and leaves it off shares the limits among the household. The bridge
serves at most 64 connections and closes one that sends its request head
slowly (30 seconds) or sits idle; a panic message never reaches an answer;
diagnostics redact `warnings` and `last_error`.

### Build pipeline and tools

**D-300 Build steps use fixed versions (Proposed; CI-2, CI-6).** Every
GitHub Action in CI is pinned to a full commit with its version in a
comment; Rust is pinned to 1.99.1 (raised deliberately, in one commit),
wasm-pack 0.15.1, tauri-cli 2.12.6, cargo-deny 0.22.2; the Gradle download
has a checksum and the wrapper is validated; `ruff` 0.17.6 and `mypy` 2.4.1.
Dependabot proposes updates weekly. CI now builds with an older compiler than
"stable" did.

**D-301 The app's own dependencies are checked for known flaws (Proposed;
CI-4).** A new job, `deny-app`, runs cargo-deny over the app's own lock file
(727 packages never read before), and the web job runs `npm audit
--omit=dev --audit-level=high`. `deny-app` has never run and may be red on
its first run; it is not to be a required check until it has been green once.

**D-302 Release signing will live in one protected place (Proposed; CI-5;
needs the owner's yes, Q-65).** Store signing and API keys go in a GitHub
environment named `release`, with the owner as required reviewer, reachable
only from protected `v*` tags. Android uses Play App Signing (CI holds only
an upload key). iOS uses an App Store Connect API key with the lowest role
that can upload, and no stored certificates if automatic signing will do.
The release job uses only pinned actions, no cache restore, exact tool
versions, publishes each artifact's SHA-256 and adds build provenance
attestations. Not built.

**D-303 The library tool and `hw export` are safer by default (Proposed;
TL-4, TL-5).** `library-sync` refuses any symbolic link in the library
files, and `fetch --tag T --expect-commit <40 characters>` stops if the
download is another commit. `hw export` writes the file readable by its owner
only (0600), does not replace an existing file without `--force`, never
follows a symbolic link, and says the file holds sensitive values in plain
text.

## Feature review follow-up (2026-11-29)

From the feature review (docs/research/feature-review/: 21 apps compared,
nine simulated personas, an expert UX review) and the owner's answers the
same day.

**D-310 The emergency page never cuts text short (Proposed; PR #16).**
Refines D-81. Body text never goes below 11pt (13pt at 85%) and no entry is
cut with an ellipsis (a hard bound of 1,000 characters per entry, far above
real use, from the security review of PR #16). A crowded page carries on overleaf and its
front says "This page continues on the back." An ordinary household's page
is still one sheet.

**D-311 The weekly digest (Proposed; PR #18).** Implements P5's digest,
left unbuilt by D-59. Once a week, on Sunday or the first weekend day of the
person's maintenance window (else its first day), at the window's start and
never in quiet hours: one notice naming the person's own tasks whose
reminder and follow-up have both passed, at most three by name, most
important first ("and 2 more"); no count of what is late (P10). Skipped when
nothing waits; snoozed tasks are left out. It is a notice (D-140), so it
opens Today and needs no platform code. `ReminderPrefs.weekly_digest`:
absent means on; Settings has a switch.

**D-312 Calendar files now, a live feed later (Owner, 2026-11-29).**
Answers R12. Files: one task (its next due date, or the day and time picked
when rescheduling, P6) and the next 12 months, as iCalendar (RFC 5545):
all-day unless a time was picked, no alarms (the app reminds), event ids
stable per task and day so a newer file updates rather than doubles. A file
leaves the app, so the many-month file leaves out the tasks of things marked
private, and a single task names neither a private thing nor its place
(security review, PR #18). An opt-in live feed comes later, on hosting
only: it shows the server task titles and dates, so switching it on carries
a plain warning (D-16). Not built.

**D-313 Four areas: Today, House, Plan, More (Owner, 2026-11-29; PR #19).**
The owner approved the mockup. Today: what to do now, with Later under Done,
and cards for a warranty ending soon or things to buy, only when there is
something to act on. House (was Things): things by room, home facts at the
top, a List / Floor plan switch. Plan: every task, switched on or
suggested. More: Records, Supplies, Rentals, Settings in labelled groups;
History becomes "Activity" there. Every old address still works. Rental
tools (reports, links, inspections) appear only once there is a second
property or a unit, once one has been used, or on request (P3 for features).

**D-314 A Helper role (Owner, 2026-11-29).** Refines D-23. A fourth role
for family who help from afar: a helper sees everything that is due, can add
tasks and contractors, and is told when something is ignored; a helper
cannot remove people, change roles, or open the sealed volume. Not built.

**D-315 Publishing (Owner, 2026-11-29).** Answers part of Q-12. The
self-hosting server is published as a public container image from CI on
tagged releases (D-302's release path). The Home Assistant integration is
not submitted to HACS until it has been tried on a real Home Assistant.
Not built.

## Home Assistant mode (2026-11-29)

**D-317 Home Assistant can be the one that reminds (Proposed).** From the
feature review's Home Assistant persona ("HA is the actor of record").
(1) The integration fires `housewright_task_due` when a task becomes due or
overdue (including one a sensor event has just switched on) and
`housewright_task_done` when one is marked done anywhere, with the task's
title, owner, thing, room, time and priority; nothing for what was already
so at start-up. Home Assistant glue only (D-117). (2) A blueprint sends one
notification per due task through a notify service, optionally for one
person's jobs. (3) Each person can choose "Home Assistant sends my
reminders" (`ReminderPrefs.via_home_assistant`), offered once the household
has Home Assistant: the app then plans none of that person's task
reminders and no weekly list; warranty and recall notices still come from
the app. (4) The integration's README lists every entity, its attributes
and the events.

## Bringing old records in (2026-11-29)

**D-318 Old records from a spreadsheet (Proposed).** From the feature
review (the DIY veteran's notebook, the inspector's "back-fill past work",
the self-hoster's spreadsheet). A CSV with a header row naming at least a
date column and a what column (Thing, Cost and any other column optional;
the other columns go into the note as "Header: value"). Dates as people
write them (2026-03-14, 3/14/2026 in US order, 2009-06, March 2009, 1998).
Each row becomes a completion of a matching task on that date (title
matched without case or small words, the named thing's tasks first), with
its cost; otherwise a note dated that day on the thing, or on the house.
The person sees every row's outcome first; nothing is written until they
say so, in one batch. The same file imported again records nothing twice
(same task and day, or the same note text). At most 5,000 rows and 2 MB.
A completion dated in the past counts like any other (D-54): it becomes
the last time done only if it is later than what is recorded.

## For a buyer (2026-11-29)

**D-319 At a glance, and every thing's age (Proposed).** From the feature
review's inspector persona ("how old is the roof, the water heater, the
furnace?"). The handover edition's first page after "About" is "At a
glance": when the house was built, then one row per big system (structure,
heating and cooling, plumbing, electrical, outside, safety, plus anything
with an install date) with the year it was put in (install, else purchase),
its age in whole years, when it was last looked after and its warranty
("Until Oct 3, 2029, passes to a new owner", "Ended", "None recorded").
"Not recorded" is printed as such: it says nobody wrote it down, not that
nothing was done. Things marked private are left out. A thing's page shows
its install date with its age ("May 12, 2017 · 9 years old"). Expected
lifetimes are not shown: they need sourced figures (P9), left for later.

## Search (2026-11-29)

**D-320 Search across everything (Proposed).** From the feature review's
DIY veteran. One box (House › Search) finds things (name, make, model,
serial, where it is), tasks, jobs done (their notes: part numbers, where
bought), contractors (name, company, trade, phone, e-mail), home facts and
notes. Every word typed must appear, in any order and case; at most 60
results, grouped by kind, each opening its page. Values marked private
(D-41) are never searched and never shown in a result. A limited member
(D-98) finds only their own tasks and the things those are about.

## The Helper role as built (2026-11-29)

**D-321 A helper is a member with one more notice (Proposed).** Implements
the owner's D-314. A fourth role in the signed roster would change its
format and old devices could not read it; and what D-314 lets a helper do
(see everything due, add tasks and contractors) and not do (remove people,
change roles, print the sealed volume) is already a Member's lot. So a
helper is a Member whose member record says `helper` (left out when false,
so older files and devices read it as before). What it adds: once a week,
on the helper's own reminder day and never in quiet hours, one notice
"Still waiting at <home>: Clean the gutters (Mum), ... A call or a hand
might help." naming other people's tasks that have gone past their own
reminders (the weekly digest's rule, D-311). Only an owner sets it, and
only on a member (Sync and devices: "Helper: family who helps from afar"
when inviting, or "Helps from afar" on the person's row). It has no
security effect: like any member's device, a helper's holds the household
key (D-98).

## Renovations and permits (2026-11-29)

**D-322 A facts group for renovations and permits (Proposed).** From the
feature review's inspector ("for a seller, the single largest trust
item"). Not a new kind of record: a group on the home facts sheet,
"Renovations and permits", one line per job (Roof replaced: 2019 · permit
B-2019-0412 · Ruiz Roofing), with photos attached like any fact (before the
drywall went up). It prints in every binder edition's facts section and is
found by search. Structured fields (year, permit, contractor as their own
columns) and an "At a glance" row can follow if people use it.

## Notification buttons (2026-11-29)

**D-323 Better notification buttons (Proposed).** From the feature review
(the ADHD persona: "snooze with a time straight from the notification";
the Home Assistant one: "skip a cycle"). A task's notification shows one
of two button sets, chosen by the core so Android and iOS agree: most
tasks get **Done · Saturday · Skip this time**; life-safety tasks get
**Done · Tomorrow · Reschedule…**, with no one-tap skip for what protects
lives. Saturday is the coming Saturday (on a weekend day, the next one), a
fixed label because iOS needs fixed labels. Skip moves the task to its next
regular date. Every move is recorded in the background like Done, without
opening the app, and counts as a move (P7: after a few, the app asks
whether the plan is right). The app's "When would suit you?" offers Skip
this time too (not for life safety). A test reminder's buttons record
nothing. Tapping the notification itself still opens the task.

## Text size and contrast (2026-11-29)

**D-324 Text size and contrast, per device (Proposed).** Finishes "readable
for everyone" from the feature review (the retired homeowner with low
vision). Settings › Text and contrast: Standard (17px), Large (20px) or
Largest (23px), and "Stronger contrast" (darker grey text, bolder edges,
in light and dark). Kept on this device only (two people sharing a
household need not share eyes), applied before the app draws. Every size
is in rem, so the whole interface scales; the minimum tap size grows with
it (never under 48px). Checked on a 375px-wide phone at Largest: nothing
scrolls sideways and the four tabs fit.

## How thorough (2026-11-29)

**D-325 One choice for how thorough the plan is (Proposed).** From the
feature review (the best-liked setting in Tody, and the persona panel's "the
defaults are too much for me"). Settings, under Your home, has *How
thorough*: Relaxed, Standard (the default) or Thorough. Relaxed makes the time
between routine jobs 1.5 times as long, Thorough 0.75 times; intervals stay in
whole units of at least one, and years become months (a yearly job becomes
every 18 months when relaxed). Only "every N" schedules change: seasonal,
weekday-of-the-month and usage-based schedules follow the season or the meter.
Life-safety jobs never change (P9). A job whose interval the person set
themselves is never touched: a job is rescaled only while its interval equals
the recommendation (generic, or the manufacturer's when it follows the maker,
D-150) at some level. Things added later get the household's level. The
choice is stored on the household, so it syncs; changing it says how many jobs
changed and how many were kept because the person set them. Commands
`intensity` and `set_intensity` (writers only).

## Landlord basics (2026-11-29)

From the feature review's small-landlord persona: "A unit on every report,
task and cost; instant alert on a new report; tenant links that don't
expire under a tenant; a handyman who sees only their jobs; a per-unit
smoke/CO log." What Phase 12 already had: units with their rooms (D-185),
report links and inspections per unit, job links per task (D-184), costs
per property and category (D-183). What follows closes the gaps. Rental
tools stay hidden until there is a rental (D-313); everything here sits
under them or appears only where a property has units.

**D-326 A unit on every task, report and cost (Proposed).** Refines D-185.
A task's unit is its own `unit` when set, otherwise the unit whose rooms
include the task's room or its thing's room, otherwise none (a shared room
or a house). `task.unit` is set when a task is made from a unit's report,
and a member can set it on the task's page (Unit: "From its room" or one
unit); it is left out of files when absent, so older files and devices read
them as before (like `member.helper`, D-321; an older device that edits such
a task drops it, and the task falls back to its room). Cards name the unit
first ("2B · Kitchen · Smoke alarm"); Plan and Problem reports offer a unit
filter (every unit, one unit, shared or whole building) only when something
is on a unit; a job update names the unit of its task. The year's costs
show spend per unit, then "Shared or whole building", and the CSV gains a
Unit column after Property. No storage schema or export version change:
the field is optional.

**D-327 An alert for every new problem report (Proposed).** Refines D-181.
A new report or job update is a notice (D-140) in the reminder plan of every
owner and member: told once per device (the moment is remembered on the
device, like a recall's, D-161), about ten seconds after this device
plans it, outside the person's quiet hours, or at once if the sender said
it is an emergency (Q-79). Only reports still "New" and received in the
last 48 hours are told, so a phone that joins or returns after a while
does not ring for old ones; opening a report on any device ends its alert;
more than three at once are one notice ("4 new problem reports"). The words
are the household's own, never the sender's (D-181): "New report from 2B"
(the unit, else the property), "They said it is an emergency. Tap to read
it."; "Job done, says Rivera Plumbing". Tapping opens the report. When the
work after a sync brings reports in, `sync_step` says how many and the app
re-plans its reminders. Limits: Android's background sync never fetches
reports (D-316), so the alert comes when the app is next open on a phone,
or at the next background sync after another device brought the report in
(it then arrives as an ordinary synced record). Instant alerts with the app
closed would need server push (D-18's paid extra), not built.

**D-328 Tenant links that last until move-out (Owner, 2026-11-30; changes
D-182's expiry; answers Q-80: keep it opt-in per link, not the default).** A report link can be made to
"work until they move out". Household devices renew it for a year at each
check once it is within 60 days of its end (the existing Extend: the server
still caps each record at 400 days and keeps every quota, D-189), and it
stops by itself (D-191's stop) once a move-out inspection of the same
property and unit, dated after the day the link was made, has come; "Stop
this link" works as before. Job links never do this. Trade-off: a leaked
link of this kind no longer runs out on its own while the household uses
the app; it lasts until someone stops it or records the move-out. The
conservative parts: opt-in per link, only report links, renewal needs a
household device (no device for 60 days and it runs out, closed rather
than open), the server's limits unchanged, and the screen says it plainly
when the link is made. `share_link.until_move_out`, left out when false.

**D-329 The smoke and CO alarm log (Proposed).** More › Rentals › "Smoke
and CO alarm log": for one property, every alarm or one unit's own, every
life-safety task done on a thing made from the smoke-alarm or co-alarm
template (tests, batteries, replacements), newest first: date, the alarm
and its room, the unit, what was done, pass or fail when recorded, and who
(the member; a contractor with "confirmed by" when it came through their
job link). Read from completions, never edited; a voided one is left out.
A thing marked private is shown as "Smoke alarm" or "CO alarm", not by its
name. Print (the browser's) and a CSV with formula-safe cells. It says
plainly when there are no alarms recorded, or no tests yet. A PDF like the
inspection's can follow if people print it often.

**D-330 One contractor, all their open jobs (Proposed).** Refines D-184
without changing what a link shows. A contractor's page lists their open
jobs that have a working job link (not stopped, not run out, not done
since the link was made) and offers "Copy all their job links": one message
with each job's title and its own link. Each link still shows only its
own task; nothing new reaches the server. The message is plain text in
whatever the household sends it with, so a task on a thing marked private
is "A job" there. Not built: one link listing several jobs (a new kind of
manifest and a new tenant page release, D-216), and per-property roles
(D-187).

## Learn the interval (2026-11-29)

**D-340 "Was it due?" tunes the interval, openly (Proposed).** From the
feature review (HA Maintenance Supporter and Donetick learn intervals; fits
P12's "learn openly"). After Done, the newest record on a task's page asks
"Was it due?" with three one-tap answers: Could have waited, About right,
Should have been sooner. It is optional and never part of Done (P1). When
the last two answers agree, the task page suggests one step (1.25 times
longer or 0.8 times shorter, always at least one whole unit; years in
months unless whole) and the person chooses "Change to every N" or "Keep".
Nothing changes by itself. After either choice, only new answers count, so a
kept interval is not offered again until two more answers agree. Only "every
N" schedules are asked; life-safety jobs never are (P9), and seasonal or
usage jobs follow the season or the meter. The answer is stored on an
after-Done detail (append-only, the latest wins), so completions are never
edited. An accepted interval is the person's own, so "How thorough" (D-325)
keeps it. Anyone who can mark a job done can answer; only the owner and
members can change the interval. Commands `was_due` and `decide_interval`.
(Numbered D-340 so that the landlord-basics branch can use D-326 onward.)

## Reminders to other apps (2026-11-30)

**D-341 Reminders can also go to another app (Proposed).** A person can
have their Housewright reminders also sent to a push or chat service they
already use: ntfy (ntfy.sh or self-hosted, with an optional access token),
Gotify, Telegram (a bot token and a chat id), Discord (a channel webhook),
Slack (an incoming webhook), Matrix (homeserver, access token, room id),
Pushover (user key and app token), or a generic JSON webhook for anything
else (n8n, Node-RED, IFTTT-style services, a script). E-mail is left to
hosting. Each service is one Rust module behind one trait (`Channel` in
`crates/notify`) that checks its settings and builds the request; nothing
there decides when. Requests go through `ureq`, the client sync already
uses, so no new dependency or licence (only `url`, already in the tree).
The phone's own notifications stay as they are: this is in addition.

**D-342 One always-on device sends: the bridge (Proposed).** The sync
server cannot send (it cannot read tasks, D-14), and phones are poor
senders: their reminders fire as operating-system alarms while the app is
closed, with no Housewright code running; Android's background step
(D-316) runs about hourly and could be an hour late; iOS has nothing
comparable; the web and desktop apps only run while open. So each channel
names one sender, chosen explicitly when it is set up: a household device
acting as a Home Assistant member, that is the bridge (`crates/bridge`,
D-122), which is always on and already reads the plan. It checks every
minute. No other device sends that channel, and none can: the details are
sealed to the sender alone (D-343). The bridge does not need Home
Assistant: `housewright-bridge join` and `serve` run on any always-on
computer (added in the app as "Home Assistant"). When the sender is
changed, the new one sends nothing planned before the change; the old one
stops when it next syncs, so in that minute or two the same reminder could,
rarely, go out twice. Without a bridge the settings say what is needed;
without sync they say to turn it on first. Only a bridge that says it can
send is offered (D-363); an older one is named with "Update the Home
Assistant bridge to send reminders to other apps". Phones as senders are
Q-82.

**D-343 A channel is a synced record; the sender decides whether it may
be sent (Proposed; tightened after the security review of PR #49).** New
record kind `notify_channel` (storage schema 12, export version 12): whose
reminders (a person), the service, the person's own name for it, "no
details", paused, the sender's device id and when it was chosen, and the
details (tokens, webhook link, topic, chat, and a per-channel secret for
message ids, D-347), sealed with HPKE to the sender's key-agreement key
from the household roster and flagged sensitive (D-41). The sealing device
signs the note and is named in it; the note is bound to the household, the
channel's id, its person and its service, so changing any of them on the
record makes it unopenable. Sync lets any household member change any
record's fields, so the app's rule (a person sets up their own channels,
an owner anyone's) is not enough: the sender itself sends a channel only
if the note's signer is a device in the household's latest roster that
belongs to the channel's person or is an owner's. Three fields sit
outside the signed note, `sealed`, "no details" and "paused": the sender
believes each only if its current value was written by the channel's
person or by a member with an owner's device (sync records and checks who
wrote every change), and otherwise reads it the safe way: details refused,
"no details" on, paused, each said in the channel's status so the app
never shows "working" for a channel that is quietly held back (D-363).
That also stops anyone writing back an older, validly signed set of
details. When the sender was chosen (`sender_since`) is believed the same
way (D-363). So a member cannot point
someone else's channel at their own webhook or make one in their name, a
channel stops by itself when the devices of the person who set it up are
removed (set it up again from another device), and an owner can still set
one up for a person with no device of their own. The app shows who set
each channel up ("Set up by Ana (Ana's phone)"). Every other device, the
sync server, exports and backups hold only ciphertext, so the binder and
exports never show a token. Editing the name, detail level or pause keeps
the sealed details; choosing another sender, or a bridge set up again,
needs them entered again. Tokens are never logged, never shown again after
saving, and never part of an error: the bridge logs only how many messages
did not go and the kind of any error. Telegram's API puts the bot token in
the request's address (`/bot<token>/sendMessage`); that address is never
logged or shown.

**D-344 The same reminders, at the same moments, once (Proposed).** The
sender does not plan anything of its own: each minute it asks the same
reminder plan the phones use (D-59, D-140, D-311, D-314), for the
channel's person, starting from where it last looked, and sends what has
come due since; it keeps a record on its own database (not synced, not
exported) of what it has handled, written before each send, so a restart
or a crash never repeats a message (a crash in the middle loses that one
instead). So one reminder when a job is due, at most one follow-up, one on
a day it was moved to, warranty and licence notices, the weekly list and a
helper's list; the plan's limits hold. The plan never places a reminder in
quiet hours; one the sender reaches late (it was off) is held while the
person's quiet hours last, judged in the time zone of the job's own
property, and goes when they end. A reminder more than six hours late is
not sent: it is still on the phones and in the weekly list. At most 12
messages per channel in any 24 hours (P5), counting only messages that
really went; the rest are left to the phones. A failure that may pass (no
answer, "slow down", a server error) is tried again a minute later, three
tries in all; any other is not retried and does not count against the 12.
While a channel is paused, or cannot be sent (its details do not open or
are not allowed, D-343), the sender keeps moving past what comes due, so
unpausing or fixing it never lets old reminders out in a burst. One
channel that fails does not stop the others. Not sent to channels, because
each device tells them once by itself: new tenant reports (D-327) and
recall matches (D-153) (Q-83). "Home Assistant sends my reminders" (D-317)
applies here too: that person's channels then carry notices only.

**D-345 A plain warning and "No details" (Proposed).** Follows D-312's
live-feed precedent. Setting up a channel says who will read what is sent
("Telegram", "Discord, and everyone in that channel", "anyone who knows the
topic name"), that it includes the names of jobs, things and rooms, and
that it cannot be taken back. Each channel offers "No details": then every
message is "A Housewright job is due. Open Housewright to see it." (or
"still waiting", or "Housewright has a notice for you"), with no title,
thing or place. The lock-screen setting (D-296) is this phone's own and
does not change what a channel sends; on a phone where it is on, a new
channel starts with "No details" chosen, and the form says why.

**D-346 Things marked private are never named to a channel (Proposed).**
A reminder about a job on a thing marked private, or a notice about such a
thing, goes out in the "No details" words even when details are on; in the
weekly list such a job is "A job you marked private".

**D-347 Outbound requests (Proposed; tightened after the security
review).** https only. Plain http only for the services whose server people
run themselves (ntfy, Gotify, Matrix, the webhook), and only to a private
address (10/8, 172.16/12, 192.168/16, loopback, IPv6 ULA; not link-local
169.254/16 or fe80::/10, where cloud metadata services live) or a
home-network name (`localhost`, `.local`, `.lan`, `.home.arpa`,
`.internal`), with a warning that the token and reminders then cross the
home network unprotected; no request goes through a proxy set in the
environment (`HTTP_PROXY`/`HTTPS_PROXY`, which the HTTP client would
otherwise use; https too since D-363). A
server address (ntfy, Gotify, Matrix) has no `?` part. Telegram, Pushover,
Discord and Slack go only to their own hosts. Settings that do not check
out never become a request (no fallback to ntfy.sh with someone's token).
Each request gets 10 seconds in all; no redirect is ever followed (it
counts as a failure); at most 16 KB of an answer is read and dropped, and a
failure is described only by its class ("did not answer", "refused the
message: check the bot token", "could not take the message just then",
"moved"), never a status code or a connection error, so the bridge cannot
be used to probe what answers on its network. Titles cannot change how a
message shows: Telegram gets plain text, Discord's and Matrix's mentions
are switched off, Slack's `<`, `>` and `&` are escaped. Every message
carries an id (32 hex characters) that is the same for a repeat but is
keyed with the channel's own sealed secret, so it says nothing about which
job a "No details" message is about; Matrix's transaction id is that id,
so a retry the homeserver already took is not posted twice. The webhook
sends `POST` with `Content-Type: application/json`, an optional token as
`Authorization: Bearer`, and the body (version 1)
`{"source": "housewright", "version": 1, "kind", "title", "message", "at",
"key"}`, where `kind` is `due`, `follow_up`, `rescheduled`, `notice` or
`test`, `at` is when it was planned (RFC 3339) and `key` is that id. The
sender looks a server's name up once and checks every address it gets
before connecting, then connects to exactly those (D-363).

**D-348 "Send a test", and how a channel is doing (Proposed).** The app
cannot reach the bridge directly, so "Send a test" is a request that syncs:
the bridge answers each request once, when it first sees it, within a
minute or two, even in quiet hours (the phone's clock is not trusted to say
how old it is), at most one test a minute per channel, and writes the
result back ("Sent. Look for it in Telegram." or the class of what went
wrong). The sender writes a channel's status (its only field) only when
something changes: a problem starts or ends, a test is answered, or "last
sent" is more than 12 hours old; so a working channel adds about two synced
changes a day. The app shows a status only when it names the current
sender and the sender's own member wrote it (sync checks every change's
author against the device that sent it), so another device cannot fake
"working".

**D-349 Settings › Reminders › Also send to… (Proposed).** Lists the
channels (one's own; an owner sees everyone's) with their status line
("Working. Last sent …", the problem, "Waiting for Home Assistant to pick
this up", "Paused"), who sends them ("Sent by Home Assistant, not by this
device. It must be on and online…"), the last test, and Send a test, Change
and Remove. Adding one asks for the service, a name, what to send (details
or "No details"), the sender (only when there is more than one), and the
service's details, each with a line saying where to find them (BotFather and
the chat id; Discord's Integrations › Webhooks; Slack's Incoming Webhooks;
Element's access token and room id; Pushover's user key and app; ntfy's
topic; Gotify's app token; the webhook's body). Token fields are hidden as
they are typed and never filled in again.

## Taking turns (2026-11-30)

**D-350 Taking turns on a recurring job (Proposed).** From the feature
review (Grocy and Donetick rotate chores; fits P8, one named owner at a
time). On a task's page, "Take turns" lets an owner or member tick two or
more people; the order they are ticked is the order of turns. After each
Done the task passes to the person after whoever actually did it (counting
from the doer, not the owner, so covering someone's turn uses up yours and
theirs comes next); someone not on the list doing it counts from the
owner. Undo recomputes from the latest Done that still counts, or, with none
left, gives it back to whoever did the undone job. Only people take turns
(not Home Assistant); someone who leaves the household is skipped.
`task.rotation` is left out of files when empty, so older files and devices
read them as before (an older device that edits the task drops the list and
the owner simply stays). The page says "Owner: Alex, then Sam (taking
turns)". Command: `review` with `set_turns` and `members` (empty to stop).

## A calm "getting due" bar (2026-11-30)

**D-351 Cards can show a bar instead of a date (Proposed).** From the
feature review (Tody's and Sweepy's calm "getting due" bars; the ADHD
persona). Settings › Text and contrast › "On the cards, show": Due dates
(default) or A calm bar, per device like text size (D-324). The bar fills
from the start of the round (the last Done, or one interval before the due
date; `card.since`) to the due date, with words instead of dates: Not yet,
Getting due (half way), Nearly due (85%), Ready to do (due or past it, never
"late" or red, P10). Life-safety jobs always keep their date (P9), and so do
jobs with no sensible bar (seasonal or usage schedules, moved, paused). A
job's page shows the bar and the date together. Screen readers hear the
words and "about 60% of the way".

## Report a problem from a sticker (2026-11-30)

From the feature review (MaintainX-style "scan to report"): a tenant,
guest or family member scans a sticker on the water heater and lands on
the problem-report page with the water heater already chosen, with no app
and no account. Built on the report links of D-180 to D-194 and D-328; no
new kind of link, no new server endpoint, nothing new the server can read.

**D-352 What a "Report a problem" sticker holds (Proposed).** Refines D-75.
The household's own stickers keep `housewright://item/<id>`, which opens
the app and does nothing for anyone without it. A report sticker's QR code
holds an existing report link followed by a dot and an opaque hint, all in
the URL fragment, which browsers never send: `https://<sync
server>/l/#<link>.<hint>`. The hint is 12 base64url characters, the first
72 bits of HMAC-SHA256 under a key derived from the link secret
(`housewright/v1/link/thing-hint`) over the thing's id. It never contains
the thing's name or id, means nothing without the link, differs from link
to link, and needs nothing stored: household devices recompute it. One
sticker per thing; the household's own and the report sticker are separate
sheets (two codes on one small label would be too dense to scan, and only
one of them would be scanned). The sticker prints "Report a problem" and
the thing's name beside the code. The code holds about 110 characters, so
it is denser than the household's own; the screen recommends the 1½ inch
squares.

**D-353 What the page shows for a sticker's thing (Proposed).** A report
link gains `things` (the household's choice of sticker things;
`share_link.shares.things`, left out when empty). Its signed, encrypted
manifest (D-180, CR-2) lists each as `{h, name, area}`: the hint, the
household's name for the thing, and its room only when that room is one of
the link's areas and the thing's place is not marked private. A link with
no stickers sends exactly the manifest it sent before. Opened from a
sticker whose hint is listed, the form starts with "What is it about?"
(the thing, chosen, or "Something else") and "Where is it?" set to its
room; the report carries the hint (`thing`), and the household device that
imports it turns it back into the thing (`link_report.item`, left out
when absent). The report then says "About: Tank water heater (from its
sticker)", lists as "Tank water heater: …", and "Make it a task" puts the
task on that thing. A hint that is not listed, or not a hint, is ignored;
the page says "This sticker is no longer linked to one thing" and the
report is sent like any other. "Report something else" opens the plain
form. The D-327 alert keeps its words ("New report from 2B"); the thing is
not named there (Q-86).

**D-354 Never a private thing (Proposed).** Only things not marked
sensitive (D-41, D-192, D-193) can be put on a link's stickers; trying is
refused by name ("is marked private, so it cannot have a sticker anyone
can scan"), and the sticker screen counts private things without naming
them. A thing marked private, moved to another property or removed after
printing is left out of every manifest this device sends, and after the
next finished sync the manifest is sent again, so the page stops listing
it (D-360); its sticker then opens the plain form. The page lists the sticker things' names to anyone
holding the link or any sticker for it: the screen says so.

**D-355 Which link, and when it stops (Proposed).** The sticker screen asks
which report link (only working report links are offered; a tenant's
own only after a warning, D-358), or makes one
just for the stickers ("Stickers at 12 Oak Street", the property's rooms
and the household's emergency contacts, a year), recommended so that
stopping it never touches a tenant's own link. "Keep it working until a
move-out is recorded" (D-328) is offered on that screen, unticked, since
the owner chose opt-in per link (Q-85 asks about stickers). Stickers live
exactly as long as their link: Extend keeps the same stickers working;
when it is stopped or runs out, the page says "This sticker no longer
works. Its link has been stopped or has expired. Please contact them
another way, and let them know the sticker needs replacing.", and new
stickers come from a new link. Putting things on a link sends its
manifest again with the same expiry and a higher version. At most 200
things per link. Commands: `report_stickers` (offline),
`prepare_report_stickers` and `remove_report_stickers` (send the
manifest), and `label_sheet_pdf` with
`link_id` (offline; only things already on the link). Owners and members
only: a sticker is the link.

**D-356 A new tenant page release, and stickers only where it is served
(Proposed).** Implements D-216 for this change. The page is release 3
(`PAGE_RELEASE`, new digest in `crates/crypto/src/page.rs`): it reads the
hint after a dot; a link without one opens exactly as before, so every
link made earlier keeps working. An older page cannot open a sticker
address, so stickers are got ready only when the server's page is a
genuine release at least 3 (`STICKER_PAGE_RELEASE`: this app's own page,
or a newer one signed by a trusted key); otherwise the screen says to
update the sync server. This is stricter than making a link, which on a
self-hosted server only warns (D-228). What the owner must do: nothing
now. When releasing: until the release key exists (Q-51), the hosted
server and the apps must ship together, as GO-LIVE section 10 says (apps
of release 2 refuse new hosted links while the server serves release 3,
and the reverse); once the key exists, sign release 3 with `page-release
--sign-key` as listed there (Q-87). No release was published.

**D-357 For homeowners too; abuse (Proposed).** The choice is on "Print
stickers" (House), shown to everyone, not behind the rental tools (D-313):
a homeowner may want it for family, guests, a sitter or a cleaner. It
needs sync (links live on the sync server) and says so. Making a link from
it counts as using a rental tool, so More then shows Rentals, as D-313
says for any link. A sticker is physical: anyone who sees it can
photograph it. The existing limits apply unchanged (10 reports a day and
300 in all per link, per-address rate limits, D-182, D-189), they can
read nothing anyone else sent, and Stop ends every sticker of that link at
once. The screen says this plainly where the stickers are printed. Older
devices: one that extends or renews a sticker link drops its `things`
(the stickers then open the plain form, still working), and one that
edits a report drops its `item`, as with `task.unit` (D-326).

**D-358 Stickers get their own link; a tenant's link only after a warning
(Proposed; review of PR #50, M2).** Refines D-355. A link made on the
sticker screen is marked as made for stickers (`share_link.stickers`, left
out when false), and the screen chooses such a link first, else "A new
link just for these stickers"; it never chooses a tenant's link by itself.
Putting stickers on a link not made for them (a tenant's own) is refused
until the person confirms (`confirm_shared`), after a warning in plain
words: anyone who sees a sticker could use up that link's 10 reports a
day, so its tenant could not report; stopping it stops the tenant's link
and every sticker together; and a "until move-out" link stops its stickers
at move-out.

**D-359 A unit's link offers only that unit's things (Proposed; M1).**
Refines D-353. On a link for one unit, only things in that unit's own
rooms can have a sticker; shared rooms and other units' things need a link
for the whole property (which is what the sticker screen makes). So a
unit's page never lists other units' or shared things, and a report from
a sticker is never filed under the wrong unit (the unit flows into the
task and the alarm log, D-326, D-329).

**D-360 The page is kept in step with the records (Proposed; M3, L4;
second review N-L1, N-L2, N-L3).** Refines D-354. After a sync that
finished with nothing held back or unreadable (never on a link check
alone), each household device reads the manifest the server actually
serves for each sticker link and compares its thing list with the one the
records give; when they differ in any way (a rename, a room, a place or a
thing marked private, a thing added on another device), the manifest is
sent again with the same expiry. Comparing with the server, not with a
stored note, means a page left behind by two devices updating the link at
once is put right. A link is skipped while any of its things is not on
this device yet, so a device that has not caught up never sends an older
list. A thing confirmed removed (its record deleted), or on this device
and now marked private, at another property or outside the link's unit, is
taken off the link. A report whose sticker names a thing not yet on this
device keeps that thing, and names it once the record arrives. While a thing is not on
this device (or its record does not read), lists are not compared, but a
thing that must leave the page (marked private, moved) still does: the
page is sent again without it, the missing one kept on the link (second
review N3-L2). One read of the page per sticker link per sync; it counts
against the page's per-link limit and the per-address link limits
(D-189), both far above that for a household's few sticker links. A
report's thing is shown, and used for "Make it a task", only while it
still fits the report's link (its property and unit, not marked private;
N3-L1).

**D-361 Taking a thing off a link (Proposed; M4).** "Take off this link"
on the sticker screen removes a thing from the link's page
(`remove_report_stickers`) and sends the manifest again; its printed
sticker then opens the plain form. Unticking a thing only leaves it off
the sheet being printed; the screen says that a thing put on the link
stays there until taken off.

**D-362 Smaller fixes from the review (Proposed).** L1: a report's thing
is set only when that thing is still on this device and may still have a
sticker, and the links are read again after renewals and sticker changes
before what arrived is matched; a task title never names a thing marked
private. L2: a task made from a report about a thing (from its sticker,
or chosen by the person) is in the thing's own room, unless the person
chooses another room; a title says "Look at the …" only when it names the
thing. L3: records merge field by field, so an Extend on one device never
undoes stickers added on another, and the page is put right at the next
sync (D-360). But when two devices change one link's thing list at the
same moment (adding on one, taking off on another), the later change
wins: things added in that race are not on the link and must be added
again (the sticker screen shows them as not on it). A merge that keeps
both would need a record of removals; not built. N2 and N-L4: a "Report a
problem" sticker whose printed code squares would be smaller than 0.4 mm
(a long sync server address on small labels) is refused with "these
labels are too small for a phone to read the code reliably: choose bigger
labels, such as the 1½ inch squares"; the household's own short codes
keep the grid check alone.

## Reminders to other apps: four follow-ups (2026-12-04)

**D-363 The four smaller follow-ups from the review of PR #49
(Proposed).** Refines D-342, D-343, D-344 and D-347.

1. *When the sender was chosen.* `sender_since` sits outside the signed
   note too, and the sender starts its own record afresh when it changes
   (D-344). It is now believed only when the channel's person or a member
   with an owner's device wrote it (as D-343's three fields). A value
   anyone else wrote is ignored: the sender keeps its record (where it had
   got to, the daily cap, the retries) and does not start again. A
   believed value later than the sender's own clock counts as now, so a
   start in the future (a phone with a fast clock, or on purpose) never
   silences a channel until then. Saving a channel from the app as its
   person or an owner makes the start theirs again, from that moment.
2. *Said, not silent.* When the sender treats a channel as paused, or
   sends it without details, only because the change that unpaused it or
   switched details on came from someone who may not make it (including an
   owner who has since lost every owner's device), the channel's status
   says so in plain words: "Treated as paused: it was last changed from a
   device that may not change this person's channel. Open it and save it
   again to resume." and "Sent without details: they were switched on from
   a device that may not change this person's channel. Open it and save it
   again to send details." The app shows it as the channel's status line.
   Saving the channel again from the person's (or an owner's) device
   writes those fields again even when they are unchanged, so that the
   sender believes them; the words go once the sender does. The app shows
   a status only when the bridge's member wrote it, so the bridge writes
   it again as its own even when another member wrote the same words
   (review of PR #51).
3. *A name is checked by what it is.* The bridge looks a server's name up
   once, checks every address it gets, refuses the whole message (as "not
   allowed") if any fails, and connects to exactly the checked addresses:
   ureq connects to what its resolver returns and does not look the name
   up again; TLS and `Host` still use the name. Plain http: every address
   private (10/8, 172.16/12, 192.168/16, loopback, IPv6 ULA; not
   carrier-grade NAT 100.64/10), so `ntfy.lan` at a public address is
   refused. Never, by any scheme: link-local (169.254/16, fe80::/10),
   "this network" (0/8), unspecified, multicast, reserved (240/4) or
   broadcast, also when carried inside an IPv6 address (IPv4-mapped,
   IPv4-compatible, NAT64 64:ff9b::/96, 6to4 2002::/16); such an address
   typed as one is refused when saved. A name over https may be at a private address:
   an https address typed as a private one is already allowed, so refusing
   it by name would protect nothing and would break the common home setup
   of a real domain name with a home DNS entry. No request uses a proxy
   from the environment, https included: through a proxy the proxy looks
   the name up, so the check would see only the proxy's address (review
   of PR #51). A bridge that can reach the internet only through a proxy
   cannot send to other apps.
   What still leaks is unchanged and documented (SECURITY.md): the class
   of an answer tells a household member whether something at a private
   address answers HTTP.
4. *Only a bridge that can send is offered.* The roster says nothing about
   what a device can do, so the bridge says it on its own member record:
   `can_send`, the bridge's device ids that send reminders to other apps
   (schema unchanged; left out when empty, so older devices read the
   record as before). The bridge writes it when it joins, before each
   sync and each round, and again at once if someone else's change to it
   wins. The app offers, and the core accepts as a sender, only a Home
   Assistant device listed there by its own member (another member cannot
   list it). An older bridge never writes it, so it is not offered, and
   the settings say "Update the Home Assistant bridge to send reminders to
   other apps"; a channel already sent by one says so too. An older app
   that edits the bridge's member record drops the field; the bridge
   writes it again within a minute.

**D-364 Which device is the bridge is the owners' word, in the roster
(Proposed; review of PR #51, Medium).** Refines D-342, D-343 and D-363.
Until now a device was offered as a sender because its member record said
Home Assistant and (D-363) listed it in `can_send`, and it had a name; a
member writes all three about themselves, so a member could make their own
phone look like the bridge, be chosen, and receive someone's sealed
details (a Matrix access token is the whole account). Now the signed roster
says it: an entry may carry `bridge: true`, set by the owner's device when
it pairs Home Assistant (the invitation says so), so it is signed by an
owner like everything else in the roster. Only a member's device can be
marked. The app offers, and the core seals details to, only a marked
device; `can_send` then only tells a bridge that can send from an older
one (D-363). Older devices and servers ignore the field and accept versions
that carry it; an older device that writes the next version drops it, so a
device counts as the bridge when any version of the chain marks it, and
versions are compared with the mark set aside. Households paired before:
the next owner's device to sync marks, in one new roster version, each
member's device whose member record says Home Assistant *and* whose kind
was written by a member with an owner's device (the owner who paired it;
pairing writes it). A member who set their own record to Home Assistant
wrote the kind themselves, so their phone is never marked. Nothing is
asked of the owner. Until an owner's device has synced once, a bridge
paired before is not offered for new channels, but it goes on sending the
ones it has: the bridge does not check its own mark, which would protect
nothing (a disguised phone runs whatever code its owner likes) and would
stop working channels. Channels already sealed to a disguised phone are
not found or undone. (Refined by D-365: marks can be taken away, and a
device counts as the bridge by the latest marks, not by any version.)

**D-365 An owner can take a bridge mark away (Proposed; review of PR #52,
LOW 1 and LOW 2).** Refines D-364. Under D-364 a mark, once given, lasted
as long as the device: a mistaken mark, or one an owner gave and was then
demoted (a member's tablet whose member record that owner set to Home
Assistant), kept the device offered to everyone. And owners' devices gave
marks silently.

- *Marks are stated, not accumulated.* A roster version may say
  `bridge_marks: true`: it states every mark, so a device it does not mark
  is not the bridge. Every device that knows this writes it in every
  version it signs, carrying the current marks over (`state_marks`). An
  older device's version, without it, can only add a mark for a device no
  earlier version marked (which is all a D-364 device ever does); it can
  neither drop a mark nor bring back one an owner took away. The marks are
  read version by version (`bridge_marks`): the latest stating version,
  plus such additions after it. Signed by an owner like every version;
  older devices and servers ignore the field.
- *The owner sees and decides.* The device list (Sync and devices) shows
  "Home Assistant bridge" only on a marked device, and to owners a "Not
  our bridge" button on it, with a plain warning: it is no longer offered,
  the reminders set up to be sent by it stop and must be set up again, and
  if it never was the bridge the tokens or links entered for it should be
  changed at those apps (it could read them). A device marked once and
  then unmarked, or whose member says Home Assistant, offers owners "This
  is our bridge". Members see neither.
- *Taken away stays away.* An owner's device never marks on its own a
  device whose mark an owner took away, even when an owner writes its
  member's kind again; only "This is our bridge" marks it again.
- *What stops.* The app no longer offers it, and the core seals nothing to
  it. A bridge whose own mark was taken away sends nothing and writes on
  each of its channels: "Not sent: an owner said this device is not the
  household's Home Assistant bridge. Choose the bridge and enter the
  details again." The app says the same on such a channel ("… is no longer
  this household's Home Assistant bridge, so these are not sent") and
  turns off Send a test. A bridge never marked (paired before D-364, no
  owner synced since) still sends as before.
- *Not silent.* An owner's device that cannot publish a mark it should
  says so once in its log (the kind of error only) and tries again at the
  next sync.

## Preview release (2026-12-04)

**D-366 A public preview before the stores and hosting (Owner,
2026-12-04).** The first public test version comes before the owner sets
up app stores, hosting or accounts.

- *Web, on Cloudflare Pages.* The preview web app is published to the
  Cloudflare Pages project `housewright-preview`
  (`https://housewright-preview.pages.dev`) by a workflow run by hand on
  `main` (`.github/workflows/preview-web.yml`), with WE-3's response
  headers (`app/web-preview/_headers`). First planned for GitHub Pages; the
  owner chose Cloudflare after the review of PR #54 found that every Pages
  site of one GitHub account shares one origin, so the owner's other sites
  could read a tester's stored household data and the web build's sync
  keys. The Cloudflare token is kept only in the protected `preview-web`
  environment (main only, the owner approves each run). The app's own
  frame guard stays as a second line.
- *Android, a sideloaded package.* A release APK signed with a separate
  preview key (not the store key), attached to a GitHub pre-release
  (tag `preview-N`, never `v*`). Testers must remove it and install the
  store version when that comes (the keys differ), after saving a backup
  file and restoring it.
- *Local only.* No hosted sync: paid hosting is hidden in preview builds
  (the Hosting card, sign-up, plans and extras, and every link to them).
  Self-hosters may still point sync at their own server.

As built (Proposed): one build setting, `HW_PREVIEW=1` (or
`VITE_PREVIEW=1`), read by the interface's build only; the Rust core is
the same in every build. A preview build shows a small notice on every
screen: an early test version that may change; keep a backup file; don't
rely on it alone for safety checks such as smoke alarms (the template
intervals are not yet reviewed); and a "Report a problem" link to the
GitHub issues. The Android preview's version is `0.1.0-preview.N` with
version code N (`app/src-tauri/tauri.preview.conf.json`). Owner steps:
`docs/PREVIEW-RELEASE.md`.

The web notice adds two things only the web version has: reminders
arrive only while the page is open, and Safari may delete a site's data
after 7 days without a visit.

**D-367 The web typesetter is built for size (Proposed; first web preview
deploy, 2026-12-05).** Cloudflare Pages refuses any file over 25 MiB, and
the typesetter module (`web-binder/`, Typst, D-80) was 30.8 MB, so the
first preview deploy failed. It is now built with its own Cargo profile,
`wasm-size` (size optimisation, whole-program link-time optimisation, one
code unit, no debug info), and `wasm-opt -Oz`: 22.9 MB. Only this module
uses the profile; the main web module and the apps are unchanged. Printing
may be a little slower, which matters less than loading. Both the CI web
job and the preview workflow fail the build if any file in `dist-web` is
over 25 MiB, so this shows up on a pull request, not at deploy time. If
Typst grows past the limit again, the next step is serving the module
compressed and unpacking it in the page.

## Home details (2026-12-05)

**D-368 One screen to change what first run set up (Proposed,
2026-12-05).** Until now a wrong ZIP code, name or time zone from first
run could only be fixed by redoing every home question. *More → Home
details* (first under Settings, and linked beside Redo) shows each value
with a Change button that edits it in place: the ZIP code first (with the
frost dates it gives), this home's name, your name, the household name and
time zone, then each answer about the house as a short line.

- *ZIP code.* Saving a new one moves seasonal jobs to its frost dates.
  Clearing it, or saving one we have no climate data for, puts the home
  back on general dates, so jobs never keep following the old ZIP code. A
  home that never had a ZIP code keeps its climate, because the command
  line can set frost dates directly.
- *Time zone.* One choice changes both the home's time zone and the
  household's default, so due dates and reminder times agree. Only real
  time zone names are accepted.
- *An answer.* Saving one runs the same step as the home questions: it can
  add things and suggested jobs (switched off), and never removes any.
- *Who may change what* (enforced by the core's API, as for every role
  rule; sync only checks who wrote a change, docs/SECURITY.md): household
  name and time zone, owners only; ZIP code, home name and answers, owners
  and members (as for editing a home); your own name, anyone who is a
  person in the household, only their own and only the name. Names are not
  part of the signed member list, so renaming yourself changes nothing
  there. Others see why a value has no Change button.

**D-369 "Get to know your home": a deeper, optional questionnaire that
fills in the binder (Proposed, 2026-12-05).** The owner asked for a
follow-up to the ten first-run questions that goes into more depth, need
not be done at setup, collects what the house binder prints, and jogs
people's memory for quirks. *More → Get to know your home* (beside Home
details, "Fills in your binder") opens a list of topics, each with its
progress ("4 of 9"): In an emergency, Utilities and accounts, Sizes and
supplies, Systems and their ages, Outside, Quirks only you know, and People
to call. Inside a topic it asks one short question per screen, each with an
example answer, like the home questions. Skip, Back and Done for now are
always there; every answer is saved the moment it is given, can be looked
at and changed later, and a finished topic says so and goes back to the
list. There are 77 short questions in all, fewer for most homes: those about gas, oil, a well, septic,
a pool, a sump pump, a chimney, the roof and the yard are asked only when
the home profile or a recorded thing says the home has them (the same
detection as the facts sheet's suggested prompts).

- *Nothing new is stored.* Each answer becomes a record the binder already
  prints, so it syncs like any other: where-is and size and age answers are
  home facts (the facts sheet's own prompts keep their keys, so one answer
  serves both; a new "Systems and ages" facts group holds the ages);
  utilities are a provider fact plus, if given, a separate account-number
  fact; memory joggers are quirk notes about the house, a room or a thing,
  starting with a short lead-in ("Breaker that trips: …") so the printed
  line reads on its own, and as many as wanted; people are contractors in
  "Who to call" (plumber, electrician, heating and a helpful neighbor also
  on the emergency page). A skipped question is simply unanswered, and this
  device remembers the skip so it is not offered first again.
- *Private things stay sealed (D-41).* Hidden keys, who holds a spare key
  (a sealed fact, never a contractor, since contractors print in the main
  volume), the alarm code, the Wi-Fi password, account numbers and
  "something important tucked away" are always kept for the sealed volume:
  the "Private" box shows ticked and cannot be unticked, and the core
  ignores an attempt to. Other answers may be unticked, but the core still
  seals any whose words sound like a code, combination, password or hiding
  place, as on the facts sheet and Quirks.
- *Asked calmly (P3).* Once first run is done, Today shows one card, "Fill
  in your house binder, a few questions at a time", with Start and Not now,
  until about half is answered. Not now hides it for 30 days on that
  device. The binder screen and Home details link to it too.
- *Who may answer:* owners and members, as for Home details' answers
  (D-368), enforced by the core's API. Limited members can see what is
  recorded (private values hidden, as everywhere) but cannot answer.

## The binder's look and an evergreen binder (2026-12-05)

**D-370 The binder's visual system and evergreen content (Proposed,
2026-12-05).** From the owner's two requests: the binder read "like a
blank legal document", and it should hold up when printed only once a
year or every other year. Refines D-81, D-84 and D-87; D-42's printed-on
date and change tracking (Owner) are unchanged.

*Look.* One primary accent (deep teal) and seven section accents, each
defined once in the typesetter's fixed prelude with a dark shade for text
and a light tint for backgrounds: Emergency red, Safety plum (changed from
red by D-371, so a routine check never reads as an alarm; red stays for the
emergency page and real warnings), Water blue,
Electrical amber, Heating and cooling warm red, Outside and Yard green,
Records (facts, plans, history, documents) slate, Sealed purple. Each
section opens with a tinted band, a left bar and its icon; every page's
footer carries the section's icon, short name and page number ("Water 3"),
the binder's name and "Printed November 2026". Things are cards with a thin
border and a tinted title strip; tables have a tinted header and very
light zebra rows; label columns are in the section's dark shade; "Good to
know" (quirks, how to keep the binder current) is a tinted box with an
icon; why a life-safety job matters is one quiet line with a small shield
in the section's colour and its source in small type (a red box is kept
for the emergency page and real warnings). The room is not repeated when
a location note already starts with it, and the app's own choice words
("Gas") start with a capital; household text is printed as written.

*Print safety.* Text is always dark (ink, or an accent's dark shade) on
white or on a tint of 92 to 97% lightness, so it stays readable on a black
and white laser printer (checked with a grayscale render). Colour is never
the only signal: every coloured element also has an icon or a word.
Solid fills are left out; colour comes from thin bands, rules, left bars
and light tints, to save ink.

*Icons.* 32 line icons from Lucide 1.8.0 (ISC; the few derived from
Feather are MIT), about 11 KB, in `crates/binder/icons/` with their
licence, listed in docs/THIRD-PARTY.md. They are compiled into the
renderer like the fonts and read by name inside Typst's closed world
(D-80), so nothing is fetched and the web typesetter grows by about 11 KB
(D-367). Only our own code names an icon; household text never does.
Household text still only ever reaches Typst as a string literal.

*Covers.* A main volume opens with a cover: the home's name, the household
(left out of the handover edition), a house drawing, the edition, "Printed
<month year>", what is inside with each section's icon, and a red box
"In an emergency, turn to the next page". The emergency page is now the
page after the cover rather than page 1 (refines D-81); the emergency
edition alone has no cover. The owner confirmed this order on 2026-12-05 (noted on D-42 and D-81). The sealed volume's cover is framed in purple
with a lock, "SEALED" and "Keep in a safe place", and lines to write when
and by whom it was sealed and where it is kept. The emergency page keeps
its layout and fit rule (D-81, D-310), with a red opener, a large icon
beside each shutoff and action, and "Who to call" in a tinted box with a
phone icon.

*Evergreen.* Nothing printed is relative to the day of printing:
- "The next 12 months" becomes "Through the year": every switched-on job
  grouped as all year round, spring, summer, fall and winter (by the
  home's hemisphere), every few years, and when it's needed (including one-offs); within
  a season by month. Each line says how often in words without a year
  ("Every 3 months (Feb, May, Aug, Nov)", "Every year before the first
  frost (around Nov 17)", "Every 3 years, around November"), and has a
  "Last done" line to write on. The months come from the schedule, the
  climate and the engine's own projection; the engine is unchanged.
  Day and week intervals of six weeks or more are rounded to months
  ("About every 6 months") and placed like month intervals. Intervals
  that drift through the year (18 months, 400 days) name no month. A
  frost job without frost dates for the home goes under fall (or
  spring) with no date. A one-off says "Once (not done yet)" with a
  "Done on" line, under "When it's needed", never its due date.
- Thing cards and their jobs never print a due date: each job says how
  often in the year-round wording ("Every fall", "Every year, around
  October"), when it was last done (a month) with a line to write the
  next time, how long it takes and who looks after it. "Was due" and
  "Next due" are gone from the main volume; the year-round schedule
  answers D-42's "what's due next" without going stale.
- Ages are dates: "Installed May 12, 2017", not "about 9 years old"; the
  handover "At a glance" page drops its Age column. "Last done" and "Last
  serviced" give the month and year. Nothing says "overdue".
- History keeps the 3 most recent entries per job (with notes, unless notes
  are left out of the edition) and two blank rows under each, then an
  "Other work" table of blank rows, so the paper copy is a log between
  printings. This replaces the 60 most recent entries.
- Each thing's card ends with two lines, "Notes since printing".
- The printed-on date reads "Printed November 2026" in the footer and on
  the cover (inventories and inspections keep the full date). "About this
  binder" says it is made to last a year or two, to write changes in the
  blank spaces, and to reprint every year or two or just the changed
  sections.
- The reprint reminder (D-87) may be every 1 or 2 years.

The sample household's full binder went from 32 to 38 pages (cover,
cards' note lines, the history's write-in rows).

## The app's look (2026-12-05)

**D-371 The app's look: "Swatch, built clear" (Owner, 2026-12-05).** The
owner compared six visual directions and chose G, "Swatch, built clear":
the printed binder's section colours and icons (D-370) on a high-legibility
base. What the app does is unchanged; this is iconography, small layout
changes and colour. Refines D-324 and D-351; D-370's binder is unchanged.

*Tokens* (`app/src/app.css`). Light: page #f5f6f5, card #ffffff, tinted
card #eef1f4, text #1a1f24, quiet text #4d5660, edges #7d868e, the one
action colour #263340 (dark slate) with white on it, attention #7a4f10.
Dark is off-black, never pure black: page #121518, card #1b1f23, tinted
card #232a31, text #eceff1, quiet text #aab2b9, edges #6d777f, action
#d5dde6 with #121820 on it, attention #e6b766. Sections, each a colour on
a soft tint, light / dark: Water #1f6fb2 on #e4eef8 / #8cc0ee on #1d3448;
Heating #a8481a on #f8e9df / #f0a074 on #40291c; Electrical #8a5a0e on
#f6ecd9 / #e9bb6b on #3b2f18; Safety plum #7a3f8f on #f2e8f5 / #d9a8ec on
#3a2742 (changed from G's red after the second review: red on a routine
monthly check reads as alarm; the printed binder's Safety section changed
with it, dark shade #5c2a6e, and red stays only for its emergency page and
real warnings); Outside and Yard #3a7535 on #e6f1e4 / #97d08f on #22361f; and,
added from the binder, Appliances teal #1f6f78 on #e4f1f2 / #86cdd3 on
#183639, and Structure, Other and Records slate #4a5d70 on #e9eef2 /
#b6c3cf on #263039. "Stronger contrast" (D-324) darkens text, edges
(#4f5961 light, #a3acb3 dark, drawn 2px wide) and the action colour, and
uses the binder's dark shades for section colours in light mode (#154a78,
#84331a, #714a0c, #5c2a6e, #1c5233, #124a50, #2c3a47) and paler ones in
dark mode.

*Contrast*, computed with the WCAG formula. Text: 4.5:1 or better
everywhere; the lowest are quiet text on a tinted card (6.6:1 light, 6.8:1
dark) and a section colour on a card (Water 5.3:1 light; Safety plum 7.2:1 light
and 8.5:1 dark; every dark one over 7.8:1). Icons on their tint: 3:1 or better (lowest Water 4.5:1 light,
6.4:1 dark). Card and control edges: 3:1 or better against both the page
and the card (WCAG 1.4.11): 3.4 and 3.7 light, 4.0 and 3.6 dark, 3.3 and
3.2 on a tinted card; with Stronger contrast 6.3 or better. The current
tab's outline and Done's fill are the action colour, over 12:1.

*Type.* Figtree, a variable font (SIL OFL 1.1), bundled in
`app/static/fonts/` from the npm package `@fontsource-variable/figtree`
5.3.0 (Latin and Latin Extended, upright) and never loaded from the
network; the system font is the fallback. All sizes stay in rem, so
Standard, Large and Largest (17, 20, 23px) still scale everything.

*Icons.* The binder's Lucide icons (ISC; MIT for those from Feather) in
`crates/binder/icons/` are the only source: the app imports the same
files at build time, so app and binder never drift. Eight app-only icons
were added to that folder (tabs, check, clock, plus, search, chevron,
sync, settings). An icon is always hidden from screen readers and drawn
in the text colour, and always sits beside a word, except chevrons and
the section chip beside a card's words.

*Sections.* A thing's kind maps to the binder's section exactly as the
binder does it (`text.rs` `category()` for names, `typeset.rs` `look()`
for colour and icon); `app/src/lib/sections.ts` mirrors both, and a test
reads the Rust files so the two lists stay in step. Tasks carry their
thing's kind (`category` on a card); a task with no thing is Other.

*Layout.* Bottom tabs have an icon above each word; the current one has a
1.5px outlined pill and a bolder word, not colour alone. Task cards: a
38px icon chip in the section colour on its tint, the section's name
above the title, the details and the due line as before, then full-width
48px Done (the one filled button: dark slate in light mode, light slate
in dark) and Later, a bordered button with a clock. A suggestion's Add is
a bordered button, never filled. House: group headings by kind carry a
dot in the section colour beside the word; each thing has its chip, name,
a detail of at most two lines and a chevron. Chosen options (List, By
room, Everyone or Mine, text size) use the same outlined pill. Today has
one plain line under its title when the home has a ZIP code: the season
and the next frost landmark ("Early winter · frost likely until around
Mar 30" for 19103), from the climate the ZIP code already gives; with no
ZIP code there is no line, since the hemisphere is unknown. It has a small
snowflake, sprout, sun or leaf. No floating buttons,
no overlays, nothing animated (and `prefers-reduced-motion` turns off any
transition), and nothing red in the app. Focus rings are a 3px
outline in the action colour, offset 2px.

*Second review (2026-12-05).* After a review of the real screens:
Safety became plum (above). Today has the date above its title; "Do one
now" became "Walk me through one job", a quiet full-width row with an
arrow, apart from the cards; on Today "Due today" and "Due now" go without
saying (screen readers still hear them), the details are one line, and a
thing the title already names is not repeated; at Large and Largest the
season line uses fewer words and never wraps. About four jobs fit on a
390×844 phone at Standard text and two at Largest. House has a search
field with Add a thing beside it, List or Floor plan and By room or By kind
as joined controls on one row, and Home facts after the list. Joined
controls no longer clip their contents, so focus rings show in full. "Get
to know your home" topics have icon chips and chevrons. Section labels and
group headings are sentence case at 0.85 to 0.9rem, not small capitals.
"Every 1 month" reads "every month". Sticker codes need no special face:
their alphabet (Crockford base 32) has no I, L, O or U, and typing those
letters is read as 1, 1, 0 and V.

## Open questions for the owner

- **Q-01** Formal trademark check of "Housewright" (USPTO) before any app store
  listing.
- **Q-02** Template library license. Proposed: CC BY 4.0 for template text (lets
  others reuse it, with credit), separate from the AGPL code.
  *Closed 2026-11-28: CC BY 4.0 (D-128, Owner).*
- **Q-03** Paid tier price and storage limits.
  *Closed 2026-11-28: per household, $5 a month or $50 a year, 25 GB, more in blocks (D-196, Owner; blocks D-207).*
- **Q-04** Who is the publisher on the app stores (personal name or an entity)?
  *Closed 2026-11-28: a business the owner has or will form, also the seller of hosting; `{{SELLER_NAME}}` until then (D-203, Owner).*
- **Q-05** Should the template library live in its own repository from the start,
  or in this one until it has contributors? Proposed: in this repo under
  `templates/` until v0.1, then split.
  *Closed 2026-11-28: a separate repository, `holdTheDoorHoid/housewright-library`
  (D-128, Owner); the bundled templates move there later.*
- **Q-06** Label reading's models (D-74) are CC BY-SA 4.0 and add about
  12 MB to the repository and the Android app. Proposed: keep them in the
  repository as is. Alternatives: Git LFS, or a pinned download at build
  time.
- **Q-07** The binder's emergency-page wording (D-81) is our own, generic
  guidance. Proposed: have it read once by someone with fire-service or
  gas-utility experience before a public release.
- **Q-08** Should a self-hosted server be open to anyone who can reach it,
  or need a registration token by default? Provisionally answered by D-105
  (token on by default, after the security review); the owner may revisit.
- **Q-09** Allow plain `http://` to a server on the home network
  (192.168.x.x) in release builds? Proposed: no (D-96); self-hosters put
  Caddy in front, as SELF-HOSTING.md shows.
- **Q-10** Do limited members need real cryptographic limits (D-98), for
  example a tenant on a shared phone? If so it is a project of its own.
- **Q-11** Opt-in research data (D-32) was planned "with Phase 6"; it was
  not built. Send it to the same sync server, or only to a project server?
- **Q-12** Publishing the Home Assistant pieces. HACS installs an
  integration only from a repository whose root holds `custom_components/`
  (or from a release zip), and Home Assistant's add-on store reads
  `repository.yaml` from a repository's root and needs built images.
  Proposed: a small public repository (for example
  `housewright-home-assistant`) that CI fills from
  `integrations/home-assistant/` on each release, plus add-on images on
  GitHub's container registry. Needs the owner's accounts and go-ahead.
- **Q-13** May a task be marked done from Home Assistant without naming a
  person (it then shows "via Home Assistant")? Proposed: yes, with an
  option to name a default person.
- **Q-14** Should the bridge's database and keys be encrypted at rest on
  the Home Assistant machine (for example with a passphrase kept in Home
  Assistant)? Proposed: not now; it would protect against a stolen disk
  but not against someone who controls Home Assistant, which is the
  realistic threat (see SECURITY.md).
- **Q-15** Floor plans: should a thing's pin always move it into the room
  it is dropped in (D-132, as built), or ask first? Proposed: move it and
  say so, since asking is a step and the room can be changed back.
- **Q-16** Should the emergency page show a small piece of the plan
  around each shutoff (D-42 says "plan snippets")? Built: the page names
  the floor and pin number and the plan page prints shutoff pins dark;
  a drawn snippet risks pushing the page past one page (D-81).
- **Q-17** Tracing over a PDF plan (D-134): rasterising a PDF page needs a
  PDF renderer (pdf.js on the web is a large third-party script; a Rust
  one would be a new dependency). Proposed: photos and screenshots only
  until someone asks.
- **Q-18** Should a strong recall match (model named in the recall) also
  send one notification, beyond the card on Today? Proposed: yes, once per
  new match, in the person's maintenance window; not built.
  *Closed 2026-11-28: yes, tiered (D-153, Owner).*
- **Q-19** "Same brand and kind of thing" recall matches (D-142) catch
  recalls that name no model, but some will not apply. Keep them (as
  built, marked "check the model numbers"), or show only model matches?
  *Closed 2026-11-28: keep them only for things with no model, as a quiet card with a prompt to add the model; nothing for things whose model is recorded (D-153, Owner).*
- **Q-20** Who sees a contractor's private rating and notes: the owner and
  members (as built), or the owner only?
  *Closed 2026-11-28: the whole household; each person rates; limited members only if an owner allows it (D-155, Owner).*
- **Q-21** Once recall checks are on, should the app check by itself (for
  example once a week when it is opened) instead of only on "Check now"?
  Proposed: yes, weekly, on the device; not built.
  *Closed 2026-11-28: yes, as often as is cheap: the sync server keeps the list, devices without sync check about daily (D-154, Owner).*
- **Q-22** The insurance inventory lists everything recorded, including
  parts of the house (roof, gutters) in one line per room. Should it list
  only belongings (appliances, electronics, valuables), or leave it to a
  per-thing "include in the inventory" choice?
  *Closed 2026-11-28: both: everything relevant to insurance, belongings included, with a per-thing choice that defaults on for things with a value or a belongings kind (D-157, Owner).*
- **Q-23** Library releases. The app reads updates from a `published`
  branch of `holdTheDoorHoid/housewright-library` (D-148), which does not
  exist yet: until it does, "Check now" says no updates have been
  published. Proposed: a release workflow in the library repository that
  runs `library-sync bundle --out published/` (or the same logic moved
  into libcheck) on each tag and pushes `latest.json` and the bundle to
  that branch. Needs the owner's go-ahead (it is the library repository).
- **Q-24** Sign library releases? Today an update is checked against a
  SHA-256 in a release note from the same host, plus every library rule;
  that catches damage, not someone who controls the library repository.
  Proposed: an Ed25519 key kept offline by the owner, the public key
  compiled into the app, before automatic checks are switched on by
  default.
  *Superseded by D-281 (2026-11-29, Proposed): built as proposed, with a spare
  key and expiry dates. Until the owner makes the key (Q-63) no update is
  accepted.*
- **Q-25** Automatic library checks: off by default (as built, D-148), or
  on once releases are signed?
- **Q-26** Some manufacturers serve their PDFs from another company's
  file host (a CDN), which D-151 refuses. Should the library format gain
  a per-brand list of manual hosts, or should the app keep sending people
  to the page?
- **Q-27** Should Home Assistant's device import link a family when the
  model number matches strongly? Proposed: no (as built): the thing's page
  asks, so the person confirms.
- **Q-28** Live outside ratings (D-156): showing Google or Yelp star
  ratings in the app needs the Google Places or Yelp API, a paid key, and
  terms that limit storing and showing their data. Proposed: leave it as
  links until the hosted service (Phase 11) exists, then decide whether
  it is worth paying for and how it would be billed.
  *Closed 2026-11-28: not now; keep the link-outs (D-205, Owner).*
- **Q-29** The recall feed is checked for shape, size, links and damage
  (D-158), but a server that lies could still invent a recall (whose link
  would lead to a page that does not exist on cpsc.gov) or hold one back.
  Proposed: once a week the device checks one recall from the feed, at
  random, against the CPSC directly, and says so plainly if they differ.
  Not built.
- **Q-30** One person with two phones gets the recall notification on
  both, because each device remembers its own (D-161). Proposed: record
  "notified" as a small synced record per person, recall and thing.
- **Q-31** The first check covers ten years, so an exact-model recall
  from years ago also notifies once. Proposed: keep it (a recalled heater
  is still a hazard, and it happens once); the alternative is a
  notification only for recalls from the last two years and a card for
  older ones.
- **Q-32** The insurance default includes things with only a price paid
  (D-163), not only a value as worded in D-157. Confirm, or count the
  value only.
- **Q-33** The hosted service's recall feed: D-31 listed recall alerts as
  a paid server-run extra, but the feed is now part of every
  self-hosted server. Proposed: include it in hosted sync at no extra
  charge.
  *Closed 2026-11-28: included at no extra cost; matching stays on the device (D-206, Owner).*
- **Q-34** Supplies and the binder: a "Supplies to keep on hand" page
  (filter sizes, batteries, bulbs) was asked for "only if cheap". It is
  not built; the shopping list and the Tools and supplies screen cover
  it in the app. Add it to the main binder?
- **Q-35** Should a household's own tasks (not from a template) be able
  to list what they need? Proposed: yes, with the same type-ahead as
  Tools and supplies; not built.
- **Q-36** Common tools not recorded ("check you have one") never go on
  the shopping list (D-172). Is that the right line, or should the first
  run of the shopping list ask once "do you have a step ladder,
  flashlight...?" to fill the inventory?
- **Q-37** Brand words in the synonyms: none are used (D-169), so
  "WD-40 Specialist Silicone" is matched only by "silicone", which also
  suggests bathroom silicone caulk (second). Allow a few generic-in-use
  trade names (WD-40, Shop-Vac) as synonyms, or keep the list brand-free?
- **Q-38** Tax categories: the cost CSV uses plain categories
  (maintenance, repairs, improvements) and gives no tax advice (D-183).
  Should a later version offer a mapping to US Schedule E lines (cleaning
  and maintenance, repairs, depreciation for improvements), checked by a
  tax professional, or stay out of tax entirely?
- **Q-39** Per-property access (D-187): do landlords need a member who
  sees only some properties (a property manager, a handyman for one
  building)? If so, with cryptographic limits (per-property keys) or as an
  interface filter only?
- **Q-40** The tenant page's emergency wording ("Smell gas: leave now…",
  D-180) is our own, like the binder's (Q-7). Have it read by someone with
  fire-service or gas-utility experience before a public release? Should
  the page also offer a local non-emergency number (311)?
- **Q-41** Should a stopped link's page show a message from the household
  ("We have a new link; ask us for it") or stay generic as built?
- **Q-42** Hosted service and links: on the paid hosted server (D-31) the
  operator serves the tenant page, so a changed page could capture what a
  tenant types (SECURITY.md). Is that acceptable as a promise, or should
  the page be published with a fixed hash (subresource integrity from a
  separate host, or a signed release) before hosted links are offered?
  *Closed 2026-11-28: a fixed, checkable, signed release that the household app verifies before offering hosted links (D-204, Owner; D-216).*
- **Q-43** Units: should costs and tasks be per unit too (D-185), for
  landlords who report per apartment?
- **Q-44** AI label reading's model (D-211): built with `claude-opus-5-5`
  (the reference default, about one cent a photo). Claude Haiku 5.5 is
  about twenty times cheaper and probably good enough for most labels.
  Choose, or ask for a small comparison on real label photos first.
- **Q-45** Storage blocks (D-207): 50 GB for $2 a month or $20 a year?
- **Q-46** Allowances and top-ups (D-208; none in the trial since D-221):
  50 texts and 30 label readings a month; top-ups of 100 texts for $3
  and 50 readings for $2. Confirm, or set other numbers.
- **Q-47** Refunds: Paddle, as merchant of record, has its own refund
  rules. Offer refunds for the unused part of a yearly plan? The terms
  draft leaves `{{REFUND_POLICY}}` for this and the lawyer.
- **Q-48** Backups keep a deleted household's ciphertext until the copy
  that holds it expires (about 120 days in the working bucket, and until the
  yearly replacement of the owner's copy; D-230). Shorter
  (30 days, less history to restore from) or as proposed? The privacy
  draft says `{{BACKUP_RETENTION_DAYS}}`.
- **Q-49** Texts outside the US (D-210 accepts only +1 numbers): Canada
  next, or wait for demand?
- **Q-50** Anthropic retention: ask Anthropic for zero data retention on
  the label-reading key, so photos are not kept for safety review either?
  Needs the owner's Anthropic account (docs/GO-LIVE.md).
- **Q-51** The tenant page release key (D-216): who holds the offline
  key, and where its backup lives. Until it exists only the page each app
  was built with is accepted, so updating the page on the server means
  waiting for every app to update.
- **Q-52** Losing the e-mail account: a payer who can no longer receive
  mail at the sign-in address cannot sign in. Proposed: a support
  process (prove control of the household by pairing a support-chosen
  code from an owner device), not built.
- **Q-53** One household per account (D-196 is per household; landlords
  keep several properties in one household, D-179). Should one account
  be able to pay for more than one household?
- **Q-54** Opt-in research data (Q-11): now that hosting exists, send it
  to the hosted server, or keep it off hosting entirely?
- **Q-55** Sign-in mail and harassment (review pass 4, R1; D-231): the
  per-mailbox e-mail totals (10 an hour, 30 a day) let a determined
  stranger keep a person from receiving sign-in e-mails, day after day;
  their sessions, syncing and Paddle's portal keep working, but a new
  device, sign-up, deletion or the server-copy download from a device
  without a session waits. Proposed follow-up: a "returning device" key
  given at each completed sign-in (32 random bytes, stored hashed, a year,
  revoked by "sign out everywhere" or deletion) with its own small budget
  (3 e-mails an hour, 6 a day per key) outside the shared totals. Build it
  before launch, after launch, or not at all?
- **Q-56** Swift for iOS (D-233): confirm the rule as written (only in
  the plugins' `ios/` folders and the Simulator smoke test; every rule
  stays in Rust), so it can be marked *Owner*.
- **Q-57** iPhone backups (D-235): the household's database and photos
  are in the phone's own backup (iCloud or a computer), as for any app,
  so a new iPhone keeps them. iCloud backups are encrypted by Apple, end
  to end only with Advanced Data Protection on. Keep them in the backup
  (as built), or exclude them so only Housewright's own sync and export
  hold copies?
  *See also (2026-11-29, SH-1): the same question applies to Android's
  cloud backup and phone-to-phone transfer. The keys that let a phone act as a
  household device are no longer in those copies (D-304 to D-309); only the
  household's data is. Answering this one answers that.*
- **Q-58** Buying hosting from the iOS app (D-240). App Review guideline
  3.1.1 asks for in-app purchase for digital subscriptions bought inside
  an app; on the US storefront, since the 2025 court ruling in Epic v.
  Apple, apps may also link to an outside checkout. Options: (a) keep the
  link to the Paddle checkout, US storefront only at first (D-06); (b) add
  Apple in-app purchase beside Paddle (Apple's commission, a second
  billing system); (c) no buying in the iOS app, sign-in only, and say
  that plans are bought on the web. Proposed: (a), checked by the lawyer
  and against the guidelines current at submission. Not built either way:
  the iOS app shows today's hosting screen.
- **Q-59** Push to the iOS app through APNs (D-238): wanted at all?
  Proposed: not for the first release; local reminders cover the promise.
- **Q-60** Export compliance. The app uses encryption beyond HTTPS
  (end-to-end encryption, D-15), so App Store Connect will ask whether it
  uses non-exempt encryption. Proposed: answer with the lawyer (likely the
  mass-market, publicly available open source route of the US export
  rules), then set `ITSAppUsesNonExemptEncryption` in `Info.ios.plist`.
- **Q-61** Minimum iOS version (D-236): 16.4 as built. Lower means
  testing the interface on older Safari; higher drops iPhone 8 and X.

*Added after the security review fixes (2026-11-29). Each is something only
the owner can decide or do. The fix notes and the reasons are in
[security-reviews/2026-11-29-fixes/](security-reviews/2026-11-29-fixes/).*

- **Q-62** Protect the GitHub branches and tags (CI-1, the review's
  highest-ranked item for the owner). Today anything can be pushed straight to
  `main`, or to the library's `published` branch, and no check has to pass.
  The settings are in `ci-supply.md`, in plain steps: a passkey or two-step
  login first; a ruleset for `main` that needs a pull request and the checks
  `check`, `deny`, `web`, `home-assistant` and `ios` (not `deny-app` until it
  has been green once, never `android`); a ruleset for release tags `v*`;
  "require actions pinned to a commit"; Dependabot and secret scanning; and
  fine-grained tokens for agents. Choice: do them (proposed), or leave some
  off. One caution: do not require review from code owners while you are the
  only maintainer, because GitHub would not let you approve your own pull
  request. Repeat the same on `housewright-library`, where `published` should
  also be writable only by the GitHub Actions app.
- **Q-63** Create the library signing key and adopt the offline signing
  routine (TL-1, D-281; answers Q-24). Nothing in the app can take a library
  update until this is done. You make two keys on a computer you trust (a
  main key and a spare), copy both files to a second USB stick kept
  elsewhere, never put them in GitHub, CI, e-mail or a cloud drive, paste the
  two printed public lines into `crates/crypto/src/library.rs`, and ship an
  app release. After that, every library release is read (`diff`), signed
  offline (`sign`), checked (`verify`) and uploaded by you, about every few
  weeks, and renewed within 90 days if nothing new is ready. Choice: take on
  that routine (proposed), or ship without library updates for now (the app
  keeps the library that came with it). Also decide who holds the second USB
  stick.
- **Q-64** May the library repository's publishing job be changed (CI-3,
  TL-1)? Today the job in `holdTheDoorHoid/housewright-library` builds about
  200 crates, without a locked list, while holding a token that can write to
  `published`. Proposed: it only builds the files and keeps them as a
  download; you sign and push them; a second small job may check a signed
  note and needs no secret. Its checker (`libcheck`) also needs the same
  pattern and domain rules the app now applies. This is a change to a
  repository outside this one, so it needs your go-ahead.
- **Q-65** How store signing keys will be kept (CI-5, SH-11, D-302). Proposed:
  a GitHub environment named `release` with you as required reviewer and
  releases only from protected `v*` tags; Google keeps the real Android
  signing key (Play App Signing) and CI holds only an upload key; an App Store
  Connect key with the lowest upload role for iOS. Choice: adopt that (then
  GO-LIVE and IOS-RELEASE already say so), or keep the keys somewhere else
  (say where, so the plan can be redrawn). The export-compliance answer for
  iOS stays Q-60.
- **Q-66** Confirm in Paddle's sandbox how customers are matched (HO-4,
  D-261). The server now makes one payment customer per household from the
  account's e-mail and names it on every checkout. The risk it answers
  (someone typing another person's e-mail at checkout and reaching their
  billing page) depends on how Paddle reuses customers by e-mail, which only
  your sandbox account can show. Steps are in GO-LIVE ("Paddle sandbox").
  Choice: run the check before launch (proposed), or accept the risk.
- **Q-67** May the Home Assistant add-on write to Home Assistant's own
  configuration folder (BR-1, D-297)? This is how its two tokens stay out of
  its log (the log is shown to every Home Assistant administrator and pasted
  into bug reports). Proposed: yes (`homeassistant_config:rw`; the add-on
  already holds the household's keys). The alternative is a read-only mount
  and the person copying the token by hand from the add-on's data folder,
  which on Home Assistant OS is hard to reach. Not yet seen working under
  Home Assistant's Supervisor.
- **Q-68** Confirm the Android lock-screen choice (D-296). You asked for a
  setting to hide reminder text on the lock screen, off by default. On
  Android it is built with the "secret" visibility (nothing at all on a locked
  phone), because "private" notifications still show in full under most
  phones' default settings. The cost is that no plain "a reminder is due" line
  shows on the lock screen itself. Choice: keep "secret" (proposed), or use
  "private" (a plain line on the lock screen, but some phones would still show
  the details); the change is one line. Seen on an Android 15 emulator on
  2026-11-29: with a PIN set and the setting on, the locked screen showed no
  Housewright reminder, and after unlocking it was there in full with both
  buttons (security-reviews/2026-11-29-emulator). Not checked on a real phone.
- **Q-69** Titles of sensitive things in hosted reminders (SY-2, D-244). A
  person who ticks "include titles" for an address sends the titles of every
  reminder there, including a task named after something marked sensitive.
  Proposed: leave as built (the person reads what is shared and ticks it per
  address). Alternative: always leave out the title of a task on a sensitive
  thing.
- **Q-70** Should a household always keep at least one owner on read (CO-1,
  D-270)? An unreadable role is read as *limited*. If the only owner's role
  becomes unreadable, nobody can change roles in the app until a device
  rewrites it. A member can already cause the same with a valid change
  (roles are an interface rule, D-98), so this is no new hole, but it is the
  one state the person cannot leave inside the app.
- **Q-71** Job links and photos of a hidden place (CO-10, D-287). When a
  thing's location note is sensitive, "where it is" is left out of a job link,
  but its photos can still go in, and a photo can show where the thing is.
  Leave photos out too (safer, fewer photos), or keep as built?
- **Q-72** A desktop guard against two windows (SH-16, D-293). Two desktop
  windows would open one database, which the core does not allow across
  processes. Fixing it needs a new dependency (`tauri-plugin-single-instance`).
  Desktop is not a shipped target today. Add it now, or when desktop ships?
- **Q-73** Trial size (HO-5, D-262). The disk guards stop a flood of free
  trials from filling the server, but each trial still has the 2 GB quota
  (D-201, Owner) and there is no cap on all trial storage together. Keep as
  built, or choose a smaller trial quota or a service-wide cap?
- **Q-74** Postmark bounce handling (HO-7). Bounced and complained-about
  sign-in e-mails should be fed back so the service stops sending to them.
  Needs your Postmark account; to be set up before launch or accepted as is.
  The sign-in mail harassment question is still Q-55.
- **Q-75** A build for the Home Assistant add-on image (CI-8). The add-on
  names an image that no workflow builds; its Dockerfile copies the whole
  folder and runs as root. Build it in CI (needs the choice in Q-12 about where
  it is published), or leave it to the first release.
- **Q-76** Which address serves the web app? The web app now refuses to be set
  up against its own address (WE-2), and hosting accepts sign-ins from a
  browser only from named origins (`--app-origin`, HO-7). Both need to know the
  web app's final address, and it must not be the sync server's own.

- **Q-77** Should a phone restored from a backup (or moved to a new phone) be
  able to join the household again without being emptied first, keeping its
  records and merging them? Today the steps are: back up, remove Housewright,
  install it again, join (D-307), because joining and restoring refuse a phone
  that already has a household. Merging needs a sync-protocol design of its own
  (re-sending records written by other members is refused by every device,
  D-104). The Android side of backups is Q-57 (SH-1).
- **Q-78** Background sync (D-316) is on whenever sync is on: each Android
  phone then connects to the sync server about once an hour even while the
  app is closed, so the server can tell roughly when that phone is on and
  online. Should background sync have its own switch on each phone (for
  example under Sync, on by default or off by default)?
- **Q-79** New problem reports in quiet hours (D-327). As built, a report
  the tenant marked as an emergency is told at once, even at night; any
  other waits for the end of the person's quiet hours. Keep that, or hold
  emergencies too (the tenant's page already tells them to call 911 and the
  numbers you chose first)?
- **Q-81** One link per contractor listing all their jobs (D-330), instead
  of one message with a link per job. It needs a new page release for
  hosting (D-216). Worth building?
- **Q-82** Reminders to other apps are sent only by an always-on device,
  today the Home Assistant bridge (D-342). For households without one,
  should a phone be able to send them too (Android only, from its hourly
  background step, so up to an hour late, and the phone would hold the
  tokens)? Or should the bridge be offered on its own, under a plainer name
  than "Home Assistant", for any always-on computer?
- **Q-83** New tenant reports (D-327) and recall matches (D-153) are not
  sent to other apps, because each device tells them once by itself
  (D-344). A landlord may want a new report in Telegram at once. Add them
  (the bridge would keep its own "told" list), or keep them in the app?
- **Q-84** Found while building D-346: a phone's own task reminder names
  the thing and the job even when the thing is marked private (only notices
  hide it, D-140), and it shows on the lock screen unless D-296's setting is
  on. Should the phone's own reminders follow the channel rule ("A job you
  marked private")?
- **Q-85** "Report a problem" stickers (D-355) last only as long as their
  link, and a year's link needs an Extend each year. Should a link made from
  the sticker screen last until move-out by default (renewed while the app is
  used, stopped by a move-out inspection), or stay opt-in as D-328 decided
  for links in general? Proposed: keep it opt-in, as built.
- **Q-86** Should the alert for a report sent from a sticker name the thing
  ("New report about the water heater")? It is the household's own word,
  but alerts reach the lock screen and, with titles on, hosted e-mail
  reminders (D-214). Proposed: no, as built; the report itself names it.
- **Q-87** The tenant page is now release 3 (D-356). Until the release key
  exists (Q-51) the hosted server and the apps must be released together.
  Make the key before hosting launches (then sign release 3), or accept
  releasing them together?
