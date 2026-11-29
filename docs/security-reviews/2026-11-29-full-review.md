# Housewright: full security review before store release

Reviewed 2026-11-29 at `main` commit `2083c66`. Eight reviewers each read one
area of the code line by line with an attacker's eye; the lead reviewer then
re-read the code behind every High finding. No code was changed during the
review. Detailed notes for each area, with exact file and line references, a
concrete attack and a proposed fix for every finding, are in
[2026-11-29-findings/](2026-11-29-findings/). What was changed afterwards, and
how each fix was tested, is in [2026-11-29-fixes/](2026-11-29-fixes/).

## Verdict for the owner (plain language)

**Not ready to publish as it was; no finding breaks the encryption.**

Nothing found lets an outsider read a household's data. The end-to-end
encryption, the signatures and the pairing check all hold up, and nobody found
a way to run code inside the app from text or files sent by someone else.

What the review did find falls into four groups:

1. **Ways to knock things over.** Several ways for one person (often with no
   account at all) to freeze the sync server for everyone, and several ways for
   a hostile sync server or one household member to freeze or break the app on
   every phone in a household. These are the most serious for a public launch,
   because an automated attacker finds this kind of flaw quickly.
2. **Promises the code did not keep.** A few things the security document says
   cannot happen could happen: a stolen owner phone could make itself
   impossible to remove; a broken-into hosting server could collect task
   titles; a server working with one tenant could read other tenants' reports.
3. **Phone-store hardening.** The keys that let a phone act as a household
   device travel in phone backups and phone-to-phone transfers; a handful of
   Android and iOS settings were at their permissive defaults.
4. **The pipeline that builds and updates the app.** The appliance library that
   every installed app downloads is not signed, the GitHub repositories have no
   branch protection, and build tools are not pinned.

Counts: **0 Critical, 12 High, 22 Medium, 43 Low, 25 Info** (102 in all, a few
of them the same problem seen from two sides).

## The High findings

| Id | What could happen | Who could do it | Status |
|---|---|---|---|
| CR-1 | The device list is frozen for good: no device can ever be removed or added again, so a stolen phone can never be cut off and the recovery key cannot be replaced. | Whoever holds an unlocked owner phone | fixed |
| SY-1 | The app freezes on every launch, and "Stop syncing" cannot get through. | The sync server (or whoever breaks into it) | fixed, not yet run on a device |
| SY-2 | Task titles and due times of every hosted household are uploaded to the server, with no reminder extra switched on. | Whoever breaks into the hosting server | fixed |
| SV-1 | The sync server stops answering every household for minutes to hours after one upload. | Any device of any household (on hosting: a free trial) | fixed |
| SV-2 | The hosted server is saturated by requests to create a household, before the claim or any rate limit is checked. | Anyone on the internet | fixed |
| SV-3 | The server runs out of connections or memory: no timeouts anywhere. | Anyone on the internet | fixed; the Caddy part is in the deploy files, not yet run |
| HO-1 | Payment notices from Paddle are turned away, so people who pay are never activated and are later deleted. | Anyone with four internet addresses | fixed, Paddle calls not yet run against Paddle |
| HO-2 | The hosted server stops, by opening server-copy downloads and never reading them. | One free trial | fixed |
| HO-3 | Nobody's reminders are sent, and the service sends unlimited e-mail or push at the operator's cost. | One free trial | fixed |
| HO-4 | Another customer's billing page (invoices, address, cancel button) is opened. Depends on how Paddle matches customers; to be confirmed in Paddle's sandbox. | Any paying customer who types the victim's e-mail at checkout | owner: server side fixed; confirm in Paddle's sandbox (Q-66); calls not yet run against Paddle |
| TL-1 | A changed appliance library reaches every app that checks for updates: scam support numbers, changed safety steps, manuals downloaded from the attacker. | Whoever gets one GitHub login, token or merged change | owner: signing is built; make the keys and change the library repository's job (Q-63, Q-64) |
| CI-1 | Anything is pushed straight to `main` or the library's published branch; nothing requires checks to pass. | Whoever gets a GitHub login or token with write access | owner: GitHub settings (Q-62) |

## All findings by area

