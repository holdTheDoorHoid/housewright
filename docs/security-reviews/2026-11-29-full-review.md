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

| Id | What could happen | Who could do it |
|---|---|---|
| CR-1 | The device list is frozen for good: no device can ever be removed or added again, so a stolen phone can never be cut off and the recovery key cannot be replaced. | Whoever holds an unlocked owner phone |
| SY-1 | The app freezes on every launch, and "Stop syncing" cannot get through. | The sync server (or whoever breaks into it) |
| SY-2 | Task titles and due times of every hosted household are uploaded to the server, with no reminder extra switched on. | Whoever breaks into the hosting server |
| SV-1 | The sync server stops answering every household for minutes to hours after one upload. | Any device of any household (on hosting: a free trial) |
| SV-2 | The hosted server is saturated by requests to create a household, before the claim or any rate limit is checked. | Anyone on the internet |
| SV-3 | The server runs out of connections or memory: no timeouts anywhere. | Anyone on the internet |
| HO-1 | Payment notices from Paddle are turned away, so people who pay are never activated and are later deleted. | Anyone with four internet addresses |
| HO-2 | The hosted server stops, by opening server-copy downloads and never reading them. | One free trial |
| HO-3 | Nobody's reminders are sent, and the service sends unlimited e-mail or push at the operator's cost. | One free trial |
| HO-4 | Another customer's billing page (invoices, address, cancel button) is opened. Depends on how Paddle matches customers; to be confirmed in Paddle's sandbox. | Any paying customer who types the victim's e-mail at checkout |
| TL-1 | A changed appliance library reaches every app that checks for updates: scam support numbers, changed safety steps, manuals downloaded from the attacker. | Whoever gets one GitHub login, token or merged change |
| CI-1 | Anything is pushed straight to `main` or the library's published branch; nothing requires checks to pass. | Whoever gets a GitHub login or token with write access |

## All findings by area

Status: **fix** = fixed on the `security-hardening` branch (see the fixes
folder for the test that proves it); **owner** = needs something only the owner
can do (an account setting, a key, a policy choice); **later** = written up,
not changed in this pass, with the reason.

The Status column is filled in at the end of the fix pass. Until then, see the
summary at the end of this file.

### Cryptography (`crates/crypto`, the tenant page's crypto)

| Id | Severity | Finding |
|---|---|---|
| CR-1 | High | A duplicated "removed" entry freezes the device list for good |
| CR-2 | Medium | The tenant page trusts a public key that every link holder could forge; server plus any one link holder can read other senders' reports |
| CR-3 | Low | The server can show a tenant an older version of the link's page content |
| CR-4 | Low | An unchecked second signature lets a server fake "this owner forked the device list" alarms |
| CR-5 | Low | Hex decoding accepts `+` and capitals, so a server can alter signed fields and get honest batches dropped |
| CR-6 | Low | Typing a recovery key with a long dash can crash the restore screen |
| CR-7 | Info | Small gaps in wiping keys from memory |
| CR-8 | Info | Harmless decoder differences between the Rust and browser code |
| CR-9 | Info | An old signed tenant-page release cannot be revoked |

Checked and sound: every signature and encryption construction, key
wrapping, the pairing safety number, the recovery key, random number sources
on every platform.

### Sync client (`crates/sync`, `crates/api`)

| Id | Severity | Finding |
|---|---|---|
| SY-1 | High | Endless server-driven loops while the app's one lock is held |
| SY-2 | High | The hosting server decides who gets reminders and whether they include titles |
| SY-3 | Medium | One bad file reference from any member stops photo and document sync for everyone |
| SY-4 | Medium | A member working with the server can fill every phone's storage with held batches |
| SY-5 | Low | The first device's pre-sync history is applied before it is checked against its commitment |
| SY-6 | Low | Redirects are followed anywhere, including plain http and home-network addresses (same as SH-3) |
| SY-7 | Low | Text chosen by the server appears as an app status line (a route for "type your recovery key here" scams) |
| SY-8 | Low | A batch from a newer app version can be overwritten and lost |
| SY-9 | Low | Responses up to 64 MB are read into memory for every request |
| SY-10 | Info | Arithmetic on numbers the server supplies can wrap |
| SY-11 | Info | A signed request is not tied to one server address |
| SY-12 | Info | "Stop syncing" forgets the tenant-page safety floor |
| SY-13 | Info | The payment-page check accepts any Paddle seller |

### Sync server (`crates/server`)

| Id | Severity | Finding |
|---|---|---|
| SV-1 | High | Storage use recounted from scratch for every batch, under the server's one database lock |
| SV-2 | High | Hosted household creation does its work before the claim and rate limit |
| SV-3 | High | No timeouts or connection limits; uploads buffered before any check |
| SV-4 | Medium | Junk requests use up the server-wide pairing and recovery allowance |
| SV-5 | Low | The client address used for rate limits can be spoofed in some setups |
| SV-6 | Low | A protective header the security document relies on is missing from API answers |
| SV-7 | Low | Any website can talk to a home server that allows open registration |
| SV-8 | Info | One oversized recall notice would stall the recall feed |
| SV-9 | Info | Same as SY-11 |

Checked and sound: who may call every route (table in the server notes),
household isolation, database queries, file paths, the tenant page's script.

### Hosted service (`crates/server/src/hosted`, `deploy/hosted`)

