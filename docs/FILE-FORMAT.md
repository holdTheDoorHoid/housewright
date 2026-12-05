# Housewright export format (version 12)

Housewright can write everything about a household to one JSON file and read it
back without losing anything. The format is documented here so that your data is
never locked in: another program can read it, and a script can produce it.

`hw export FILE` writes it; `hw import FILE` reads it into a new, empty
database. The code is `crates/core/src/export.rs`.

## Top level

```json
{
  "format": "housewright-export",
  "version": 8,
  "exported_at": "2026-11-27T17:00:00Z",
  "household_id": "01a21f65-3c12-72cb-92ba-a9ba73a49591",
  "entities": { "household": [ ... ], "member": [ ... ], "task": [ ... ] },
  "operations": [ ... ]
}
```

| Key | Meaning |
|---|---|
| `format` | Always `"housewright-export"`. |
| `version` | `10` (since tools and supplies; `9` in Phase 9b, `8` with the library hookup, `7` in Phase 9, `6` in Phase 8, `5` in Phase 7, `4` in Phase 5, `3` in Phase 4, `2` in Phase 3, `1` before). A reader must refuse versions newer than it knows. |
| `exported_at` | When the file was written (RFC 3339, UTC). |
| `household_id` | The household this file holds. |
| `entities` | The current state, grouped by kind. |
| `operations` | The full change history. Optional (see "Importing"). |

## Entities

`entities` maps a kind name to a list of rows, sorted by `id`. Kinds with no
rows are left out. Each row is:

```json
{ "id": "01a21f65-...", "deleted": true, "data": { ... } }
```

`deleted` appears only when true: deleted things are kept as tombstones so that
the history stays consistent. `data` is the entity's fields. A field that is not
set is absent (never `null`).

Identifiers are UUIDv7 strings, except templates, whose id is their slug
(`"water-heater"`). Dates are `YYYY-MM-DD`. Instants are RFC 3339 in UTC.
Money is `{ "minor": 12999, "currency": "USD" }` (minor units, so $129.99).

### Sensitivity

Anything that could be a code, an account detail or the location of valuables
carries `"sensitivity": "normal"` or `"sensitive"` (D-41). It appears either on
the entity itself (`fact`, `item`, `attachment`) or on a wrapped value:

```json
"serial": { "value": "SN1234", "sensitivity": "normal" }
```

The house binder uses this flag to decide which volume a value is printed in.
A program reading this file should treat `sensitive` values with care.

### Kinds and their fields

Required fields are in **bold**.