Status, filled in at the end of the fix pass from the notes in
[2026-11-29-fixes/](2026-11-29-fixes/), never guessed: **fixed** = changed and
tested on a computer (the fixes folder names the test); **fixed, not yet run on
a device / in a browser / on GitHub / against Paddle** = written and checked as
far as the notes say, but the part that matters has not run yet; **partly:**
what remains is named; **owner** = needs something only the owner can do (an
account setting, a key, a policy choice); **later** = written up, not changed in
this pass, with the reason. "After the fix pass" at the end of this file adds
the counts and lists.

### Cryptography (`crates/crypto`, the tenant page's crypto)

| Id | Severity | Finding | Status |
|---|---|---|---|
| CR-1 | High | A duplicated "removed" entry freezes the device list for good | fixed |
| CR-2 | Medium | The tenant page trusts a public key that every link holder could forge; server plus any one link holder can read other senders' reports | fixed, not yet run in a browser |
| CR-3 | Low | The server can show a tenant an older version of the link's page content | partly: only per browser; a browser that never saw the link can still be served an older genuine manifest |
| CR-4 | Low | An unchecked second signature lets a server fake "this owner forked the device list" alarms | fixed |
| CR-5 | Low | Hex decoding accepts `+` and capitals, so a server can alter signed fields and get honest batches dropped | fixed |
| CR-6 | Low | Typing a recovery key with a long dash can crash the restore screen | fixed |
| CR-7 | Info | Small gaps in wiping keys from memory | partly: short-lived copies inside the HKDF expand step are not wiped |
| CR-8 | Info | Harmless decoder differences between the Rust and browser code | later: Info, no change needed (harmless differences) |
| CR-9 | Info | An old signed tenant-page release cannot be revoked | later: not changed in this pass; matters once page release keys exist (Q-51) |

Checked and sound: every signature and encryption construction, key
wrapping, the pairing safety number, the recovery key, random number sources
on every platform.

### Sync client (`crates/sync`, `crates/api`)

| Id | Severity | Finding | Status |
|---|---|---|---|
| SY-1 | High | Endless server-driven loops while the app's one lock is held | fixed, not yet run on a device |
| SY-2 | High | The hosting server decides who gets reminders and whether they include titles | fixed |
| SY-3 | Medium | One bad file reference from any member stops photo and document sync for everyone | fixed |
| SY-4 | Medium | A member working with the server can fill every phone's storage with held batches | fixed |
| SY-5 | Low | The first device's pre-sync history is applied before it is checked against its commitment | fixed |
| SY-6 | Low | Redirects are followed anywhere, including plain http and home-network addresses (same as SH-3) | partly: the web build's browser still follows redirects itself |
| SY-7 | Low | Text chosen by the server appears as an app status line (a route for "type your recovery key here" scams) | fixed |
| SY-8 | Low | A batch from a newer app version can be overwritten and lost | fixed |
| SY-9 | Low | Responses up to 64 MB are read into memory for every request | partly: the web worker checks the size after the answer has arrived |
| SY-10 | Info | Arithmetic on numbers the server supplies can wrap | fixed |
| SY-11 | Info | A signed request is not tied to one server address | later: needs a protocol change |
| SY-12 | Info | "Stop syncing" forgets the tenant-page safety floor | fixed |
| SY-13 | Info | The payment-page check accepts any Paddle seller | later: skipped on purpose in this pass |

### Sync server (`crates/server`)

| Id | Severity | Finding | Status |
|---|---|---|---|
| SV-1 | High | Storage use recounted from scratch for every batch, under the server's one database lock | fixed |
| SV-2 | High | Hosted household creation does its work before the claim and rate limit | fixed |
| SV-3 | High | No timeouts or connection limits; uploads buffered before any check | fixed; the Caddy part is in the deploy files, not yet run |
| SV-4 | Medium | Junk requests use up the server-wide pairing and recovery allowance | fixed |
| SV-5 | Low | The client address used for rate limits can be spoofed in some setups | fixed |
| SV-6 | Low | A protective header the security document relies on is missing from API answers | fixed |
| SV-7 | Low | Any website can talk to a home server that allows open registration | fixed |
| SV-8 | Info | One oversized recall notice would stall the recall feed | fixed |
| SV-9 | Info | Same as SY-11 | later: same as SY-11, needs a protocol change |

