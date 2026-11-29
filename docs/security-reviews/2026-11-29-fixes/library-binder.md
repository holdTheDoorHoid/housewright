# Security review 2026-11-29: library, binder and media fixes

Branch `sec/library-binder`, cut from the integration branch after the
crypto, server, core data, app shell, web interface, Home Assistant bridge
and CI streams. Covers CO-3 (= TL-3), CO-4, TL-2, the bundle half of SH-7,
WE-1 point 2, and the binder halves of CO-7 and CO-8. The job-link halves of
CO-7 and CO-8 (`crates/api/src/landlord.rs`), CO-10, library signing (TL-1)
and the Today "skipped tasks" count (see the end) are not done here.

Every new test was run with its fix switched off and failed (the CO-3
timing test did not finish in two minutes with the old matcher), then with
the fix and passed.

## CO-3 / TL-3: the model matcher can no longer run for minutes (fixed)

Confirmed: `fit` tried every way of splitting the model between the `*`s,
with no memory; a pattern of 20 `*` against a 40-character model did not
finish in two minutes. `pattern_problem` limited neither the number of `*`
nor the length.

Changed (`crates/core/src/appliances/matching.rs`, `mod.rs`):

- `fit` remembers the answer for each (place in the pattern, place in the
  model, swaps left), so the work grows with pattern length x model length
  and never with the number of `*`. It keeps only the choice made at each
  step and rebuilds the corrected reading at the end, so nothing is copied
  per step. A run of `*` counts as one. A model longer than 40 characters
  never matches (`find` already ignored those; `pattern_matches` now does
  too).
- `pattern_problem` refuses a pattern with more than **3** `*` or longer
  than **40** characters (after normalising). A strict load (every update)
  therefore refuses the whole bundle; the shipped snapshot's lenient load
  leaves the family out.

Numbers, checked against the real data first: the bundled library
(`library/`, 71 patterns) has at most **1** `*` per pattern and its longest
pattern is **14** characters; no pattern uses `**`. So 3 and 40 refuse
nothing that exists, leave room to grow, and 40 matches the existing model
length cap. (The supply review suggested at most 2 `*`; 3 is what the core
review asked for and still bounded; with memoising, the count no longer
drives the cost anyway.)

Proof nothing real changed: `co3_every_real_pattern_matches_as_before`
runs every shipped pattern against every recorded model number, plus each
with 0/O, O/0, 1/I, 5/S and 8/B swapped in, at every swap budget, through
both the new matcher and a copy of the old one, and requires identical
answers (cost and corrected reading). `every_recorded_example_finds_its_family`
still passes.

What people notice: nothing. A library update with such a pattern is
refused like any other bad update.

The library's own checker (`libcheck`) lives in the separate
`housewright-library` repository, not here; it has its own copy of the
pattern rule and needs the same two limits added there. In this repository,
`tools/library-sync check` and `bundle` call `Library::load` (strict), so
they inherit the new rules without any change.

Tests: `matching::tests::co3_many_stars_match_in_milliseconds`,
`matching::tests::co3_every_real_pattern_matches_as_before`,
`crates/api/tests/library.rs::co3_patterns_with_many_stars_are_refused`.

## SH-7, bundle half: brand domains are public names only (fixed)

Confirmed: a brand's `domains` accepted `192.168.1.1` and `nas.local`
(anything lowercase with a dot); the shared domains in
`reference/domains.toml` were not checked at all.

Changed (`crates/core/src/appliances/check.rs`): new `domain_problem`,
used for every brand domain and every shared domain. Refused: anything
that is not a bare lowercase host name; a single label (`nas`); an IP
address (any name whose last label is all digits, since no top-level
domain is); `localhost`; and names that are, or end in, `.local`, `.lan`,
`.home.arpa`, `.internal`, `.localhost`, `.test`, `.invalid`, `.example`.
A bad shared domain is a problem (strict load refuses the update) and is
never used (lenient load drops it). Links must be on a listed domain, so a
link to a private address can no longer pass either. The real library's
domains all pass (`the_shipped_snapshot_loads_without_a_problem`).

The native downloader's resolver (app shell stream) refuses private
addresses at connect time; this keeps such names out of the library in
the first place. `libcheck` (other repository) should get the same rule.

Tests: `check::tests::sh7_local_and_address_domains_are_refused`,
`crates/api/tests/library.rs::sh7_local_brand_domains_are_refused`.

## TL-2: library version freeze (fixed)

Confirmed: a version is up to six numbers with no bound, and "newer" is a
plain comparison, so one release numbered `4294967295` (or dated 9999)
would have been newer than every real release after it, forever.