| Kind | Fields |
|---|---|
| `household` | **id**, **name**, **time_zone** (IANA), currency (ISO 4217; absent means USD), units (version 6: `imperial` or `metric`, how floor plans show lengths; absent means imperial), limited_see_opinions (version 9: `true` lets limited members see contractor ratings and notes, D-155), shopping_days (version 10: how many days ahead the shopping list looks, 1 to 120; absent means 21, D-173) |
| `member` | **id**, **name**, **role** (`owner`, `member`, `limited`), kind (version 5: `home_assistant` for the Home Assistant bridge, D-122; absent for people), can_send (optional, any version 12 file: a Home Assistant member's device ids, hex, that send reminders to other apps, written by that member itself, D-363; left out when empty), contact (wrapped), reminders `{quiet_hours: {start, end}, maintenance_window: {days, start, end}}` (times as `"HH:MM:SS"`, days as weekday names; D-59) |
| `property` | **id**, **name**, **time_zone**, **climate** `{hemisphere: north/south, first_frost_doy, last_frost_doy, hard_freeze}`, address (wrapped), units (version 11: apartments in one building, `[{id, name, rooms: [room ids]}]`; rooms in no unit are shared, D-185) |
| `floor` | **id**, **property**, **name**, level, background (version 6: `{attachment, at: {x, y}, width, opacity}`, a picture of an existing plan to trace over; `at` is its top-left corner and `width` its real-life width, in plan millimetres; `opacity` 0 to 100) |
| `room` | **id**, **property**, **name**, floor, outline (version 6: the room's shape on its floor's plan, a list of `{x, y}` corners in plan millimetres; a simple polygon) |
| `item` | **id**, **property**, **name**, room, parent (item id), category, make, model, serial (wrapped), purchased, installed, warranty `{expires, months, register_url, provider, transferable, reference (wrapped)}` (version 7: `months` is the warranty's length when given as one, counted from the earlier of `installed` and `purchased`, and `expires` is then worked out from it; `register_url` is an https link), location_note (wrapped), template, extra_fields, custom, sensitivity, price, value (version 7: Money, what it cost and the household's own estimate of what it is worth now), family (version 8: the appliance library model family the person confirmed, `"<brand>/<family>"` such as `"rheem/endeavor-central-ac"`, or `"none"` when they said none of the suggestions fit; D-149), insure (version 9: `true` or `false`, whether it is in the insurance inventory; absent follows the default: on for a belongings `category` or a thing with a price or value, D-163). Version 9 belongings use one of these `category` values and no template: `furniture`, `electronics`, `small_appliances`, `jewellery`, `art`, `tools`, `bikes_sports`, `instruments`, `collections`, `clothing`, `books_media`, `kitchenware`, `belongings_other` |
| `template` | the template, exactly as in `templates/README.md` |
| `task` | **id**, **property**, **title**, **owner** (member id), **priority**, **schedule**, **start** (date), item, room, window, steps, why `{text, source, link}` (version 8: `link`, an https page the advice comes from, set for manufacturer guidance), minutes, completion_fields, template `{template, task}`, active, paused, not_applicable, guidance (version 8: `{family, follows: "maker" or "generic"}`, the person's choice between the manufacturer's and the usual advice for this task, D-150), contractor (version 11: the contractor the job is handed to; the task keeps its one named `owner`), cost_category (version 11: `maintenance`, `repair` or `improvement`, the default for its completions' costs, D-183), unit (optional, any version 11 file: the id of one of the property's `units` the job is for, when not clear from its room or thing, D-326; left out when absent) |
| `completion` | **id**, **task**, **by**, **at**, notes (wrapped), cost, values, contractor, attachments, voids, done_by (version 5: the member it was done for, when `by` is the Home Assistant bridge), via_link (version 11: the `share_link` a contractor reported it through; `by` is the member who confirmed it, D-184) |
| `snooze` | **id**, **task**, **by**, **at**, **until** (date), reason (version 10: `store_trip` waits for the next hardware-store trip; a later `store_trip_done` record ends it early and is read as part of it, not as another snooze, D-174) |
| `meter` | **id**, **key**, **name**, **unit**, item |
| `meter_reading` | **id**, **meter**, **at**, **value**, **by** |
| `contractor` | **id**, **name**, trades, phone, email, licence and insurance `{number (wrapped), expires}`, private_rating (1-5), notes (wrapped), emergency (version 4: `true` puts them on the binder's emergency page), company, website, service_area, would_hire_again (`true`/`false`), private_notes (version 7). `private_rating`, `would_hire_again` and `private_notes` are the household's private opinion (D-136): never printed, never sent to Home Assistant or a server extra. They are in a full export, which is the household's own data. From version 9 ratings are per person (`contractor_rating`) and notes are dated household notes (`contractor_note`); these three fields are kept and still count (D-162). |
| `contractor_rating` | (version 9) **id**, **contractor**, **member**, **at**, rating (1-5), would_hire_again (`true`/`false`). One per person and contractor; the id is derived from the two (D-162). The household's opinion: never printed or sent outside the household. |
| `contractor_note` | (version 9) **id**, **contractor**, **by**, **at**, **text**. Append-only; removed with a tombstone. Like `contractor_rating`, never printed or sent outside the household. |
| `attachment` | **id**, **sha256** (hex), **name**, **media_type**, **size**, **kind** (`manual`, `receipt`, `warranty`, `photo`, `other`), **about** `{kind, id}`, sensitivity, thumb_sha256 (hex, photos), width, height (pixels), by (member id), at (instant), source (version 8: the https link a manual was downloaded from, D-151) |
| `note` | **id**, **about** `{kind, id}`, **by**, **at**, **text** (wrapped). A note about a `property`, `room` or `item` is a "quirk only you know", printed in the house binder (main volume, or the sealed volume when sensitive). |
| `fact` | **id**, **property**, **category** (`shutoffs`, `sizes`, `finishes`, `access`, `utilities`, `other`), **label**, **value**, **sensitivity**, key (the suggested question it answers, e.g. `water_main`; `sealed_volume_location` is where the binder's sealed volume is kept, always normal so the main binder can print it), room, pin (version 6: the `plan_pin` showing where it is) |
| `profile` | (version 2) the answers to the home questions, one per property: **id** (the property's id), home_type, built, zip (wrapped), heating `[...]`, cooling `[...]`, water_heater, water_supply, sewer, features `{basement: true, ...}`, smoke_alarms, smoke_power, co_alarms, **people** `{adults, children, older_adults, pets}`. A missing answer means "not sure". Values are the snake_case names in `crates/core/src/profile.rs`. |
| `suggestion_answer` | (version 2) **id**, **property**, **key** (`ask:<template id>` or `task:<task id>`), **answer** (`added`, `not_for_us`, `later`), **by**, **at** |
| `completion_detail` | (version 3) **id**, **completion**, **by**, **at**, costs `[{kind: parts/labour/contractor/other, amount: Money}]`, values (as completion `values`), contractor and contractor_cleared (version 7: who did the job; the latest detail that has either decides, `contractor_cleared: true` meaning "not a contractor"; otherwise the completion's own `contractor`), category (version 11: `maintenance`, `repair` or `improvement`; the latest detail that has one decides, otherwise the task's `cost_category`, otherwise maintenance, D-183). Added after Done. For one completion, the latest detail that has `costs` gives its costs (an empty list clears them); values are overlaid in order. |
| `binder_print` | (version 4) **id**, **property**, **edition** (`emergency`, `full`, `handover`, `succession`), **volume** (`main`, `sealed`), **by**, **at**, **printed_on** (date), **sections** `{section key: fingerprint}`. A record that a binder PDF was made, holding a hash of what each section printed, so the app can say which sections changed since. The latest record that includes a section counts for it. |
| `wall` | (version 6) **id**, **floor**, **a**, **b** (its two ends, `{x, y}` in plan millimetres), thickness (millimetres; absent means 115) |
| `opening` | (version 6) **id**, **floor**, **wall**, **kind** (`door`, `window`, `gap`), **offset** (millimetres from the wall's `a` end to its near edge), **width**, swing (doors: `{hinge: a/b, side: left/right}`, the side seen looking from `a` to `b`) |
| `plan_pin` | (version 6) **id**, **floor**, **at** (`{x, y}`), item (a thing), label, wall (when it sits on one), sensitivity. A pin holds a thing, a label, or both. |
| `plan_label` | (version 6) **id**, **floor**, **at**, **text**, sensitivity |
| `recall_dismissal` | (version 7) **id**, **item**, **recall** (the CPSC recall number), **by**, **at**. "Not mine": this recall does not apply to this thing. A record; deleting it (a tombstone) shows the match again. |
| `supply` | (version 10) **id**, **name** (the household's own, often a product name), types (the vocabulary kinds it counts as, ids from `supplies/types.toml`, such as `silicone-lubricant`), status (`have`, `low` or `out`; absent means `have`), location (free text: where it is kept), room, count (for counted kinds), attr (its size or part number, such as `16x25x1`). Edited in place. Not sensitive; never printed (D-171). |
| `share_link` | (version 11) **id**, **kind** (`report` or `job`), **property**, unit (a unit id), task and contractor (job links), **label**, **server** (the sync server's base URL), **server_id** (32 hex), **secret** (wrapped, always sensitive: the link secret, base64url), **private_key** (wrapped, always sensitive: the link's P-256 private key, base64url), signing_key (2026-11-29: wrapped, always sensitive: the link's ECDSA P-256 signing key, base64url; absent on links made by test builds before manifests were signed), manifest_version (2026-11-29: a number that grows with every manifest sent; absent means 0), **shares** `{title, areas, emergency: [[label, phone]], note, job: {title, place, steps, notes, needs, photos: [attachment ids]}}`, **created_by**, **created_at**, **expires**, revoked_at, until_move_out (`true` for a report link that household devices renew until a move-out inspection ends it, D-328; left out when false). Edited in place (stopped, extended). See SECURITY.md for what the secrets do. |
| `link_report` | (version 11) **id** (derived from the link and `server_report`), **link**, **kind**, **property**, unit, **server_report** (32 hex), **received_at**, **by** (the member whose device imported it), area, urgency (`emergency`, `soon`, `whenever`), **text** (what the sender wrote, cleaned, untrusted), name and contact (wrapped, sensitive), contact_pref (`text`, `call`, `email`, `link_only`), photos (attachment ids, `about` this report), done (a job update saying the work is done), **reply_secret** (wrapped, sensitive), status (`new`, `seen`, `scheduled`, `done`, `closed`), task, completion. Edited in place by the household; may be deleted (spam). |
| `link_reply` | (version 11) **id**, **report**, **link**, **by**, **at**, status, text. A record: what was sent back to the sender stays sent. |
| `inspection` | (version 11) **id**, **property**, unit, **kind** (`move_in`, `move_out`, `routine`), **date**, tenant, **rooms** `[{name, room, entries: [{label, condition (good, fair, poor, damaged, none), note, photos: [attachment ids]}]}]`, signatures `[{name, role, date}]`, notes, compare_to (an earlier inspection), **by**. Edited in place. |
| `notify_channel` | (version 12) **id**, **person** (whose reminders), **service** (`ntfy`, `gotify`, `telegram`, `discord`, `slack`, `matrix`, `pushover`, `webhook`), **label**, no_details (`true`: "A Housewright job is due" only; left out when false), **sender** (the sending device's id, hex), **sender_since**, sealed (wrapped, always sensitive: the service's settings and a per-channel secret, sealed to the sender with HPKE and signed by the sealing device, `{recipient, sealer, enc, ct, sig}`, bound to the id, person and service; no other device can open it, and the sender sends it only if the sealer belongs to the person or an owner), paused, **created_by**, **created_at**, test_asked, status (written by the sender only: `{device, last_sent, problem, problem_since, test: {asked, at, ok, words}}`). Edited in place; removable (D-343). |
| `template_fields` | (version 3) **id** (a template id), **fields** (field definitions the household added to every thing made from that template) |

`schedule` uses the same shapes as templates, plus two that only a real house
can have: `{"kind": "one_off", "due": "2027-03-01"}` and an `anchor` date on
`fixed`. Version 5 adds `{"kind": "triggered", "event": "leak"}` (also in
templates, D-118): due when the event is reported on the task's item; each
event is a `meter_reading` of that item's meter whose `key` is the event. Field definitions (`extra_fields`, `completion_fields`) use the template
field shape. Custom values (`custom`, `values`) map a field key to:

```json
{ "value": { "type": "choice", "value": "gas" }, "sensitivity": "normal" }
{ "value": { "type": "number", "value": { "value": 50.0, "unit": "gal" } }, "sensitivity": "normal" }
```

where `type` is `text`, `number`, `date`, `yes_no`, `choice` or `photo` (an
attachment id).

Completions, snoozes, meter readings, attachments, notes, suggestion
answers, completion details, binder prints, recall dismissals and link replies are records: they are never edited. A completion logged by mistake is cancelled by a later
completion whose `voids` is the mistaken one's id.

Attachments hold only a content hash (and, for photos, the hash of a small
thumbnail). The JSON export does not contain file contents; the full backup
does (below).

### Floor plans (version 6)

Plan coordinates are whole millimetres: x points right and y points
**down** (as on a screen). Each wall, opening, pin and label is its own
entity, so concurrent edits to different ones merge cleanly; within one,
fields merge last-writer-wins like any other entity (a wall's `a` and `b`
are separate fields). A room's `outline` is one field: concurrent
reshapes of the same room resolve to the later outline, whole (D-130).
A reader drawing a plan should skip an opening whose wall is missing or
deleted, and clamp an opening onto a wall that has become too short for
it (offset and width within the wall's length).

## Operations

The history is the list of every change, in merge order:

```json
{
  "id": "01a21f65-3c19-72d0-9d64-dfb753d77f15",
  "hlc": "000001a21ce06e00.00000000",
  "author": "01a21f65-3c12-72cb-92ba-a9b958a722fc",
  "kind": "household",
  "entity": "01a21f65-3c12-72cb-92ba-a9ba73a49591",
  "field": "name",
  "value": "The Testers"
}
```

| Key | Meaning |
|---|---|
| `id` | Unique id of this change. |
| `hlc` | Hybrid logical clock: 16 hex digits of milliseconds since 1970, a dot, 8 hex digits of counter. Sorting the strings sorts the clock. |
| `author` | The member who made the change. |
| `kind`, `entity` | What was changed. |
| `field` | A field name, or `$record` (a whole record written once), or `$deleted` (a tombstone). |
| `value` | The new value as JSON. `null` clears the field. |

To rebuild state from operations (the merge rules, D-13):

1. Ignore an operation whose `id` you have already applied.
2. Order operations by `hlc`, then `author`, then `id` (all as strings).
3. For an ordinary field, the latest operation in that order wins.
4. For `$record` (completion, snooze, meter_reading, attachment, note,
   suggestion_answer, completion_detail, binder_print), the
   record is the whole `value`, written once: if a second, different record
   claims an id that already has one, it is ignored (D-104). A reader
   rebuilding state should keep the first record it applies; replaying in
   clock order is what the app's import does.
5. `$deleted` marks the entity deleted forever; later edits do not bring it
   back. Completions, snoozes, suggestion answers, completion details and
   binder prints cannot be deleted; such operations are ignored. Attachments can be.
6. Field operations on record kinds, and `$record` on other kinds, are ignored.

The result does not depend on the order in which the operations are applied.

## Importing

`hw import` needs an empty database. Then:

- **With `operations`:** the history is replayed exactly, and the resulting state
  must equal the `entities` section, or the import is refused (this catches a
  file that was edited by hand inconsistently). The audit trail survives.
- **Without `operations`** (for example, a file produced by another program):
  each entity is written as new changes by the importing member, so the history
  starts at the import.

The importing device acts as the first `owner` member in the file.

## The full backup (ZIP)

A full backup (Settings, "Make a full backup") is one ZIP file:

```text
housewright-export.json   the JSON export described above, unchanged
blobs/<sha256>            the bytes of each stored file, named by their hash
README.txt                a short note for whoever opens the zip
```

Only blobs some live (not deleted) attachment uses are included, thumbnails
too. Photos are JPEG as stored (at most 1600 px on the long edge); PDFs are
byte for byte as added. To check a blob, compute the SHA-256 of its bytes:
it must equal its name. Restoring needs an empty database, checks every
blob first, then imports the JSON exactly as an import does. "Restore" also
accepts a plain JSON export, which brings back everything except file
contents. The code is `crates/core/src/backup.rs`.

## What is not in an export or a backup (Phase 6)

Sync's keys and settings are kept in the device's database (`sync_state`,
D-95) and are **never** written to an export or a full backup: not the
device's key, not the household key chain, not the recovery key (which is
not stored anywhere), not the server address. An export or backup is the
household's data in the clear, readable without any key; keep it as safe as
the sealed volume.
(Since 2026-11-29, SH-1: on phones the device's secret, the key chain and the
hosting sign-in are stored sealed under a key kept in the phone's Keystore or
Keychain. This changes only how they sit in the device's database, which no
export reads, so the file format is unchanged.)

How the two ways of getting data back relate:

| | Full backup (ZIP) | Recovery key |
|---|---|---|
| What it is | A file you keep (a USB stick, a cloud drive) | 36 characters on paper (the sealed volume) |
| Holds | Everything, readable by anyone who has the file | Nothing by itself: it unlocks the household on the sync server |
| Needs | Nothing else | The sync server, still running, and its address |
| Restores to | A fresh device, as a new, unsynced household (turn sync on again to share it) | A fresh device, as another owner device of the same synced household |
| Up to date | As of the day it was made | As of the last sync of any device |

A backup restored on a fresh device starts a new household history on that
device as far as sync is concerned: its operations are pushed as that
device's own when sync is set up on it. Restoring a backup into the same
synced household (merging it back) is not supported.

The downloaded US recall list (`recall_cache`, D-141) is public data kept
on one device only: it is not in an export or a backup, is not synced, and
is downloaded again when needed. So are the device's recall check state
and its record of which recall notifications it has planned (`meta` keys
`recalls_check`, `recalls_pushes`, `recalls_alert_list`; D-160, D-161).

The appliance library (D-147, D-148) is not household data either: the
copy that came with the app is part of the program, and a downloaded
newer version is kept on one device only (in its `meta` table), never
exported, backed up or synced. Only the household's own choices about it
are records: `item.family`, `task.guidance` and saved manuals.

### Link secrets in an export (version 11)

A `share_link` carries its link secret, private key and (since the
2026-11-29 security review) signing key, so an export (and
a full backup) can open and answer the household's tenant and contractor
links, like every other secret in it (D-188). Both are marked sensitive:
never printed, never in a notification, never sent to Home Assistant. Stop
links before giving an export to anyone else.

## Compatibility

New optional fields may appear in any version; readers should ignore fields
they do not know. Anything that changes the meaning of an existing field,
removes one, or adds a new kind bumps `version`.

- **Version 2** (Phase 3) added the `profile` and `suggestion_answer` kinds and
  the optional `hard_freeze` in a property's climate. Version 1 files import
  unchanged (tested with `crates/core/tests/fixtures/export-v1-phase2.json`,
  written by the Phase 2 code). A version 1 reader refuses version 2 files
  with a clear message rather than misreading them.
- **Version 3** (Phase 4) added the `completion_detail` and `template_fields`
  kinds and optional fields on `household`, `attachment` and `fact`.
  Version 1 and 2 files import unchanged (tested with
  `crates/core/tests/fixtures/export-v2-phase3.json`, written by the Phase 3
  code).
- **Version 4** (Phase 5) added the `binder_print` kind and the optional
  `emergency` field on `contractor`. Version 1, 2 and 3 files import
  unchanged (the Phase 3 fixture is also printed as a binder in
  `crates/api/tests/binder.rs`).
- **Version 5** (Phase 7) added the `triggered` schedule kind, `kind` on
  `member` and `done_by` on `completion` (Home Assistant, D-118, D-122).
  Version 1 to 4 files import unchanged. A version 4 program refuses a
  version 5 file; it would also fail to read a triggered task arriving by
  sync, so every device in a household should run the Phase 7 version.
- **Version 6** (Phase 8) added the floor plan kinds `wall`, `opening`,
  `plan_pin` and `plan_label`, and optional fields `household.units`,
  `floor.background`, `room.outline` and `fact.pin` (D-130). Version 1 to
  5 files import unchanged (the Phase 2 and Phase 3 fixtures still import
  in the core's tests). A version 5 program refuses a version 6 file, and
  it cannot apply plan operations arriving by sync, so every device in a
  household should run the Phase 8 version before anyone draws a plan.
- **Version 7** (Phase 9) added the `recall_dismissal` kind and optional
  fields: `item.price`, `item.value`, `warranty.months`,
  `warranty.register_url`, `contractor.company`, `.website`,
  `.service_area`, `.would_hire_again`, `.private_notes`, and
  `completion_detail.contractor` and `.contractor_cleared` (D-146).
  Version 1 to 6 files import unchanged (the Phase 2 and Phase 3 fixtures
  still import in the core's tests, and a version 6 export of a Phase 8
  household imports in the API's tests). A version 6 program refuses a
  version 7 file. Over sync it cannot apply a `recall_dismissal`, and when
  it saves a thing or a contractor it does not know the new fields, so its
  save clears them (a store writes only the fields it knows): every device
  in a household should run the Phase 9 version.
- **Version 8** (library hookup) added optional fields: `item.family`,
  `task.guidance`, `task.why.link` and `attachment.source` (D-152). No new
  kinds and no storage migration. Version 1 to 7 files import unchanged
  (the Phase 2 and Phase 3 fixtures still import in the core's tests). A
  version 7 program refuses a version 8 file, and when it saves a thing or
  a task it does not know the new fields, so its save clears them: every
  device in a household should run this version.
- **Version 9** (Phase 9b) added the `contractor_rating` and
  `contractor_note` kinds (storage schema 8) and optional fields
  `item.insure` and `household.limited_see_opinions` (D-165). Version 1 to
  8 files import unchanged (the Phase 2 and Phase 3 fixtures still import
  in the core's tests). A thing from an older file has no `insure`, so it
  follows the default: a thing with no price, value or belongings kind is
  no longer in the insurance inventory until switched on. A version 8
  program refuses a version 9 file and cannot apply the new kinds over
  sync; every device in a household should run this version.
- **Version 10** (tools and supplies) added the `supply` kind (storage
  schema 9), the optional `household.shopping_days` and two snooze
  reasons, `store_trip` and `store_trip_done` (D-178). Template tasks gain
  `needs` (see `templates/README.md`); a template inside an export may
  carry it. Version 1 to 9 files import unchanged (the Phase 2 and Phase 3
  fixtures still import in the core's tests, and a version 9 export
  without supplies imports in `crates/api/tests/supplies.rs`). A version 9
  program refuses a version 10 file and cannot apply `supply` records over
  sync; it would read a store-trip snooze as an ordinary 30-day snooze.
- **Version 11** (Phase 12, landlord depth) added the `share_link`,
  `link_report`, `link_reply` and `inspection` kinds (storage schema 10)
  and optional fields `property.units`, `task.contractor`,
  `task.cost_category`, `completion.via_link` and
  `completion_detail.category` (D-188). Version 1 to 10 files import
  unchanged (the Phase 2 and Phase 3 fixtures still import in the core's
  tests; the version 10 supplies test in `crates/api/tests/supplies.rs`
  still imports; `crates/api/tests/landlord.rs` exports and imports a
  version 11 household). A version 10 program refuses a version 11 file,
  cannot apply the new kinds over sync, and clears the new fields when it
  saves a property or task: every device in a household should run this
  version before anyone makes a link.
- **Version 12** (reminders to other apps, D-343) added the
  `notify_channel` kind (storage schema 12). Version 1 to 11 files import
  unchanged. A version 11 program refuses a version 12 file and cannot
  apply `notify_channel` records over sync; nothing else changed.

## Changes from the 2026-11-29 security review

No `version` bump: the export is still version 11. The two new `share_link`
fields are optional and read with defaults, so a file or a record from before
still loads; a link without `signing_key` is shown as "needs to be made again"
and can only be stopped (SECURITY.md, "Phase 12"). An older program reading a
newer record ignores the two fields, and would clear them when it saves the link.

Refusals when importing a file (and when applying a change from sync, a merge
or an edit on the device; D-271 to D-275). Each looks only at the change itself:

- A value nested more than **32** levels deep is refused (`oplog::MAX_VALUE_DEPTH`).
  An export reads its own output back, and a backup file is read back out of the
  finished zip; if either would not restore, there is an error and nothing is saved.
- An `attachment` record must have `sha256` (and `thumb_sha256` when present)
  of 64 lowercase hex characters and `media_type` exactly `image/jpeg` or
  `application/pdf`. Anything else is refused. Adding a type later needs every
  device updated first.
- A deletion of the household, a member or a property is ignored (the app
  never makes one). An older export that lists one as deleted still imports,
  and the record is read as live.
- Clock rule: a change dated more than 5 minutes after the file's own
  `exported_at` is left out and counted (`refused`); a file whose `exported_at`
  is more than a day ahead of this device's clock is refused. `exported_at` is
  never earlier than the newest change in the file.
- An import is one step: if it fails, the database is left exactly as empty as
  before.
- A backup zip is bounded while it is read: one file inside at most 25 MB, all
  files together at most twice the zip's size, the export at most 40 times the
  zip's size and no more than 512 MB; a small backup always gets 64 MB of each.
- Plan records out of range (a wall end, a room corner, a pin, a label) are
  left out or clamped when read, not when written.

Not stored in an export, as before: the downloaded appliance library update.
Since TL-1 it is kept on one device as the file exactly as downloaded plus its
signed release note, and is checked again at every start.

## The roster's bridge mark (D-364, D-365)

The signed roster (sync, not part of an export; described in SECURITY.md,
"The roster") may carry `"bridge": true` on a member's device entry: an
owner says, in a version they signed, that this device is the household's
Home Assistant bridge. It is left out when false, so every earlier version
reads and verifies byte for byte as before, and older devices and servers,
which ignore unknown fields, accept versions that carry it. `verify_next`
compares entries with the mark set aside. A mark on an owner's, a limited
member's or the recovery identity's entry is refused.

Since D-365 a version body may also carry `"bridge_marks": true` (left out
when false). Such a version states every mark: a device it does not mark
is not the bridge, so an owner can take a mark away. Every current device
writes it in each version it signs. A version without it was written by an
older device: it adds a mark only for a device that no earlier version
marked, and otherwise changes nothing (a device that knows only D-364
copies the marks it was given; one older still drops them all). Read the
marks with `roster::bridge_marks`, oldest version first.