Checked and sound: who may call every route (table in the server notes),
household isolation, database queries, file paths, the tenant page's script.

### Hosted service (`crates/server/src/hosted`, `deploy/hosted`)

| Id | Severity | Finding | Status |
|---|---|---|---|
| HO-1 | High | Webhook rate limit spent before the signature check; lost payment notices never recovered | fixed, Paddle calls not yet run against Paddle |
| HO-2 | High | Stalled downloads pin server threads | fixed |
| HO-3 | High | One household can take every reminder slot; no cap on e-mail or push volume | fixed |
| HO-4 | High (to confirm) | The server trusts whichever Paddle customer a payment names | owner: server side fixed; confirm in Paddle's sandbox (Q-66); calls not yet run against Paddle |
| HO-5 | Medium | Unlimited free trials can fill the disk | fixed; no cap on total trial storage (Q-73) |
| HO-6 | Medium | Mail limits count `name+1@`, `name+2@` as different people | fixed |
| HO-7 | Medium | One network can use up the whole service's daily sign-in e-mail allowance | fixed; Postmark bounce handling is the owner's (Q-74) |
| HO-8 | Low | Shared limits on downloads, reminder addresses and label reading spent by junk | fixed |
| HO-9 | Low | A household that pays at the last second can still be deleted | fixed |
| HO-10 | Low | No limit on calls that reach Paddle | fixed |
| HO-11 | Low | Unlimited guesses at sign-in codes (the code is long; impractical today) | fixed, not tested by a real race |
| HO-12 | Low | The privacy policy says internet addresses are not stored; scrambled copies are, and reach backups | fixed; the limiter's in-memory addresses stay up to its 10,000-key bound |
| HO-13 | Low | Refunded top-ups keep their credit | fixed, not yet run against Paddle |
| HO-14 | Info | A changed subscription ignores later cancellation | fixed |
| HO-15 | Info | Test-mode providers can be configured on a public address | fixed |
| HO-16 | Info | Server set-up files: firewall gap at first boot, missing timeouts, more sandboxing possible | fixed, deploy files not yet run |

### Core data handling (`crates/core`, `crates/api`, `crates/binder`, `crates/media`)

| Id | Severity | Finding | Status |
|---|---|---|---|
| CO-1 | Medium | One synced change from any member can stop the app opening on every device | fixed; joining falls back to the old choice for old anchors, and an unreadable only-owner role needs Q-70 |
| CO-2 | Medium | One planted value makes every later backup impossible to restore | fixed |
| CO-3 | Medium | A library pattern with many `*` hangs the appliance matcher (same as TL-3) | fixed; the library repository's own checker still needs the same limits (Q-64) |
| CO-4 | Low | A spreadsheet formula can be planted in the insurance list through the currency field | fixed |
| CO-5 | Low | Restoring a crafted backup can exhaust memory | fixed |
| CO-6 | Low | A failed import leaves the app half-filled and stuck | fixed |
| CO-7 | Low | A bad file reference makes every binder fail to print | fixed, one job-link test not yet run |
| CO-8 | Low | Another member's oversized photo can exhaust memory when printing | fixed, one job-link test not yet run |
| CO-9 | Low | Very large floor plans or far-future dates make the app crawl | fixed |
| CO-10 | Low | Job links could include photos they should not (not reachable from the screens today) | fixed, its test not yet run (Q-71) |
| CO-11 | Info | The "only the owner sees sensitive values" rule is enforced unevenly below the screens | later: Info, accepted under D-98 |
| CO-12 | Info | Floor-plan sizes are checked when drawn, not when received | partly: records are checked on read; the geometry functions still assume in-range points |

Checked and sound: text put into PDFs cannot break out; no file is written
under a name an outsider chooses; the binder's main volume leaks no sensitive
value.

### Android and iOS shell (`app/src-tauri`)