The real form (from `library/SNAPSHOT.toml`, `tools/library-sync`, which
makes versions from the release date or the `v2026.12.1` tag, and the
tests): `YYYY.M.D`, optionally `.N` for the Nth release that day, e.g.
`2026.11.28` and `2026.11.28.3`. Leading zeros are allowed (`2026.12.04`).

Changed:

- `bundle::dated_version`: exactly three or four parts; a real calendar
  date (no 2026.2.30) in years 2000-9999; a release number of 1-999.
- `bundle::version_problem(version, shipped, now_ms)`: must be dated, at
  most **7 days** after the device's clock, and at most **3653 days (about
  ten years)** after the version the app shipped with. `now_ms` is a
  parameter; the core does not read the clock. The API passes
  `Store::now()` (the store's clock, so tests use their manual clock).
- `crates/api/src/library.rs`: `library_check` never offers such a version
  (`newer: false`, a message saying why), `library_import` refuses it
  ("the downloaded library was not used: ..."), and at load a kept update
  whose version fails the rule is **ignored**: the shipped library is used,
  and the next real release is offered and taken normally. Nothing to do
  for the person; the bad kept copy is simply overwritten by the next
  update (or by "reset").

Numbers: 7 days covers time zones and a clock a few days slow (releases
are dated the day they are made). Ten years: a device whose clock is far
ahead could otherwise accept a version dated decades ahead, which would
then freeze it after the clock is put right... except that the load-time
check also heals that case once the clock is right, so this limit only
matters while the clock is wrong. Ten years is longer than any app version
will be used without an update, so no honest release is ever refused by
it.

What people notice: a device whose date is set more than a week in the
past cannot take library updates until the date is right (the message says
to check the date). Previously it could.

Not done: `Library::load` and `tools/library-sync` still accept any dotted
numbers as a version (they have no clock). The app-level rule covers every
update; making `library-sync bundle` refuse an undated version would be a
cheap extra check for the library stream.

Also changed: the API tests and the Playwright test
(`app/tests/library.spec.ts`) used the version `2099.1.1`, which the new
rule refuses; they now use `2026.11.28.1` and similar (dated after the
shipped snapshot, never more than a week ahead of any later clock). The
Playwright test was edited but **not run**.

Tests: `bundle::tests::tl2_versions_are_real_recent_dates`,
`crates/api/tests/library.rs::tl2_future_or_undated_versions_are_refused`,
`tl2_a_frozen_device_heals_by_itself`.

## CO-4: insurance CSV currency (fixed)

Confirmed: `insurance::csv` wrote the household's currency into the Total
line without `cell()`; a synced household record skips `set_currency`'s
check, so `=HYPERLINK(...)` would reach a spreadsheet as a formula.

Changed: the Total line's currency goes through `cell()` like every other
cell (`crates/binder/src/insurance.rs`); and the binder and inventory
print the household currency only when it is three uppercase letters,
otherwise USD (`binder::data::currency_code`, used in `gather`).

Not done: `Household::currency()` itself (`crates/core/src/model.rs`, not
this stream's file) still returns whatever was stored. I checked every
other reader: the costs CSV (`core::costs::csv`) escapes every cell
already; the other uses (`costs`, `contractors`, `api/lib.rs`,
`api/inventory.rs`, `api/landlord.rs`) only compare or display it as text.
Making `currency()` fall back to USD for anything not three uppercase
letters would be the tidy follow-up (core data stream).

Test: `insurance::tests::co4_the_total_currency_cell_is_never_a_formula`.

## WE-1 point 2: attachment types never taken from the record (fixed)

Confirmed: `attachment_out` copied the record's `media_type`, and
`attachment_file` returned whatever bytes the record's hash named.

Changed (`crates/api/src/records.rs`):

- `attachment_out` (used by every screen that lists attachments) reports
  the stored type only when it is one Housewright makes
  (`ATTACHMENT_MEDIA_TYPES`: `image/jpeg`, `application/pdf`); anything
  else, such as `text/html` on an old record, is reported as
  `application/octet-stream`.
- `attachment_file` checks the bytes before handing them out, by their
  magic numbers (`photo::sniff_image` and `photo::is_pdf`, the existing
  helpers in `crates/media`): a thumbnail must be a JPEG; a file reported
  as a photo or a PDF must be one. Otherwise it is refused: "this file is
  not the photo or PDF its record says it is, so Housewright will not open
  it". A file reported as `application/octet-stream` claims nothing and is
  handed out as it is (the interface's allow-list, done by the web stream,
  only downloads such a file).

Design decision: the bytes are sniffed where they are handed out, not
when listing. Listing an item's attachments would otherwise read every
file in full (the blob store has no "first bytes" call, and manuals can be
25 MB) on every screen that shows them. The effect is the same: no bytes
ever leave `attachment_file` under a type they do not have. A record that
says `image/jpeg` but names a PDF or HTML is still listed as a photo; its
tile shows no picture and opening it gives the message above.

What people notice: nothing for anything the app made. A damaged or
hostile record's file cannot be opened.

Test: `crates/api/tests/records.rs::we1_attachment_types_are_never_taken_from_the_record`.

## CO-7, binder half: a bad or missing photo never stops a document (fixed)

Confirmed: `print_images_at` (`crates/api/src/binder.rs`) did
`self.blobs.get(sha)?`; the SQLite and folder blob stores refuse a name
that is not a hash with an error, so one old record with `sha256: "x"`
made every binder, insurance PDF, insurance bundle and inspection report fail
("'x' is not a content hash"). A missing or undecodable file was already
skipped silently.

Changed:

- `print_images_at` skips a photo whose blob cannot be read (any error),
  is missing, or does not decode under the stored-photo budget (CO-8).
- `binder::prepare` (used by the binder, the insurance inventory, the
  inspection report and the landlord print) already left out photos with
  no image; it now counts them per section and adds a quiet note at the
  end of that section: "1 photo in this section could not be printed: its
  file is not on this device yet, or is damaged." (plural form for more).
  Section fingerprints are taken before this, so a missing photo does not
  mark a section as changed. The note's text is ours, never from data; a
  bad record's name never reaches the Typst source, because only names of
  images actually found are kept.

What people notice: a binder with a photo that has not synced yet (or is
damaged) prints, with that note where the photo would be.

Test: `crates/api/tests/binder.rs::co7_co8_bad_or_missing_photos_never_stop_a_document`
(a non-hash name, a missing file, a PNG and an over-sized JPEG, each in
turn, through the binder bundle and the insurance bundle; then both PDFs
typeset).

## CO-8, binder half: stored photos decoded with the small budget (fixed)

Confirmed: printing used `photo::decode` (512 MB, 16,384 px, 50 MP) on
stored files that another device may have written.

Changed: new `photo::decode_stored` in `crates/media` with the link
budget: JPEG only, at most 2,048 px on a side (`LINK_MAX_SIDE`) and 64 MB
(`LINK_MAX_ALLOC`), checked from the header before any pixel is decoded.
`print_images_at` uses it. Every photo Housewright stores was re-encoded
by `prepare` or `prepare_link_photo` as a JPEG of at most 1,600 px
(`MAX_EDGE` has been 1600 since the media crate was written), so honest
photos all fit; anything else is skipped and noted (CO-7). I did not fall
back to the stored thumbnail: the document references the full photo by
its hash, and the thumbnail (320 px) is too small for print at 900 px.

Test: `photo::tests::co8_stored_photos_are_decoded_with_the_link_budget`,
plus the CO-7 API test above (fails with `photo::decode` put back).

## For the job-link stream (`crates/api/src/landlord.rs`)

- `landlord.rs:1403` (`Extend link` re-encoding job photos) still does
  `self.blobs.get(&att.sha256)?` and `photo::decode`. Use
  `let Ok(Some(bytes)) = self.blobs.get(..) else { skip and count }` and
  `photo::decode_stored` (now in `crates/media`), as `print_images_at`
  does.
- The inspection report (`inspection_bundle`, `landlord.rs:2405`) goes
  through `print_images_at` and `binder::prepare`, so it already gets
  both fixes.

## For the library-signing stream (TL-1)

- Version rules now live in `bundle::version_problem`; a signed release
  should still pass them (signing does not stop a key holder freezing
  devices with a far-future version; these rules do).
- The load-time rule ignores a kept update that fails; if signing adds a
  load-time signature check, the same "ignore and use the shipped library"
  behaviour keeps a device from getting stuck.
- `libcheck` in the library repository needs the CO-3 limits (3 `*`, 40
  characters) and the SH-7 domain rule so the library never publishes
  something the app refuses.

## Not done: the Today "could not be shown" count

`Store::ranked_tasks_counted` exists, but `TodayOut` is built in
`crates/api/src/lib.rs` (`today()`, about line 786 and 855), which is not
this stream's file; adding a field to `TodayOut` in `dto.rs` alone would
not compile. The change is: in `today()`, call
`self.store.ranked_tasks_counted(me, now, true)?` and keep the count; add
`pub skipped_tasks: usize` (doc comment: "tasks left off because their
status could not be worked out") to `TodayOut`; set it; add
`skipped_tasks: number` to `TodayOut` in `app/src/lib/api/types.ts`
(hand-written: its header says it mirrors `dto.rs` by hand).