| Id | Severity | Finding |
|---|---|---|
| HO-1 | High | Webhook rate limit spent before the signature check; lost payment notices never recovered |
| HO-2 | High | Stalled downloads pin server threads |
| HO-3 | High | One household can take every reminder slot; no cap on e-mail or push volume |
| HO-4 | High (to confirm) | The server trusts whichever Paddle customer a payment names |
| HO-5 | Medium | Unlimited free trials can fill the disk |
| HO-6 | Medium | Mail limits count `name+1@`, `name+2@` as different people |
| HO-7 | Medium | One network can use up the whole service's daily sign-in e-mail allowance |
| HO-8 | Low | Shared limits on downloads, reminder addresses and label reading spent by junk |
| HO-9 | Low | A household that pays at the last second can still be deleted |
| HO-10 | Low | No limit on calls that reach Paddle |
| HO-11 | Low | Unlimited guesses at sign-in codes (the code is long; impractical today) |
| HO-12 | Low | The privacy policy says internet addresses are not stored; scrambled copies are, and reach backups |
| HO-13 | Low | Refunded top-ups keep their credit |
| HO-14 | Info | A changed subscription ignores later cancellation |
| HO-15 | Info | Test-mode providers can be configured on a public address |
| HO-16 | Info | Server set-up files: firewall gap at first boot, missing timeouts, more sandboxing possible |

### Core data handling (`crates/core`, `crates/api`, `crates/binder`, `crates/media`)

| Id | Severity | Finding |
|---|---|---|
| CO-1 | Medium | One synced change from any member can stop the app opening on every device |
| CO-2 | Medium | One planted value makes every later backup impossible to restore |
| CO-3 | Medium | A library pattern with many `*` hangs the appliance matcher (same as TL-3) |
| CO-4 | Low | A spreadsheet formula can be planted in the insurance list through the currency field |
| CO-5 | Low | Restoring a crafted backup can exhaust memory |
| CO-6 | Low | A failed import leaves the app half-filled and stuck |
| CO-7 | Low | A bad file reference makes every binder fail to print |
| CO-8 | Low | Another member's oversized photo can exhaust memory when printing |
| CO-9 | Low | Very large floor plans or far-future dates make the app crawl |
| CO-10 | Low | Job links could include photos they should not (not reachable from the screens today) |
| CO-11 | Info | The "only the owner sees sensitive values" rule is enforced unevenly below the screens |
| CO-12 | Info | Floor-plan sizes are checked when drawn, not when received |

Checked and sound: text put into PDFs cannot break out; no file is written
under a name an outsider chooses; the binder's main volume leaks no sensitive
value.

### Android and iOS shell (`app/src-tauri`)

| Id | Severity | Finding |
|---|---|---|
| SH-1 | Medium | Phone backups and phone-to-phone transfer carry the keys that let a phone act as a household device |
| SH-2 | Medium | On iOS the share sheet can be pointed at any file, the database included |
| SH-3 | Medium | Same as SY-6 |
| SH-4 | Low | The printed recovery-key file stays in the app's cache until the next share (already listed as a known weakness) |
| SH-5 | Low | Android file sharing covers the whole cache folder |
| SH-6 | Low | Nothing stops the app's window being steered to another website |
| SH-7 | Low | The manual downloader accepts home-network addresses |
| SH-8 | Low | The recovery key and access codes appear in the recent-apps thumbnail |
| SH-9 | Low | Other apps can send the main screen made-up "open this task" requests |
| SH-10 | Low | No protection against look-alike overlay screens on older Android |
| SH-11 | Info | Release signing is not set up yet |
| SH-12 | Info | Check debug settings in the finished release builds |
| SH-13 | Info | Task names show on the lock screen |
| SH-14 | Info | The app's window may call more built-in functions than it uses |
| SH-15 | Info | "Try a reminder now" ships in release builds (fine) |
| SH-16 | Info | Desktop: database readable by other users of the computer |

### Interface and web build (`app/src`)

| Id | Severity | Finding |
|---|---|---|
| WE-1 | Medium | A synced attachment can claim to be a web page and open at the web app's own address |
| WE-2 | Low | Nothing stops the web app being served from the sync server's address |
| WE-3 | Low | The web app can be shown inside another site's frame |
| WE-4 | Low | A crash in the core leaves the web app waiting forever |
| WE-5 | Info | Downloads are read whole before their size is checked |
| WE-6 | Info | The web content policy can be tighter |
| WE-7 | Info | A "Website" button appears for links the app then refuses to open |

Checked and sound: no text from anyone else becomes markup or script anywhere
in the app; link handling; no secrets in browser storage.

### Home Assistant, tools, build pipeline

| Id | Severity | Finding |
|---|---|---|
| TL-1 | High | Library updates are not signed |
| CI-1 | High | No branch protection on either repository |
| BR-1 | Medium | The add-on prints its access tokens in its log |
| BR-2 | Medium | Home Assistant can add unlimited permanent records that sync to every phone |
| TL-2 | Medium | One library release with a huge version number blocks all later updates |
| TL-3 | Medium | Same as CO-3 |
| CI-2 | Medium | Build steps use tools by movable tag, not by fixed fingerprint |
| CI-3 | Medium | The library's publishing job runs build code while holding a write token (library repository) |
| CI-4 | Medium | The shipping app's dependencies are never checked for known flaws |
| CI-5 | Medium | The planned store-signing set-up would expose signing keys to every branch |
| BR-3 | Low | Home Assistant can confirm a sensitive item exists by guessing its name |
| BR-4 | Low | The bridge's token file is briefly readable by other users |
| BR-5 | Low | Same as SV-5, in the add-on |
| BR-6 | Low | Completions can be back-dated without limit through the bridge |
| TL-4 | Low | The library tool follows shortcuts out of its folder |
| TL-5 | Low | `hw export` writes sensitive values to a file others can read |
| CI-6 | Low | Builds are not pinned to exact tool versions |
| CI-8 | Low | The add-on image has no build pipeline yet |
| BR-7 | Info | Small bridge hardening items |
| CI-7 | Info | The bundled text-reading models have no checksum test |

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