| Id | Severity | Finding | Status |
|---|---|---|---|
| SH-1 | Medium | Phone backups and phone-to-phone transfer carry the keys that let a phone act as a household device | fixed in Rust and tested here; Kotlin, Swift and the backup rules are written, not yet compiled or run on a device |
| SH-2 | Medium | On iOS the share sheet can be pointed at any file, the database included | fixed, not yet run on a device |
| SH-3 | Medium | Same as SY-6 | partly: same as SY-6 |
| SH-4 | Low | The printed recovery-key file stays in the app's cache until the next share (already listed as a known weakness) | fixed, not yet run on a device |
| SH-5 | Low | Android file sharing covers the whole cache folder | fixed, not yet run on a device |
| SH-6 | Low | Nothing stops the app's window being steered to another website | fixed, not yet run on a device |
| SH-7 | Low | The manual downloader accepts home-network addresses | fixed; the library repository's checker needs the same rule (Q-64) |
| SH-8 | Low | The recovery key and access codes appear in the recent-apps thumbnail | fixed, not yet run on a device |
| SH-9 | Low | Other apps can send the main screen made-up "open this task" requests | fixed, not yet run on a device |
| SH-10 | Low | No protection against look-alike overlay screens on older Android | fixed, not yet run on a device |
| SH-11 | Info | Release signing is not set up yet | owner: release signing and store settings (Q-65) |
| SH-12 | Info | Check debug settings in the finished release builds | owner: check on the finished release builds |
| SH-13 | Info | Task names show on the lock screen | fixed as the owner's decision D-296; Android choice awaits confirmation (Q-68); not yet run on a device |
| SH-14 | Info | The app's window may call more built-in functions than it uses | fixed |
| SH-15 | Info | "Try a reminder now" ships in release builds (fine) | later: Info, fine as it is |
| SH-16 | Info | Desktop: database readable by other users of the computer | partly: no guard against two desktop windows (Q-72) |

### Interface and web build (`app/src`)

| Id | Severity | Finding | Status |
|---|---|---|---|
| WE-1 | Medium | A synced attachment can claim to be a web page and open at the web app's own address | fixed, not yet run in a browser |
| WE-2 | Low | Nothing stops the web app being served from the sync server's address | partly: a sync already set up on the app's own address is not stopped |
| WE-3 | Low | The web app can be shown inside another site's frame | fixed in the app; the host must send the headers (GO-LIVE) |
| WE-4 | Low | A crash in the core leaves the web app waiting forever | fixed |
| WE-5 | Info | Downloads are read whole before their size is checked | partly: the worker checks size when the answer arrives |
| WE-6 | Info | The web content policy can be tighter | fixed, not yet seen in a browser |
| WE-7 | Info | A "Website" button appears for links the app then refuses to open | fixed |

Checked and sound: no text from anyone else becomes markup or script anywhere
in the app; link handling; no secrets in browser storage.

### Home Assistant, tools, build pipeline

| Id | Severity | Finding | Status |
|---|---|---|---|
| TL-1 | High | Library updates are not signed | owner: signing is built; make the keys and change the library repository's job (Q-63, Q-64) |
| CI-1 | High | No branch protection on either repository | owner: GitHub settings (Q-62) |
| BR-1 | Medium | The add-on prints its access tokens in its log | fixed, not yet run in Home Assistant; needs write access to its config folder (Q-67) |
| BR-2 | Medium | Home Assistant can add unlimited permanent records that sync to every phone | fixed |
| TL-2 | Medium | One library release with a huge version number blocks all later updates | fixed |
| TL-3 | Medium | Same as CO-3 | fixed; same as CO-3 |
| CI-2 | Medium | Build steps use tools by movable tag, not by fixed fingerprint | fixed, not yet run on GitHub |
| CI-3 | Medium | The library's publishing job runs build code while holding a write token (library repository) | owner: belongs to the library repository (Q-64); not changed |
| CI-4 | Medium | The shipping app's dependencies are never checked for known flaws | fixed, not yet run on GitHub (deny-app may be red at first) |
| CI-5 | Medium | The planned store-signing set-up would expose signing keys to every branch | owner: design only, not built (Q-65) |
| BR-3 | Low | Home Assistant can confirm a sensitive item exists by guessing its name | fixed |
| BR-4 | Low | The bridge's token file is briefly readable by other users | fixed |
| BR-5 | Low | Same as SV-5, in the add-on | fixed, Python not yet run |
| BR-6 | Low | Completions can be back-dated without limit through the bridge | fixed |
| TL-4 | Low | The library tool follows shortcuts out of its folder | fixed |
| TL-5 | Low | `hw export` writes sensitive values to a file others can read | fixed |
| CI-6 | Low | Builds are not pinned to exact tool versions | partly: Docker base images by tag, no Gradle dependency verification, Python tool dependencies unpinned |
| CI-8 | Low | The add-on image has no build pipeline yet | later: not touched (Q-75) |
| BR-7 | Info | Small bridge hardening items | fixed |
| CI-7 | Info | The bundled text-reading models have no checksum test | fixed |

