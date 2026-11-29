# Security review 2026-11-29: signed library releases (TL-1)

Branch `sec/library-signing`, cut from the integration branch after the
library-binder stream. Covers TL-1 (High): library updates were unsigned,
so anyone who could write to the `published` branch of
`holdTheDoorHoid/housewright-library` could feed every installed app a
changed library (links and manual downloads to their own host, other
support phone numbers, rewritten safety steps).

Nothing here changes `page.rs`, `link.rs`, the server, sync, the Tauri
shell or the library repository.

## Construction (ready for docs/SECURITY.md, "Library hookup")

**Library releases are signed.** `latest.json` carries three more fields:
`not_after` (the last day, UTC, the note may be used), `sig` and `key`.
The owner signs, offline, with an Ed25519 key of its own (never the
tenant-page release key):

    message = transcript("housewright/v1/library-release",
        u32be(library_format),
        version, commit, published, bundle, sha256,
        u64be(size),
        not_after)

`transcript` is `u32be(len(label)) || label || u32be(len(p)) || p ...`
(`crates/crypto/src/primitives.rs`), so no field can bleed into the next.
Text fields are their bytes exactly as in `latest.json`. `sig` is the
signature (64 bytes, lowercase hex), `key` the public key (32 bytes,
lowercase hex). The app checks it with `verify_strict` and accepts it
only when `key` is, exactly, one of `TRUSTED_LIBRARY_KEYS`
(`crates/crypto/src/library.rs`): at most two keys, the owner's main key
and an offline spare. The list is empty until the owner makes the key;
with an empty list the app accepts no update at all and does not look for
one ("Library updates are not available in this version of the app yet.
The library that came with the app is in use.").

Order of checks ("Check now", or the weekly check):

1. The interface reads the status; with no trusted key it stops there and
   sends nothing.
2. It fetches `latest.json` (at most 4 KB) and hands it to the core
   (`library_check`), which checks its shape, then the signature and key,
   then the dates: `published` a real date no more than 7 days after the
   device's clock; `not_after` a real date from `published` to 180 days
   after it; today (UTC) not after `not_after`. Then the version rules
   (TL-2: a real recent date, newer than the library in use). Only if all
   pass does the core give the interface the library file's address.
   Otherwise nothing is downloaded and the message says why.
3. The interface downloads the file (at most 2 MB) and hands both to
   `library_import`, which checks the note again (signature, key, dates),
   then the file's size and SHA-256 against the note, then every library
   rule (strict load), that the file is the version and commit the note
   names, the version rules, and that it changes nothing only an app
   release may change (below). One problem: nothing changes.
4. The file is kept exactly as downloaded (base64 of the `.json.gz`),
   beside the signed note. At every start both are checked again:
   signature and key (against the app's *current* list), size and SHA-256,
   every library rule, version and commit, the version rules, the
   app-release rule. Not `not_after`: a library valid when taken stays in
   use. Anything wrong: the kept update is ignored and the shipped library
   is used. Updates kept by builds before this change (stored under the
   old key with no note) are never read; "Go back to the version that came
   with the app" clears all three.

**What only an app release may change.** For every brand the app shipped
with, an update may not add a domain (removing one is fine), may not
change or add the support phone number (removing it is fine), may not add
a shared domain, and may not add a new brand whose name or alias
(normalised, as labels are matched) is one of a shipped brand's. An update
that does is refused whole (`Library::app_release_changes`,
`crates/core/src/appliances/mod.rs`). New brands with their own names and
domains, new families, new links on the brands' existing domains, facts,
steps, intervals and model patterns all may change.

## What an attacker can do now

**With write access to the `published` branch (or GitHub, or the library
repository's CI), but not the signing key:**

- Cannot: change any field of a release note, serve a different library
  file under a real note, add an unsigned release, or sign with any other
  key. Each is refused before the library file is requested.
- Can: serve an old, genuinely signed note (a replay). It is refused if
  it is not newer than the device's library; on a device that has not
  updated yet it can hold back newer releases only until that note's
  `not_after` (at most 180 days after its publication, 90 by default),
  after which checks say the note expired. Can: serve nothing (devices
  keep their library). Can: learn which IP addresses check, as before.

**With the signing key (stolen):**

- Can: publish a library with misleading facts, steps or intervals for
  existing families, new families with links on the brands' real domains
  (to real but unrelated pages), or new brands with domains of their own
  (shown only for a make typed as that new brand's name). Advice is
  copied into a household's tasks only when the person chooses the
  manufacturer's advice on a task (D-150); free-text facts could name a
  phone number in prose (text may hold no URLs or line breaks, but digits
  are allowed).
- Cannot: point a shipped brand's links or "Save the official manual"
  downloads at a new domain, change a shipped brand's phone number, add a
  shared domain, or make a new brand answer to a shipped brand's name.
  Cannot freeze devices with a far-future version (TL-2 rules still
  apply). Cannot run code or read household data (as before).
- Recovery: the owner ships an app release without the stolen key; on
  that release every update the stolen key signed is ignored at start
  and the shipped library is used.

## What people will notice

- Until the owner creates the key and ships an app release with it:
  "Check now" says plainly that library updates are not available in this
  version yet; no request is made. The automatic weekly check does
  nothing. The checkbox stays (it takes effect once a key ships). The
  paragraph under it now says a new version must be signed by the
  library's publisher.
- After: updates work as before. If the owner does not renew or replace
  a release within its 90 days, a check says the note expired and the
  library on the device stays as it is; devices that already took it
  keep using it indefinitely.
- A device that took an update from an earlier test build goes back to
  the library that came with the app (no message; the next signed release
  is taken normally).

## Decisions and numbers

- **Separate key and label** from the tenant page: `TRUSTED_LIBRARY_KEYS`
  and `TRUSTED_RELEASE_KEYS` are different lists (a test refuses a key in
  both); labels differ, so no signature can be reused across them.
- **Two keys at most** (`MAX_TRUSTED_KEYS`), main and spare; a test checks
  every listed key is 64 lowercase hex characters naming a usable point.
- **Exact key match**, lowercase; no case folding.
- **`not_after` default 90 days, cap 180.** The library is updated every
  few weeks; 90 days covers a long holiday without any device being
  bothered, and the owner can re-sign the same release to renew it (it is
  then still "the newest"; devices that have it see no change). 180 caps a
  signing mistake ("valid for ten years") and bounds a replay. A device
  never re-checks `not_after` for a library it already uses: expiry only
  stops *new* takes, so an owner away for longer costs users nothing but
  newer data.
- **`published` at most 7 days after the device clock**, the same slack
  TL-2 uses for versions; a device whose date is wrong by more than a
  week is told to check its date.
- **Refuse the whole update on an app-release-only change** rather than
  ignoring those fields. Simpler, louder (the owner sees it in
  `library-sync diff` before signing, and testers see a refusal rather
  than a library that silently differs from what was published), and the
  same rule as every other library check ("one problem refuses the whole
  update"). Checked against the real data: a normal update (new family,
  new fact, new pattern, a domain or phone removed, a new brand) passes
  (`tl1_a_normal_update_needs_no_app_release`).
- **Removal allowed** for domains and phones: it can only narrow where
  links go; a brand's links on a removed domain fail the strict load
  anyway.
- **New brands may not reuse a shipped brand's name or alias.** Otherwise
  a stolen key could add "Rheem" again with its own domains. A genuine
  case (like Bosch and Bosch Thermotechnology) waits for an app release.
- **The kept update is stored as downloaded**, so the start-up check can
  re-check the SHA-256 the signature covers, rather than trusting a
  re-encoded copy.
- **Clock**: the core never reads it. `library_check`, `library_import`
  and the start-up check use `Store::now()` (the store's clock, a manual
  clock in tests), exactly as the TL-2 version rule does;
  `bundle::note_dates_problem(published, not_after, now_ms)` takes it as a
  parameter.
- **Test key.** `TEST_SEED` is public, in the repository, and always
  compiled (so tests and tools can sign). It is trusted only in a build
  with the `library-test-key` feature, which then trusts *only* the test
  key (it can never accept a real release by mistake) and refuses to
  compile without debug assertions (`compile_error!`), so `cargo build
  --release`, `wasm-pack --release` and `tauri build` cannot include it.
  It is enabled only as a dev-dependency of `housewright-api` (its tests)
  and by an explicit `--features housewright-api/library-test-key` for an
  end-to-end web build. `no_repository_seed_is_trusted` (crypto) checks
  that `TRUSTED_LIBRARY_KEYS` holds no key derived from the test seed, any
  `[n; 32]` seed, or any 64-hex string anywhere in the repository's
  sources, and that the default build's accepted list is exactly
  `TRUSTED_LIBRARY_KEYS`. It failed when the test key was put in the list.
- **No new dependencies.** `tools/library-sync` now also depends on
  `housewright-crypto` and `jiff` (both already in the workspace).
  `crates/api/Cargo.toml` gained the forwarding feature and the
  dev-dependency line (outside the files named for this stream, but
  needed for the tests).

## The owner's procedure

**Once: make the keys and ship them in the app.**

1. On a computer you trust, from the Housewright folder, with a USB stick
   plugged in:
   `cargo run -p housewright-library-sync -- keygen --out /media/USB/housewright-library-main.key`
   and again for the spare:
   `... keygen --out /media/USB/housewright-library-spare.key`.
   Each prints a line like `"3f1c...e9",`. The key files are readable only
   by you, and the tool never shows what is inside them.
2. Copy the USB stick's two files to a second USB stick kept somewhere
   else (a drawer at work, a safe). Never put them in GitHub, CI, email,
   or a cloud drive.
3. Paste the two printed lines into `TRUSTED_LIBRARY_KEYS` in
   `crates/crypto/src/library.rs` (main first), and ship an app release.
   From that release on, devices take signed updates.

**Each library release (every few weeks).**

1. The library repository's publish workflow builds `latest.json`
   (unsigned) and the library file, and keeps them as a downloadable
   artifact (it no longer pushes them to `published`).
2. Download the artifact into a folder, say `~/Downloads/release`.
3. Read what changed:
   `cargo run -p housewright-library-sync -- diff --old library --new ~/Downloads/release`
   (or `--old` the previous release's folder). Read the first section
   (domains, phone numbers, brands) carefully. The second lists what the
   app would refuse; it should say "(no changes)".
4. Plug in the USB stick and sign:
   `cargo run -p housewright-library-sync -- sign --key /media/USB/housewright-library-main.key --dir ~/Downloads/release`.
   It refuses if the library file does not match the note. Unplug the
   stick.
5. Check: `... verify --dir ~/Downloads/release` (says the app will take
   it), then upload both files to the `published` branch (the workflow's
   upload step, or GitHub's web page).
6. To keep a release current without changing it (after about 90 days),
   sign the same folder again and upload `latest.json`.

**If a key is lost:** sign with the spare; make a new spare (step 1 of
"Once"), and in the next app release replace the lost key's line with the
new spare's.

**If a key may be stolen** (stick lost outside your control, computer
compromised): sign the next release with the spare; ship an app release
that deletes the stolen key's line (devices on that release then ignore
anything it signed, including an update already taken) and adds a new
spare. Until people update the app, the stolen key can publish releases,
but cannot move a shipped brand's links or phone numbers (above).

## The change needed in the library repository (not made here)

`holdTheDoorHoid/housewright-library`, `.github/workflows/publish.yml`:

- Keep building `latest.json` and `library-<version>.json.gz` (the format
  is unchanged; the three new fields are added by `sign`), but upload them
  as a workflow artifact instead of pushing to `published`. The
  workflow must hold no signing key.
- Add `not_after`, `sig` and `key` to its own `latest.json` reader, if it
  has one (the app's parser accepts a note without them; `sign` adds
  them).
- Publishing becomes: the owner pushes the signed files to `published`
  (by hand, or a separate `workflow_dispatch` job that takes the signed
  `latest.json` as input and refuses it unless `library-sync verify`
  passes; that job needs only the public key).
- Protect the `published` branch (owner-only pushes) anyway; the signature
  makes this a second line, not the only one.
- `libcheck` there should also refuse what the app refuses
  (`app_release_changes` relative to the snapshot pinned in the latest app
  release), so a problem shows up before the owner signs.

## Tests

Crypto (`crates/crypto/src/library.rs`): `the_test_key_belongs_to_the_test_seed`,
`a_signed_note_verifies_against_a_trusted_key`,
`unsigned_or_unknown_keys_are_refused`, `every_field_is_covered`,
`a_tenant_page_signature_is_never_a_library_signature`,
`the_compiled_in_list_is_well_formed`, `no_repository_seed_is_trusted`.

Core: `bundle::tests::tl1_note_dates`,
`bundle::tests::signed_fields_round_trip_and_unsigned_notes_still_parse`,
`appliances::tests::tl1_a_normal_update_needs_no_app_release`,
`appliances::tests::tl1_brand_domains_phones_and_names_wait_for_an_app_release`
(failed with `app_release_changes` switched off).

API (`crates/api/tests/library.rs`): `tl1_this_test_build_trusts_only_the_test_key`,
`tl1_with_no_trusted_key_no_update_is_accepted`,
`tl1_unsigned_or_unknown_key_notes_are_refused`,
`tl1_any_field_changed_after_signing_is_refused`,
`tl1_expired_or_future_dated_notes_are_refused`,
`tl1_kept_updates_are_checked_again_at_start`,
`tl1_a_stolen_key_cannot_move_shipped_brands_links_or_phones`; the
existing update tests now sign their releases. With the note check and
the app-release rule switched off, five of the seven failed (the other
two check the build's key list and the start-up path, which has its own
check).

Tools (`tools/library-sync`): `signing::tests::keygen_writes_a_private_file_and_prints_only_the_public_key`,
`sign_then_verify`, `sign_refuses_a_file_that_does_not_match_the_note`,
`sign_refuses_bad_days_and_dates`; `diff::tests::the_same_library_has_no_changes`,
`domains_phones_patterns_links_and_steps_are_listed`,
`new_brands_and_families_are_listed`. Smoke-run by hand: `bundle`,
`keygen` (file mode 0600), `sign`, `verify` (refused against the empty
list, accepted with `--trust`), `diff`.

Playwright (`app/tests/library.spec.ts`), **not run**: a normal build
says updates are not available and sends no request; a test-key build
(`HW_LIBRARY_TEST_KEY=1`, web package built with
`wasm-pack build ../web --dev --target web --out-dir pkg -- --features housewright-api/library-test-key`)
refuses unsigned, untrusted, altered, expired and future-dated notes with
no library file requested, refuses a tampered file, takes a valid one,
keeps it across a reload. The node-side signing reproduces the test key
(checked: node derives the same public key as Rust).

## Untested or not done

- Playwright: not run (either test). Whether `--features
  housewright-api/library-test-key` is accepted by `wasm-pack build ../web`
  (the api is a target-specific dependency of `web`) and whether a
  `--dev` WebAssembly build is fast enough for the whole library spec are
  unverified.
- `npx vitest run`, `npm ci`, `svelte-check`: not run (disk). The
  TypeScript changes are small (one status field, one early return, one
  constant) and unchecked by the compiler.
- `cargo clippy` for the four crates: not run (disk fell under 2.5 GB).
- The TypeScript `UPDATES_NOT_AVAILABLE` must stay word for word the
  Rust constant (`crates/api/src/library.rs`); no test ties them.
- Free-text facts and steps from a key holder (above) are not limited
  beyond the existing rules.
- The library repository changes above.