Checked and clean: the whole git history holds no key, token or password; no
workflow runs untrusted code with secrets; `npm audit` reports nothing.

## What the review did not cover

- About thirty files of plain business logic in the core were not read
  (listed at the end of [core.md](2026-11-29-findings/core.md)).
- Nothing was run against a real phone, a real hosted server, Paddle,
  Postmark, Twilio or Apple's and Google's services; HO-4 in particular needs
  a check in Paddle's sandbox.
- The Android and iOS builds were read as source and settings, not as built
  packages (SH-12).
- Firefox and Safari behaviour for WE-1 was not tested (Chromium was).
- The `housewright-library` repository was looked at only where the app
  depends on it.

## After the fix pass

Written 2026-11-29 after the fix streams finished, including the one that
keeps the device's sync keys out of phone backups (SH-1; D-304 to D-309,
Q-77).

### Counts by status

102 findings (the 12 High findings are counted once, in their area).

| Status | Count | Findings |
|---|---|---|
| Fixed (tested on a computer; small notes are in the tables) | 53 | CR-1, SY-2, SV-1, SV-2, HO-2, HO-3, CR-4, CR-5, CR-6, SY-3, SY-4, SY-5, SY-7, SY-8, SY-10, SY-12, SV-4, SV-5, SV-6, SV-7, SV-8, HO-5, HO-6, HO-7, HO-8, HO-9, HO-10, HO-11, HO-12, HO-14, HO-15, CO-1, CO-2, CO-3, CO-4, CO-5, CO-6, CO-9, SH-7, SH-14, WE-3, WE-4, WE-7, BR-2, TL-2, TL-3, BR-3, BR-4, BR-6, TL-4, TL-5, BR-7, CI-7 |
| Fixed, but the part that matters has not run yet | 24 | SH-1, SY-1, SV-3, HO-1, HO-13, HO-16, CR-2, CO-7, CO-8, CO-10, SH-2, SH-4, SH-5, SH-6, SH-8, SH-9, SH-10, SH-13, WE-1, WE-6, BR-1, BR-5, CI-2, CI-4 |
| Partly | 10 | CR-3, CR-7, SY-6, SY-9, SH-3, SH-16, CO-12, WE-2, WE-5, CI-6 |
| Owner | 7 | HO-4, TL-1, CI-1, CI-3, CI-5, SH-11, SH-12 |
| Later | 8 | CR-8, CR-9, SY-11, SY-13, SV-9, CO-11, SH-15, CI-8 |

(HO-4 is the owner's to confirm in Paddle's sandbox although the server side is fixed. WE-3 is fixed in the app, and the host must also send the headers listed in GO-LIVE.)

### Written but never run, and where it will first run

| What | First real run |
|---|---|
| Swift for iOS (shared-folder checks, cover view, hidden-details text, device-key Keychain store and data protection, tests) | CI's `swift test` and iOS build, then the Simulator smoke test; a real iPhone for the rest |
| Kotlin for Android (file guards, launch token, lock-screen visibility, secure screen, Keystore device key, backup rules) | A real Android phone or emulator, including a restore from a backup, a phone-to-phone transfer and a launch before first unlock; Gradle build in CI (CI does not run Android unit tests) |
| Python for Home Assistant (config flow, diagnostics, add-on files and tests) | CI's pytest, ruff and mypy; the add-on image under a real Supervisor |
| Playwright specs (`library.spec.ts`, `landlord.spec.ts`, `web-security.spec.ts`) and Safari and Firefox | A browser run in CI or by hand |
| Paddle calls (subscription lookup, customer, refund fields, billing-page link) | Paddle's sandbox (GO-LIVE step 5) |
| Deploy files (`Caddyfile`, `nftables.conf`, `cloud-init.yaml`, systemd units) | The first hosting server (GO-LIVE step 9) |
| GitHub workflow pins, `deny-app`, `npm audit` step, Gradle wrapper check, Dependabot, CODEOWNERS | The first CI run after merging |
| One job-link test (`job_links_take_only_the_tasks_own_thing_photos_and_skip_unreadable_ones`), clippy on some crates, the desktop shell build, and a full workspace test of the combined branch | The next full `cargo test --workspace` and clippy run |
| The library repository's publish job and checker changes | Not written; need the owner's go-ahead (Q-64) |
| A real race on the sign-in attempt counter (HO-11) | Not planned; the check is one SQL statement |

### What the first full runs showed (later the same day)

The table above was written before the branch had been run as a whole. It
then was: every Rust package's tests on one machine, the browser tests against
the installed Chrome, and GitHub's CI on pull request 17. On commit `c84cb68`
every CI job passed: formatting, lint and the Rust tests; both dependency
checks; Home Assistant's Python tests; the web job with Playwright; the iOS
job (Swift tests, the Simulator build of the whole app, the smoke test); and
the Android build.

Getting there turned up these, all fixed on the branch:

| Found by | What | Kind |
|---|---|---|
| The full Rust run | Two tests written by different streams disagreed with each other's fixes (a job-link photo count; a file-sync test that could no longer write its bad record) | Tests corrected |
| Lint on all targets | Two test tables with over-long types | Tidied |
| The new app dependency check | Five crates that come with Tauri are under the Mozilla Public License 2.0, which was not on the allowed list | Allowed by name, noted in THIRD-PARTY.md |
| Both dependency checks | An advisory published that day against `curve25519-dalek` 5.0.0 (RUSTSEC-2026-0620; an optional code path Housewright never switched on) | Raised to 5.1.0 |
| The Android job | A set-up step asked for an SDK package that no longer exists | Fixed |
| Playwright | Four tests needed updating for deliberate changes (meter reading limit, the web app's origin for hosted sign-in, a tab that opens before it navigates, a test page Chrome refused to frame) | Tests corrected |
| Playwright | Turning on sync without the server's registration token no longer said a token was needed (the app shows fixed words per error code, and that refusal shared a generic code) | Real regression: new error codes and plain sentences |
| Playwright | The web content policy named an address form browsers reject | Removed |

The Android app was then upgraded and exercised on an emulator, over an older
build with a real test household on it: see
[2026-11-29-emulator/](2026-11-29-emulator/README.md). Everything tried
worked, including the sealing of the old plain sync keys, the lock-screen
setting on a locked emulator, the blacked-out recovery-key screen, sync
set-up against the hardened server, and a copy arriving with another key.

Still never run, after all that: the Android app on a real phone; StrongBox
and real backups on either phone; a real iPhone; Safari and Firefox; the one library-update browser test that needs a test-key build; the
Home Assistant add-on image; the hosting set-up files; real Paddle, Postmark
and Twilio; the desktop app. `docs/SECURITY.md` ("Not yet run") keeps this
list current.

### The owner's list

Each is a question in `docs/DECISIONS.md` (Q-62 to Q-77), with the choice spelled out.

1. Protect the GitHub branches and tags, on both repositories (CI-1, Q-62).
2. Make the library signing keys and adopt the offline signing routine (TL-1, Q-63).
3. Allow the library repository's publishing job to be changed (CI-3, TL-1, Q-64).
4. Say how store signing keys will be kept (CI-5, SH-11, Q-65).
5. Confirm in Paddle's sandbox how customers are matched (HO-4, Q-66).
6. Decide whether the Home Assistant add-on may write to Home Assistant's config folder (BR-1, Q-67).
7. Confirm the Android lock-screen choice, "secret" rather than "private" (SH-13, Q-68).
8. Whether a phone restored from a backup should keep the household's data (the existing Q-57), and whether it may join again without being emptied first (SH-1, Q-77).
9. Smaller choices: titles of sensitive things in hosted reminders (Q-69), at least one owner on read (Q-70), photos in job links when the place is hidden (Q-71), a desktop single-window guard (Q-72), trial size (Q-73), bounced e-mail handling (Q-74), the add-on image build (Q-75), the web app's address (Q-76).
10. Release checks on the finished builds (SH-11, SH-12), in GO-LIVE step 13b and IOS-RELEASE.
