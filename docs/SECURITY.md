# Security: sync and encryption

Status: Phase 6, 2026-11-28; Housewright hosting added in Phase 11 and report and job links
added in Phase 12 (both 2026-11-28); **reviewed in full on 2026-11-29**, and the
findings fixed the same day: see
[security-reviews/2026-11-29-full-review.md](security-reviews/2026-11-29-full-review.md)
(verdict, every finding, what was fixed and what was not) and the
"Not yet run" list at the start of "Design for a reviewer" below. Earlier
reviews: [phase 6](security-reviews/2026-11-28-phase6-review.md),
[phase 11](security-reviews/2026-11-28-phase11-review.md),
[phase 12](security-reviews/2026-11-28-phase12-review.md). Written for the
owner first (plain language), then for a reviewer (exact constructions and
byte layouts). Decisions are D-89 to D-98, and D-241 to D-303 for the 2026-11-29
fixes, in [DECISIONS.md](DECISIONS.md). Code: `crates/crypto` (every
primitive and format), `crates/sync` (the client), `crates/server` (the
relay).

## In plain language

**Sync is off unless you turn it on.** Without it, nothing leaves the device
(D-11). With it, your devices share the household through a server you
choose: one you or someone you trust runs, or Housewright hosting
(Phase 11, below), which is exactly as encrypted.

**The server cannot read your household.** Every change and every photo is
locked on your device before it is sent, with a key the server never has.
The server stores locked boxes and passes them on. That holds even if the
server is hacked, or its operator is curious, or a court asks them: they
have nothing readable to give.

**What the server operator can see**, because no design can hide it from
the machine that stores and relays the boxes:

- that a household exists, how many devices it has, and their public keys
  (each device is identified by a key, not a name or e-mail);
- which devices belong to the same person (an anonymous person number, not
  a name) and each device's role (owner, member, limited);
- when each device connects, roughly how much it sends and how often
  (number of changes in a batch is hidden; sizes are rounded up to 256
  bytes for changes and 4 KB for files);
- that an Android phone is switched on and online: while sync is on, it
  connects about once an hour even when the app is closed (background
  sync, D-316);
- how many photos and documents there are and their approximate sizes;
- the internet address devices connect from (as any server would);
- when a device is added or removed, and the time a batch's newest change
  was made (used to stop wrong clocks; see below).

**What the operator cannot see:** task names, things, rooms, notes,
completions, costs, the home facts sheet and its codes, photos, documents,
people's and devices' names, the household's name, the address.

**Adding a device or person.** An owner's device shows a code (and a QR
code). The new device types it. The code is good once, for ten minutes, and
is not the household's key: it only lets the two devices talk privately
through the server. Both screens then show the same six-digit number. The
new device's person says "they match" first; only then can the owner say
yes. If someone were interfering, the numbers would differ and nothing
would be shared, provided the people actually compare them: the owner's
screen says to say no if the new device shows an error or another number.

**Removing a device or person.** An owner removes it from the device list.
The server stops serving it at once, and the household gets a new key, so
the removed device cannot read anything added afterwards, and cannot write
anything new: every device refuses its batches except the ones it really
sent before removal. Two honest limits: what was already on that device
stays on it (removing cannot reach into a phone and delete data); and if
the person removed also controls the sync server, the server could keep
the removal from your other devices for a while. Devices notice when
another device knows of a newer device list than the server gives them,
and then stop sending changes until it arrives (D-103, D-106; only a
version signed by an owner's device counts, so a member cannot fake one),
but a server that hides it from every device at once is not detected. Removing an owner's
device needs the recovery key (D-101). Every device shows a notice when a
device is added or removed elsewhere.

**The recovery key** is shown once when sync is set up, and can be printed
on the sealed volume of the house binder. It is the only way to get the
household back if every device is lost. Housewright does not keep a copy,
on the device or the server. **If every device and the recovery key are
lost, the data is gone; nobody can recover it.** It is also the
household's master key: whoever holds it can read everything, add a device
and, with that device, remove the others. If the paper is seen by the wrong
person, make a new recovery key at once (Settings, Sync and devices; this
needs the current key), check the device list and remove anything unknown.
If the paper is lost (not stolen), the owner cannot make a new one without
it: make a full backup, stop syncing, and set sync up again (a new
household on the server; other devices pair again).

**A stolen phone.** If it is unlocked (or its lock is weak), the thief can
see everything on it, as with any app: the household's data is stored on
the device so the app works offline. Remove that phone from another
device's device list as soon as you can (this needs the recovery key if
it was an owner's phone): it then gets nothing new. A stolen owner's phone
can add devices and remove members' devices, but it cannot remove the
owner's other devices or replace the recovery key without the paper; every
device is told about what it does. Use a screen lock. (Encrypting the database on the phone would not help against a
thief who can unlock the phone, because the app has to be able to open it.)
Someone who gets only a backup of the phone (or the file a phone-to-phone
transfer copies) can read the household's records in it, but cannot act as the
phone or read anything synced later: the phone's sync key stays in the phone's
own key storage and is not in the backup (SH-1). A phone restored from a backup
or moved to a new phone keeps all its records, but sync is off on it: it says
so once and must be added as a new device (remove Housewright, install it
again, join).

**Wrong clocks.** Changes carry the time they were made. A device whose
clock is far ahead could otherwise make its edits win over everyone's for
years. So the server and every device refuse changes stamped more than five
minutes ahead of the server's clock, and the app says "this device's clock
looks wrong" in plain words. The changes wait on that device until its
clock is right.

**Home Assistant (Phase 7).** Home Assistant can only see your household
through the *bridge*, a Housewright device that runs on the same machine
(or as its add-on). The bridge is a full household member, like a family
member's phone: it holds the household's keys and a complete copy of the
data, in its own database on that machine. Anyone who controls the Home
Assistant machine (an administrator account, a malicious custom
integration or add-on, someone with the disk) can therefore read
everything the household has, including sensitive values, by reading the
bridge's database. Only connect Home Assistant if you trust that machine
as much as your phone. What the bridge *passes to Home Assistant* is much
less (see "The Home Assistant bridge" below), and it never acts as an
owner: it cannot add or remove devices. Remove it in Sync and devices and
it stops receiving anything new.

**What the 2026-11-29 review changed for you.** An independent review
found no way to read a household's data, but several ways to make things
stop working, and a few promises the code did not keep. They are fixed.
In plain words: a hostile sync server, or one member, can no longer freeze
the app or the device list, fill a phone's storage with held changes, or make
the app show scam text as its own status line. A stolen owner phone can no
longer make itself impossible to remove. A hosted server that is broken into
no longer learns titles unless the person ticked "include titles" on that
phone. Tenant and contractor links are signed by the household, so a server
working with one link holder cannot swap the page's key or numbers. A library
update must be signed by the owner's key before any app takes it (the key does
not exist yet, so no update is accepted for now). Some of this has been
written and tested only on a computer, not yet on a phone, in a browser or in
GitHub; the list "Not yet run" in the reviewer part says exactly what.

## Threat model

Rows marked "(2026-11-29)" were rewritten after the full review.

| Who | Can | Cannot (by design) |
|---|---|---|
| Server operator, or anyone who copies the server's disk (2026-11-29) | see the metadata above; delete or withhold data, including hiding a new device list from every device at once (denial of service, and delayed removals); replay old data it holds; make chosen devices refuse a batch by lying about receive times; keep a sync running only for the bounded time and steps below (it can slow a sync, not freeze the app); see roughly when each Android phone is on and online, from its hourly background sync even while the app is closed (D-316); serve an older genuine link manifest to a browser that has never opened the link | read any household content; change content undetected; add a device to a household; impersonate a device; make devices accept an operation from outside the household, or a second batch under a device's used number; move data between households or key epochs; keep the app's lock busy without end or stop "Stop syncing" from getting through (D-245); hold a phone's background sync past its few seconds, or make it fetch tenants' reports or do hosting work while the app is closed (D-316); fill phones with held batches (D-248); show its own words as an app message (D-249); redirect a device to another address (D-246); decide who gets reminders or whether they carry titles (D-244) |
| Network attacker (no TLS, or broken TLS) | the same as the operator, plus see who talks to which server | the same as the operator: TLS protects metadata only, the content is end-to-end encrypted anyway |
| Someone who sees the pairing code (a photo of the QR) | try to join in the ten minutes before the real device | join unnoticed: the safety number would not match (see "Pairing") |
| A removed member | keep what was already on their device; with the help of the server operator, read what other devices still seal under the old key while the server hides the removal from all of them (D-103) | read anything sealed after the other devices know of the removal; push or pull through the server; inject batches through a colluding server (refused by every device, D-99) |
| A household member (2026-11-29) | read everything (they hold the household key); write changes in their own name, including edits and deletes of shared things (a delete is permanent on every device; only a backup brings it back); write a record that is unreadable or too deep and so is refused (the refusal is the same on every device, D-271); hold up to 64 batches ahead of their chain on other devices | add or remove devices; write changes, or records ("done by"), in another member's name; replace another member's records (all refused by every device, D-104); delete the household, a member or a property (ignored everywhere, D-270); make the app unable to open, or a backup unable to restore (D-270, D-272); make a file record name a web page (D-273) |
| Whoever controls the Home Assistant machine (Phase 7) | read the bridge's whole copy, sensitive values included, from its database; with the bridge's API token, mark tasks done, snooze them, add readings, events and things, within the bridge's budgets (D-298; in the bridge's name, labelled "via Home Assistant") | act as an owner (the bridge is a member); add or remove devices; write in another member's name (`done_by` is only a label); anything after the bridge is removed |
| A program on the Home Assistant machine without the bridge's token | reach `/api/v1/health` | read or change anything (every other route needs the token, compared in constant time); a web page in a browser cannot read answers (no CORS) |
| A thief with an unlocked device (2026-11-29) | read everything on it; act as that device until it is removed; if an owner's: add devices, remove members' devices (everyone is told) | remove the owner's other devices or replace the recovery key without the paper (D-101); freeze the device list with a repeated removal entry (refused, D-241); anything after removal |
| Someone who holds a phone backup or a transferred copy (2026-11-29, SH-1) | read every record and photo in it (Q-57); with a backup made by an earlier test build, also act as the phone, since those values were stored plain | act as the phone or read anything synced later (the sync keys are sealed under a key that stays in the phone's Keystore or Keychain); use or cancel the hosting account; a restored copy keeps its records but no identity |
| Whoever controls the library repository (2026-11-29) | stop updates (devices keep their library); replay an old genuine signed note until its `not_after` (at most 180 days); with the owner's signing key stolen: publish misleading free text, steps and intervals for existing families, new families with links on a brand's real domains, and new brands with domains of their own | get an unsigned or altered library accepted; move a shipped brand's links, manual downloads or phone number, add a shared domain, or rename a new brand as a shipped one (D-282); freeze devices with a far-future version (D-280); run code or read household data. With no signing key made yet, nothing is accepted at all |
| A link holder (tenant or contractor) (2026-11-29) | see what the page shows; send reports within the link's limits (a hostile server working with them gets no more) | read other senders' reports; make a browser that opened the genuine link use another key or show other numbers (D-285, a manifest not signed by the household is refused); show a job photo that is not the task's own thing's, or a sensitive one (D-287) |
| A hosted-service customer or visitor (2026-11-29) | start one free trial per mailbox; send unlimited junk that costs only its own budget | freeze the server with junk webhooks, stalled downloads or created households (D-253, D-258, D-259); take every reminder slot (D-260); reach another customer's billing page (D-261, to be confirmed in Paddle's sandbox, Q-66) |
| A thief with the recovery key paper and the server address | read everything; add a device as owner; with that device and the paper, remove the owner's devices and replace the key, i.e. take the household over | do it unseen: every remaining device is told; nothing, if the owner replaced the key first |

Out of scope for Phase 6: a compromised device operating system, attacks
on the app's update channel, side channels on the device, and a server that
equivocates (shows different devices different histories; see "Known
weaknesses").

## Design for a reviewer

### Not yet run (2026-11-29, after the first CI runs)

The fixes after the full review were made in parallel streams, each testing
what its machine could, and then run together: on one machine (every Rust
package's tests, the interface tests, the browser tests against the installed
Chrome) and in GitHub's CI on pull request 17, where every job passed on
commit `c84cb68`: formatting, lint and the whole Rust test suite; both
dependency checks; the Home Assistant integration's pytest, ruff and mypy;
the web job (type check, unit tests, bundle, Playwright in Chromium); the iOS
job (the Swift rules package's tests, the Rust tests on macOS, the Simulator
build of the whole app with the Swift plugin, and the Simulator smoke test);
and the Android job (a debug APK built by Gradle, so all the Kotlin compiles).

What is below is written, and compiled where that is said, but **has not been
run**. A claim in this document that rests on one of these is marked
"(not yet run)". Do not read it as tested.

- **Android on a real phone.** The app was upgraded and exercised on an
  Android 15 emulator
  ([security-reviews/2026-11-29-emulator/](security-reviews/2026-11-29-emulator/README.md)):
  it starts with the narrower set of commands, seals the old plain sync keys,
  hands a file to the viewer by name, clears the shared folder, ignores
  made-up launch requests and broadcasts, hides a reminder from a locked
  screen when the setting is on, blacks out screenshots of the recovery key,
  sets up sync against the hardened server, and treats a copy with another
  key as a copy. Not exercised even there: the touch filter against overlays,
  a page being steered to another site, the share sheet, a second device.
  No real phone has run it. CI does not run the Kotlin unit tests
  (`GuardsTest`).
- **Real key stores and real backups, on both phones.** StrongBox (the
  emulator has none; the ordinary Android key store was used there), the
  iPhone Keychain item, a restore from a Google, iCloud or
  Finder backup, a phone-to-phone transfer, and a launch before the first
  unlock (SH-1). The Simulator smoke test starts the app and so runs the
  hand-over of the device key once, on a Simulator.
- **iOS on a real iPhone.** The Simulator ran; no phone did. The cover view
  in the app switcher, Quick Look's dismissal and the share sheet's
  completion are compiled and not exercised by the smoke test.
- **Browsers other than Chromium.** Safari and Firefox are untested, for link
  signatures, the content policy and attachment handling alike.
- **The library update test with a signing key.** One Playwright test
  (`library.spec.ts`, "library updates (test-key build)") needs a web build
  made with the `library-test-key` feature and is skipped everywhere; the
  same path is covered in Rust (`crates/api/tests/library.rs`, the `tl1_`
  tests).
- **The Home Assistant add-on.** Its image was never built or run under
  Supervisor; the integration's tests run against the bridge, not the add-on.
- **Deployment files.** The Caddyfile, `nftables.conf`, `cloud-init.yaml`, and
  the systemd units for hosting and backup were re-read for syntax and the YAML
  parsed; none was run (no Caddy, nft, systemd or cloud-init on the machine).
- **Real Paddle.** `lookup_subscription`, `subscription_of`, the customer
  calls, the billing-page link and the refund (`adjustment`) fields are written
  from Paddle's documentation and have never run against Paddle or its sandbox
  (Q-66). The same goes for real Postmark and Twilio.
- **GitHub settings.** Dependabot's *version* updates began the moment
  `dependabot.yml` reached `main` (the file alone switches them on; an
  earlier version of this list said otherwise), and `CODEOWNERS` already asks
  the owner to review every pull request. Still off until the owner changes
  the repository's settings (Q-62): Dependabot alerts and security updates,
  branch and tag protection, and "require review from code owners".
- **The desktop app.** `the_desktop_database_is_the_users_alone` runs only in
  a desktop build, and the desktop shell is not built by CI or on the machine
  that changed it.
- **The library repository.** Its publishing job and its checker still need the
  changes in "Library hookup" below; none was made.
- **A real race** for the sign-in attempt counter (HO-11): the check is one SQL
  statement, not tested by concurrent requests.

All primitives come from mainstream RustCrypto and dalek crates; no
primitive is home-made. Versions as locked on 2026-11-28:

| Crate | Version | Used for |
|---|---|---|
| `ed25519-dalek` | 3.0.0 | Ed25519 signatures (`verify_strict` everywhere) |
| `hpke` (rust-hpke) | 0.15.2 | RFC 9180 HPKE, base mode, DHKEM(X25519, HKDF-SHA256), HKDF-SHA256, ChaCha20-Poly1305 |
| `x25519-dalek` / `curve25519-dalek` | 3.0.0 / 5.1.0 | inside `hpke` and `ed25519-dalek` |
| `chacha20poly1305` | 0.11.0 | XChaCha20-Poly1305 |
| `hkdf` | 0.13.0 | HKDF-SHA256 |
| `hmac` | 0.13.0 | HMAC-SHA256 |
| `sha2` | 0.11.2 | SHA-256 |
| `zeroize` | 1.9 | wiping secrets from memory |
| `getrandom` | 0.4.3 | the operating system's random number generator (Web Crypto `getRandomValues` in the browser) |

`curve25519-dalek` was raised from 5.0.0 to 5.1.0 on 2026-11-29, the day
RUSTSEC-2026-0620 was published: wrong results from one optional
processor-specific code path (AVX-512), which no Housewright build switched
on. The dependency checks in CI caught it within hours of publication.

Earlier versions of the dalek crates and of `chacha20poly1305` were audited
(Quarkslab 2019 for curve25519-dalek/ed25519-dalek; NCC Group 2020 for the
RustCrypto AEADs); the exact versions above have not been separately
audited, and `hpke` has had no published audit (it is tested against the
RFC 9180 vectors). A reviewer should treat "audited" as "audited family".

### Encodings used everywhere

- `transcript(label, parts…)` = `u32be(len(label)) ‖ label ‖ u32be(len(p1)) ‖ p1 ‖ …`.
  Every signature input and every AEAD associated data is a transcript with
  its own label (`housewright/v1/...`), so no two contexts can collide.
- Binary values in JSON are base64url without padding; ids are lowercase hex,
  and **only** lowercase `0-9a-f`: a capital letter or a leading `+` is
  refused wherever hex is read (D-241), so each byte string has one spelling
  and a server cannot change a signed field into another spelling of it
  (`encoding::unhex`, `is_hex`). Test: `encoding::tests::hex_is_strict_lowercase`.
- Signatures are over exact bytes (the roster body is signed as the bytes
  sent, not a re-serialisation).

### Identities and keys

- **Device**: two 32-byte random seeds. Ed25519 signing key from the first;
  X25519 key pair from the second through HPKE `DeriveKeyPair`. Device id =
  first 16 bytes of `SHA-256(transcript("housewright/v1/device-id", ed25519_pk))`,
  so an id is bound to its signing key (`DevicePublic::check`).
- **Space**: the household's id on the server, 16 random bytes, unrelated to
  the household id inside the data (a UUIDv7, which embeds a timestamp).
- **Household key chain**: `K_0, K_1, …`, 32 random bytes each, one per
  epoch. Serialised as `u32be(n) ‖ K_0 ‖ … ‖ K_{n-1}`.
- **Purpose keys**: `HKDF-SHA256(ikm = K_e, salt = space, info = label ‖ u32be(e))`
  with labels `housewright/v1/key/ops`, `…/blobs`, `…/labels`,
  `…/blob-names` (the last always from `K_0`).

### Key envelopes (wrapping the chain to a device)

HPKE base mode, single-shot, suite X25519-HKDF-SHA256 / HKDF-SHA256 /
ChaCha20-Poly1305:

- `info = transcript("housewright/v1/wrap-info", space, recipient_id, recipient_x25519_pk, u32be(epoch))`
- `aad = transcript("housewright/v1/wrap-aad", sender_id)`
- plaintext = the whole key chain up to `epoch`.
- The sender signs `transcript("housewright/v1/wrap-sig", space, recipient_id, u32be(epoch), sender_id, enc, ct)`.

A receiver opens an envelope only if the signer is an owner (or the
recovery identity) in the roster version that started that epoch (or a
manager added later in the same epoch), and only if the new chain extends
the chain it already has (`is_prefix_of`).

The baseline asked for XChaCha20-Poly1305 here; HPKE uses ChaCha20-Poly1305
with nonces derived inside HPKE, which is safe (one message per context) and
lets the construction be the standard one with test vectors rather than our
own composition (D-89).

### Operation batches

A device pushes its operations in batches (up to 400 operations or about
512 KB). Header, in the clear:

```
v=1, space, epoch, batch_id (16 random bytes, hex), device, device_seq (u64,
the device's own counter), max_wall_ms (largest HLC wall time inside),
nonce (24 random bytes)
```

- `aad = transcript("housewright/v1/batch", v, space, u32be(epoch), batch_id, device, u64be(device_seq), u64be(max_wall_ms), nonce)`
- `ct = XChaCha20-Poly1305(ops key of epoch, nonce, pad(JSON ops, 256), aad)`;
  `pad` = `u32be(len) ‖ data ‖ zeros` to a multiple of 256 bytes.
- `sig = Ed25519(device, transcript("housewright/v1/batch-sig", aad, ct))`.

The server checks the signature with the device's registered key, that the
header names the authenticated device and its household, that the epoch is
not ahead of the household's, and the clock guard. Every receiver checks,
in order (`SyncClient::accept`):

1. the author device is in the current roster, or was removed with
   `device_seq ≤ last_seq` (the remover's last-seen number for it);
2. it is not the recovery identity;
3. signature, then decryption under the epoch's key with the header as AAD
   (so a batch cannot be moved to another household, epoch, device or
   sequence number; it would fail to decrypt even if an insider re-signed it);
4. every operation's clock ≤ `max_wall_ms` ≤ server receive time + 5 min;
5. every operation's `author`, and the `by` of every record, is the member
   the device belongs to (owners included); the only exception is history
   from before sync was set up (operations older than the genesis roster),
   sent once by the founding device.

Before those content checks, the chain rules (D-99, D-107): each device's
batches form a hash chain (`prev` in the signed header and the AAD). A
receiver applies a device's batch only as the next link after the last one
it applied from it. A batch further ahead is held (signature checked, one
per number) while the missing numbers are fetched by device and number, but
only up to 64 numbers ahead of the chain and within 32 MB per device and 64 MB
for all held batches (`GAP_WINDOW`; D-248, SY-4). Further ones are not stored;
the highest number seen is remembered (`gaptop:<device>`) and the gap is not
called closed until the chain reaches it, fetching by number, so an honest
server that lost more than 64 batches still recovers. A second, different
batch under a number already used is refused (counted as tampering). A
removed device's batches are held (signed by it, at most **two** candidates per
number, within its recorded count and the same byte budgets) until the chain
ending at the `last_hash` recorded in the roster is present, then applied in
order; anything else from it is refused. When a device is removed, its held
`gap:` rows are deleted. Test:
`far_ahead_batches_are_not_hoarded_and_a_removed_device_leaves_none`.

The founding device's exception to rule 5 covers exactly the batches the
genesis roster commits to (their number and the last one's hash, D-110),
sealed at setup. A joining device **holds** those history batches (under
`hist:`, two candidates per number, within the same byte budgets) and applies
them, in order, only when the chain walking back from the genesis roster's
`history_head` is complete; a missing link is fetched by number (at most 256
fetches per sync), and fetched batches are kept, so a long history completes
over several syncs. Nothing of a forged history batch is ever applied (test
`a_forged_history_batch_is_never_applied`). A history larger than the hold
budget plus 256 fetches per sync (about 160 MB) would not complete; no real
household is near that.

Each batch also carries its author's last eight signed roster versions
(D-106, D-112). A receiver believes a newer version only if those link to
its own verified chain, step by step, under the same rules as any roster
update. A claim not signed by an owner's device is counted as that author's
tampering and changes nothing. A verified version the server will not give
the device, or a verified fork (a different valid successor under a number
the device has), pauses its sending, with a notice naming the device that
made the claim; the person can press OK to send anyway. Each device can
cause such a pause only once; after OK, its later claims only add a notice
(D-115).

A batch that fails is skipped by every device the same way as long as the
server shows every device the same batches in the same order (an honest
server does; a server that reorders or equivocates can make devices
disagree, see "Known weaknesses"). An authentic batch this version cannot
read (from a newer app) is kept, keyed by its author's device and number
(`unread:<device>:<device_seq>`, not by the server's number, which restarts
after a server restore; test
`unreadable_batches_under_one_server_number_are_both_kept`), and retried after
an update, never dropped.
Operations then go through `Store::apply_synced_ops`, which repeats the
clock guard per operation and records them as received (never pushed back).

Retries: a batch is sealed and saved before it is sent; a retry after a
crash or dropped connection sends the same bytes; the server deduplicates by
`batch_id` and refuses a different batch reusing a `(device, device_seq)`.

### Files (blobs)

- Server name: `hex(HMAC-SHA256(blob-name key, sha256_hex)[..16])`, from
  epoch 0 so a file keeps one name. The server cannot test "is this known
  file stored here?" without the key.
- Content: `"HWB1" ‖ u32be(epoch) ‖ nonce(24) ‖ XChaCha20-Poly1305(blob key of epoch, nonce, pad(bytes, 4096), aad)`,
  `aad = transcript("housewright/v1/blob", space, name, u32be(epoch))`.
- After decrypting, the receiver checks SHA-256 of the plaintext against
  the hash in the attachment record (signed, encrypted, written once and
  bound to its author, D-104), so a file cannot be swapped by the server.
  A member can still attach a different file of their own; they cannot
  change someone else's attachment.
- Nothing is deleted or overwritten because of what a device reports
  (D-108, D-113). The server keeps one copy per uploading device; no
  device can replace another's. A receiver tries every copy against the
  hash in the signed record. A device missing the key for a file's epoch
  fetches the keys and tries again. If no copy matches, the name is marked
  and a device holding the real file adds its own copy.
- Photos' thumbnails and files up to 4 MB are fetched during sync; larger
  ones when opened.
- Files on the device stay as they were in Phase 4 (plain files in app
  storage, like the database); see D-95.

### The roster (who is in the household)

The server must not decide membership, or it could add its own key and be
sent the household key at the next rotation. The roster is a hash chain of
signed versions (`crates/crypto/src/roster.rs`):

- body (JSON, signed as sent): `v, space, version, epoch, prev (hash of the
  previous signed version), genesis (hash of version 1), devices[], removed[], made_ms`.
- each entry: device public keys and id, member id, role (owner, member,
  limited, recovery), the version it was added in, and its name sealed with
  `XChaCha20-Poly1305(labels key of the epoch it was added in, aad = transcript("housewright/v1/label", device_id))`.
- signature: `Ed25519(signer, transcript("housewright/v1/roster-sig", body))`;
  hash: `SHA-256(transcript("housewright/v1/roster-hash", body, signer, sig))`.
- rules (`verify_genesis`, `verify_next`): version 1 is signed by its owner
  device, epoch 0, exactly one recovery identity; each later version is
  version + 1, links `prev` and `genesis`, is signed by an owner or the
  recovery identity listed in the previous version; entries never change,
  except that a member's device may gain or lose the bridge mark
  (`bridge: true`, D-364, D-365: an owner's word that it is the household's
  Home Assistant bridge). A version with `bridge_marks: true` states every
  mark; one without it (an older device's) can only add a mark for a
  device no earlier version marked, so it can neither drop a mark nor
  bring back one an owner took away (`roster::bridge_marks`). A mark on any
  other role is refused;
  removals are permanent and carry `last_seq`; a removed id can never be
  re-added; any removal forces `epoch + 1`; there is always at least one
  owner device and exactly one recovery identity.
- rules added after the 2026-11-29 review (`check_devices`, `verify_genesis`,
  `verify_next`): `removed` must be **strictly sorted by device id, so no device
  appears twice**, and the new list must be exactly the previous one plus the
  devices removed in this version (D-241, CR-1; a repeated "removed" entry used
  to freeze the roster, because every later version then failed). Honest code
  always sorts before signing (`RosterBody::sort`). A **co-signature** is
  refused in version 1, and in a later version unless that version removes an
  owner device or the recovery identity, where it is still required (D-242,
  CR-4: it is part of a version's hash, so an unneeded one could be attached
  to make devices disagree). Every hash in a roster (`last_hash`, and
  `history_head` when present) must be 64 lowercase hex characters. Tests:
  `roster::tests::a_repeated_removal_is_refused`,
  `roster::tests::honest_removals_still_verify`,
  `roster::tests::an_unneeded_cosignature_is_refused`,
  `roster::tests::roster_hashes_are_strict_lowercase_hex`.

Every client verifies the whole chain when it loads its state and every new
version when it arrives; the server verifies too, but nobody relies on it.
Trust anchors: a paired device requires that the version adding it was
signed by the device whose key arrived in the sealed pairing offer, and that
the chain's genesis hash equals the one in the offer; a restoring device
requires the genesis hash in the anchor sealed with the recovery key.

### Key rotation (removing a device, replacing the recovery key)

An owner device syncs first (to learn the removed device's last batch
number), makes `K_{e+1}`, writes a roster version with the device moved to
`removed` and `epoch = e + 1`, wraps the extended chain to every remaining
device and the recovery identity, and posts it; the server applies it in one
transaction (revokes the device, stores the envelopes). Old epochs stay
readable to everyone who remains because the chain is wrapped whole.

Replacing the recovery key is the same with the old recovery identity
removed and a new one added, plus a new anchor.

### Signed requests

Every request from a device carries `hw-device`, `hw-time` (ms),
`hw-nonce` (16 random bytes) and
`hw-sig = Ed25519(device, transcript("housewright/v1/request", METHOD, path-and-query, u64be(time), nonce, SHA-256(body)))`.
The server refuses requests more than 5 minutes from its clock (answering
with its time, so an honest client can correct its request times), and
remembers each `(device, nonce)` for ten minutes in SQLite (so a restart
does not reopen the window). Chosen over challenge-response sessions
(D-90): nothing secret is issued, nothing can leak from logs or proxies, and
each request is bound to its exact body. The path signed is relative to the
server's base path, so a reverse proxy may strip a prefix.

Unauthenticated endpoints (reading, answering and aborting an invitation,
`/v1/health`) and creating a household are rate limited per client address
(token buckets in memory). After the 2026-11-29 review (D-254, SV-4) junk can
no longer spend the real budget: an invitation is looked up first. An unknown
or expired one spends `pair-bad` (30 then 10 a minute per address, 300 then 100
in all); a real one spends the address's `pair` bucket (30 a minute) and the
invitation's own `pair-per-invitation` (120 a minute), with **no** server-wide
ceiling. `join` and `confirm` read their body (at most 64 KB) only after
that. A recovery lookup's signature is checked first; only a failure spends
`recovery-bad` (10 then 5 a minute per address, 100 then 50 in all); a valid
one spends the address's `recovery` bucket (10 a minute). Creating a household
on a server with a registration token compares the token first and only a
wrong one spends `create` (5 an hour per address); with open registration
every attempt still does, per address and in all (there is no secret to tell
a real attempt from junk). Looking up an invitation no longer deletes expired
ones (the minute timer does), so no request from anyone writes to the
database. Not changed: the limiter keeps at most 10,000 keys (older half
dropped), so an attacker cycling more than 5,000 /64 networks can reset its
own per-address buckets; the "-bad" buckets still bound junk.
Tests: `sv4_junk_cannot_block_pairing_or_recovery`,
`sv2_made_up_claims_store_nothing`, and the unit tests
`ipv6_counts_per_64_and_memory_is_bounded`, `peeking_spends_nothing`.

*The client address* is the connection's address, unless the server is run with
`--behind-proxy` **and** the connection comes from this machine or from a
`--trusted-proxy` range (`HW_TRUSTED_PROXY`, D-255, SV-5); only then the last
entry of the last `X-Forwarded-For` line is believed, and only if it parses as
an address. IPv4-mapped IPv6 counts as IPv4. Test:
`client_address_is_believed_only_from_a_trusted_proxy`.

*Time, slots and the check before the body* (D-253, SV-3, SV-1). The server
reads request headers for at most 15 seconds, and a connection that sends
nothing for 15 seconds is closed. A request body that stalls for 30 seconds
(a timer that restarts with each piece, so a slow but moving upload is never
cut) ends the request; a whole request is cut after 5 minutes (1 hour on the
file route), answered `408`. These cover receiving the request and running the
handler, not streaming a download back. At most 64 requests with a body run at
once (8 file uploads); beyond that the answer is `503 busy` with
`Retry-After: 5` at once, and nothing queues in memory. A request with no body
needs no slot, so health checks, pulls and the link page answer however busy
uploads are. Before any body of `/v1/s/{space}/...` is read, the server checks
the signature headers are present and well formed, `hw-time` is in the window,
and the device exists and belongs to the household in the path (the same
answers as the full check: `401 unauthorized`, `401 clock_skew`, `401
unknown_device`, `403`). A removed device is let through to the full check, so
only a valid signature learns "revoked". Hosting's household routes use the
same pre-check (HO-8). The full check (signature over the body,
nonce, revocation) still runs in the handler. The database lock is no longer
held while a body is hashed, a signature verified or a file written. Every
handler that touched the database on an async worker runs in `spawn_blocking`.
Tests (`crates/sync/tests/server_hardening_net.rs`, real sockets):
`sv3_stalled_connections_are_closed_and_real_requests_still_answer`,
`sv3_an_unknown_device_is_refused_before_its_body_is_read`,
`sv3_uploads_beyond_the_limit_are_told_busy`,
`sv1_health_and_the_link_page_answer_while_the_server_is_busy`. Flags
`--max-bodies` (64) and `--max-uploads` (8); `LimitNOFILE=65536` in the
service file. Not covered by these timeouts: a client that stops reading a
file download holds one connection and file handle until the operating
system gives up (bounded by the open-file limit, and in hosting by the
per-address connection cap).

*Every answer* carries `X-Content-Type-Options: nosniff`, and
`X-Frame-Options: DENY` and `Content-Security-Policy: default-src 'none';
frame-ancestors 'none'; sandbox` unless the answer sets its own (the link page
and hosting's pages do). Test: `sv6_every_answer_carries_nosniff`.

*CORS* allows any origin for every route but one: there are no cookies or
ambient credentials to protect. The exception (D-257, SV-7): with open
registration (no token, not hosted) a preflight for `POST /v1/spaces` from an
origin not named in `--app-origin` gets no `Access-Control-Allow-Origin`, so a
web page someone on the home network visits cannot add households. Test:
`sv7_open_registration_refuses_other_origins`.

*No redirects* (D-246, SY-6, SH-3). The client's transport is built with
`max_redirects(0)` (in `with_timeout`, used by the app and by the Home
Assistant bridge); a 3xx is the error `redirect`, and before connecting the
transport refuses any URL that is not `https://` or plain `http://` to this
device (debug builds: private addresses too). Tests:
`redirects_are_not_followed` (the second listener gets no connection), and the
unit test `the_transport_connects_only_over_https_or_to_this_device`. The web
build's browser follows redirects itself and the page cannot stop it; the
browser does not forward custom headers across origins without CORS and blocks
mixed content, but this is noted, not changed. The public recall download
(`get_public`) follows no redirect either.

### Pairing (D-94)

1. The owner device makes a code: 40-bit invitation id + 80-bit secret,
   24 Base32 characters; and a random `r` (32 bytes). It posts the offer
   `{space, its public keys, role, member id, genesis hash, roster version,
   commit = SHA-256(transcript("housewright/v1/pair-commit", r)), household
   name, expiry}` sealed with
   `k = HKDF-SHA256(ikm = secret, salt = invitation id, info = "housewright/v1/pairing")`,
   XChaCha20-Poly1305, `aad = transcript("housewright/v1/pair-offer", invitation id)`.
2. The new device opens the offer (a wrong code fails to decrypt), makes its
   keys and posts its public keys and name sealed the same way (`pair-request`).
   The server accepts one answer per invitation.
3. The owner device opens the answer and posts `r` sealed (`pair-reveal`).
4. The new device checks `r` against the commitment. Both show
   `safety number = SHA-256(transcript("housewright/v1/safety-number", invitation id, r, owner keys, new keys))`
   reduced to six digits.
5. The person confirms on both. The owner device posts a roster version
   adding the device (signed) and an envelope; the new device verifies as
   described and syncs.

The server never sees the secret, so it cannot read or alter the exchange.
If the code leaks (say, a photographed QR), a middleman must fix its own
keys toward the owner device before `r` is revealed, so it cannot search
for keys giving matching numbers; the chance the numbers match by luck is
one in a million. The test `a_middleman_with_the_code_is_caught_by_the_safety_number`
plays this attack against the real server code.

### The recovery key (D-91)

160 random bits as 32 Base32 characters plus a 20-bit checksum, nine groups
of four. Never stored after it is shown. From it, `DeviceSecret::derive`
(HKDF-SHA256, salt `housewright/v1/derived-device`) gives the **recovery
identity**, a roster entry with role `recovery` that receives envelopes and
may sign roster versions; and an **anchor key**
(`HKDF(R, "housewright/v1/recovery", "anchor")`) that seals the genesis
hash, stored on the server. Restoring: derive, look up the household
(`GET /v1/recovery`, signed by the recovery identity), open the anchor,
verify the chain from that genesis, open the newest envelope, add a fresh
owner device signed by the recovery identity, sync.

160 bits is beyond offline search, so no password stretching is needed.

### The clock guard (D-93)

Phase 1 left remote clocks unchecked: one device with a clock years ahead
would push every device's hybrid logical clock into the future. Now the
reference is the **server's** receive time, the same for every receiver:
`apply_synced_ops(ops, received_ms)` refuses an operation whose wall time is
more than 5 minutes past it; batches also carry `max_wall_ms`, which the
server checks on push (`clock_ahead`, so the sending device can tell the
person) and receivers check again. The receiver's own clock is deliberately
not the reference: two receivers with different clocks would then accept
different operations and stop converging. A device's own clock error is
measured from the server's `hw-server-time` header and shown as a plain
warning when it is over five minutes.

### Keys at rest on the device (D-95)

**Keys at rest on the device (D-95, review SH-1; D-304 to D-309).** The
device secret, the key chain and the hosting sign-in are stored in the app's
database (`sync_state`) sealed with XChaCha20-Poly1305 under a *device-local
key*: `"hwdk1:" || base64(nonce(24) || ciphertext || tag)`, with associated
data `transcript("housewright/sync-state/device-key/v1", [key name])`, so a
sealed value cannot be moved to another key name. The device-local key is 32
random bytes that never leave the device and are never in a backup:

- **Android**: wrapped by a non-exportable AES-256-GCM key in AndroidKeyStore
  (StrongBox when the phone has it, otherwise the normal Keystore; no user
  authentication, because "Done" on a reminder must work while the phone is
  locked), the wrapped bytes in `noBackupFilesDir`. The plugin's Kotlin
  unwraps it at start and hands it to the core through the JNI bridge.
- **iOS**: a Keychain generic-password item with
  `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` (never synced to iCloud
  Keychain, never restored onto another phone). The plugin's Swift hands it
  to the core through the C bridge. The app's data folder is set to "complete
  until first user authentication" in code (not "complete", which would stop
  background work while the phone is locked).
- **Desktop**: a 0600 file `housewright.key` beside the database. This is not
  a backup defence (a desktop backup copies both); it keeps one code path.
- **Web build, Home Assistant bridge, CLI**: no device-local key; the values
  are stored base64-encoded as before, protected only by the platform's
  private storage. In a browser a key the page can use is a key any script in
  the page's origin can use, so wrapping gives little. The bridge and CLI
  would keep the key file in the same folder and the same backups as the
  database, so it would protect nothing and only add a way to lose the
  pairing.

The core never decides from the platform's silence. Three cases:

1. **The right key**: sealed values open; sync works as before.
2. **No key right now** (an Android Keystore failure; an iPhone woken in the
   background before its first unlock; the bridge or CLI opening an app's
   database): sealed values are left exactly as they are, sync does not run,
   and the Sync screen says "Sync is paused on this device until it can open
   its own secure key storage". When the key arrives (the next reminder, the
   next return to the app), sync carries on.
3. **A key that does not open them** (the database came from a backup or
   another phone): the household's data stays and works offline; the sealed
   values and the sync settings are removed (as "stop syncing" does, with
   `secure_delete` and the write-ahead log emptied), so the copy keeps no
   identity; the app says once, in plain words, that this phone's copy came
   from a backup or another phone and must be added as a new device.

A platform makes a new key only when it knows it has none (Android: no wrapped
file, or a wrapped file whose Keystore key does not exist; iOS: the Keychain
answers "item not found"). Every other failure is "not now", and a "not now"
never replaces a key already given in the same process. On Android a launch
before the first unlock is "not now" (`isUserUnlocked` is checked first). The
shell opens the core with "not now" on phones and the platform hands the key
through a native-only command, so a script in the web view cannot hand in a
wrong key and make the core drop the identity.

Values written by earlier builds in plain form are sealed the first time the
app opens with a device-local key, in one transaction with `secure_delete`
on, and the write-ahead log is then checkpointed and truncated, so the plain
bytes are gone from the file and its log.

**What someone with a phone backup can and cannot do.** The backup (Google,
iCloud, `adb backup`, a Finder backup, a phone-to-phone transfer) still holds
the household's data (Q-57, unchanged), so whoever has it can read everything
on the phone when it was made. They cannot act as the phone (the device
secret is sealed under a key that stayed in the phone's Keystore or
Keychain), read anything synced after the backup (the key chain is sealed the
same way), or use or cancel the hosting account (the session is sealed too).
Android's backup rules (`data_extraction_rules.xml` for API 31 and up,
`backup_rules.xml` for API 23 to 30) leave out `no_backup/`, `app_webview/`,
`cache/`, `code_cache/` and the launch-token preferences; the database and
`files/blobs/` stay in. On iOS an encrypted backup restored onto the same
phone may bring the Keychain item back, and then the phone keeps its own
identity, which is correct. Tests: `crates/sync/tests/device_keys.rs` (7) and
`crates/api/tests/device_keys.rs` (4); with sealing switched off 5 of the 7
sync tests fail.

Secrets are wiped from memory (`zeroize`) when dropped; JSON and HTTP
buffers holding plaintext operations are not all wiped. After the 2026-11-29
review (CR-7): rotating a key chain allocates its final size once (so the old
buffer is not freed unwiped), HKDF's pseudorandom key and the hash state that
holds it are wiped (the `zeroize` features of `sha2` and `hmac` are on, which
applies to every user of `sha2` in the workspace), and household key equality is
constant time. Left as it is: inside `hkdf::expand` short-lived stack copies of
an output block are not wiped (for the single 32-byte block that copy is the
output key already returned in a `Zeroizing`; wiping it would mean writing our
own HKDF, which this crate avoids). Tests:
`keys::tests::rotating_does_not_reallocate`,
`primitives::tests::hkdf_state_wipes_itself` (a compile-time test).

### What the tests prove (`crates/sync/tests`, `crates/api/tests/sync.rs`, `app/tests/sync.spec.ts`)

- three devices converge under random interleavings of edits, deletes,
  syncs, offline periods, dropped connections and server restarts (property
  test, `convergence.rs`);
- after seeding distinctive titles, a sensitive code, a photo and device
  names, no byte of the server's SQLite file, WAL or blob folder contains
  them (`server_holds_no_plaintext`, and again in the browser test);
- a flipped ciphertext bit, a forged signature and a batch copied from
  another household are refused by receivers; the server refuses tampered
  batches and replayed or stale requests;
- a removed device is refused by the server and cannot open new-epoch
  batches with the keys it kept;
- the recovery key restores everything (data and files) on a fresh device,
  a typo is caught, a replaced key stops working;
- the clock guard on push, on receive, and against a server lying about
  receive times;
- pairing with a wrong code, with "they don't match" on either side, and
  with a middleman who has the code;
- a member device writing in the owner's name is refused.
- after the 2026-11-29 review (each new test was run once with its fix
  switched off and failed, except where its note says otherwise): a repeated
  removal is refused and honest removals still verify; a respelled hex field
  fails verification; a long dash in a typed key does not crash
  (`recovery::tests::non_ascii_input_is_refused_or_read_as_a_dash`); a lying
  server's made-up reminder address gets no reminder and cannot turn titles on
  (`reminder_consent_is_kept_on_the_device_not_the_server`, `crates/api/tests/hosting.rs`);
  one bad file hash does not stop file sync
  (`one_bad_file_hash_does_not_stop_file_sync`); "Stop syncing" keeps the
  tenant page floor (`stop_syncing_keeps_the_page_floor_and_the_hosted_flag`,
  which was not re-run with its fix off; it fails by construction); a device
  adopts the household its invitation names, and one restored from a new
  recovery key too (`a_new_device_adopts_the_household_its_invitation_names`);
  the whole sync crate's tests and the api's sync and hosting tests were run
  on the sync-client branch, not the whole workspace.
- after the third verification pass (also `verify2.rs`): a stolen owner
  phone's repeated fork claims pause sending at most once (Q1); growing
  one's own file copy past the quota is refused (Q2); `restore` cannot
  skip the removal race check (`restore_flag_does_not_reopen_the_removal_race`).
- after the second verification pass (`crates/sync/tests/verify2.rs`): a
  stolen owner phone's bogus newer claim freezes nobody, and a real but
  unpublished one pauses sending until OK (P1); a member cannot replace a
  file, and the original copy still opens (P2); a server restored from
  before a removal converges and revokes the removed device again (P3);
  forks filling a removed device's slots cannot block its real batches
  (L-a). Each protection was switched off to confirm its test fails.
- after the verification pass (`crates/sync/tests/verify.rs`): a member's
  made-up roster claims freeze nobody (N1) and a real hidden version clears
  when it arrives; one lost batch is sent again and the gap filled (N2); a
  server restored from an old backup recovers, and a new device can still
  join (N2); a device with old keys never loses a good file, and a member
  marking a good file bad loses nothing (N3); one address cannot use up
  everyone's pairing allowance (N4, server unit test); unsigned batches for
  a removed device are not kept (N5); the founder cannot backdate changes
  in another member's name (N6); a constant "numbers match" is refused
  (L6). Each protection was switched off in turn to confirm its test fails.
- after the review (`crates/sync/tests/review.rs`): a removed device with a
  colluding server injecting forged batches, including to a device that
  joins later and is shown the forgeries first (H1); an owner's device
  writing in a member's name (H1); 14 MB of big batches through a phone
  that cannot read answers over 2 MB, a change too big to send, a stored
  batch too big to fetch, a batch over the server's cap (H2); a forged
  "done by" and a backdated rewrite of someone's record (M2); a stolen
  owner's phone trying to remove the owner's devices or replace the key,
  and notices on other devices (M3); a roster version hidden by the server
  stopping sealing (M1); the household quota (M4); a squatted file healing
  (L2); an unreadable batch kept (L3); a batch re-sealed after a removal
  (L4); the owner unable to finish pairing first (L6); "stop syncing"
  leaving no key in the database file or its log (L7). Each of the H1, H2,
  M1 and M2 protections was switched off in turn to confirm its test then
  fails.

### Size limits (D-100, D-245, D-247, D-252)

The server refuses a batch over 1 MiB of ciphertext; clients keep batches
under 512 KiB and keep a single change too large to send on the device
(said plainly). Pull pages stop at 8 MB; a client that cannot read a page
asks for fewer batches, down to one; a stored batch over the limit is
skipped and counted, never fetched forever. Each household has a storage
quota (2 GB by default) and, by default, a registration token is needed to
create a household (D-105). Bodies are limited to 4 MB (26 MB for files). **A
push carries at most 64 batches** (`413 too_many_batches`; the client sends
one per push). A household's storage total is a running figure kept by
database triggers on `batches` and `blob_copies` (table `space_usage`), counted
in bytes (`octet_length`), created and filled once, in one transaction, on the
first start after the change. Nobody should compute usage by summing the data
again. Test: `sv1_the_running_total_survives_every_path_and_the_upgrade`
(drops the table and triggers, restarts, compares with a full count);
`sv1_a_push_into_a_full_household_does_not_scan_it_per_batch` (64 batches into
a 150 MB household took 25.5 s before the change and under the test's 5 s
bound after) and `sv1_a_push_is_capped`.

**What a client accepts in an answer** (`Transport::send_limited`,
`housewright_sync::limits::for_request`; test
`each_answer_has_a_size_limit_fitting_it`, and
`an_oversized_small_answer_is_refused`): small JSON answers (health, chain
head, file lists, plans, extras, devices, acknowledgements, account requests)
1 MiB; a pull page, one batch by number, roster lists, keys, invitations and
recovery 9 MiB (pages stop at 8 MiB); one file 26 MiB plus 8 KiB; one tenant
page file or one recall feed page 4 MiB; a public download or a request with
no stated limit 32 MiB. A larger answer is an error shown as "can't reach the
server". The web worker's synchronous request cannot be stopped part way; its
default checks the size after the answer has arrived, before it is handed to
the core.

**Every loop the server can drive ends** (D-245, SY-1; the numbers are in the
decision): pull pages, restores, missing numbers, file copies, chain
fetches, gap fetches and roster or key fetches have counts, a page that says
"more" with no batches is an error, batch numbers must rise strictly, and a
sync stops at the next clean point after 5 minutes and sends no request after
10, reporting `unfinished` rather than an error. The app runs a sync as a loop
of `sync_step` calls of at most 4 requests each, between which the core's lock
is free; "Stop syncing" and every other command run between steps, and stopping
ends the loop quietly (`app/src/lib/sync.ts`). Finishing a join or a restore
still runs one whole first sync inside one command. A chain head that is not
below this device's next number is refused, and chain arithmetic saturates
(SY-10). Tests: `a_server_that_always_has_more_cannot_keep_a_sync_going`,
`numbers_that_keep_going_back_are_not_a_restore`,
`a_server_that_keeps_losing_this_devices_batches_cannot_loop_the_push`
(each fails without its bound: the test transport stops after 5000
requests), `a_long_first_sync_stops_cleanly_and_carries_on`,
`sync_in_short_steps_gets_everything`, `sync_in_steps_through_the_api`,
`a_chain_head_beyond_this_devices_numbers_is_refused`, and in the interface
`app/src/lib/sync.test.ts` (five tests, among them `"Stop syncing" between
steps ends the sync quietly` and `a server that always has more cannot keep one
sync going`). Not tested: a second thread taking the lock while the transport
blocks (that is the shell's lock).

**Background sync is held to its time** (D-316, review B1). Android's hourly
background sync passes each `sync_step` `{"background": true,
"allowance_ms": n}` (n is 1 to 10 seconds; the phone gives at most 5, out of
25 in all). In such a step every request, file downloads included, is given
only what is left of the allowance (the native transport sets it per request;
a server that does not answer in time is "can't reach the server"), no
request starts with under half a second left, at most 8 requests are made,
and the work after a sync (the tenant-report inbox, hosting) does not run:
it waits for the app to be open. A step cut short leaves nothing half done
(batches are saved before they are sent, the cursor per page). Tests in
`crates/sync/tests/background_sync.rs` (among them
`every_request_of_a_background_step_carries_its_allowance`,
`a_very_slow_server_cannot_stretch_a_background_step`,
`a_server_that_never_answers_stops_a_background_step_and_sync_carries_on`,
`background_and_ordinary_steps_alternating_end_like_one_caller`,
`the_native_transport_gives_up_after_the_allowance`) and
`crates/api/tests/background_sync.rs`
`a_background_step_leaves_the_work_after_sync_for_the_open_app`.

**Words and numbers shown to the person.** A server error is shown through a
fixed sentence per code, never the server's own message; the code is kept only
if it is 1 to 32 of `a-z` and `_`. Device names from the roster and a joiner's
name are shown as one clean line of at most 64 characters, and the inviting
device seals the cleaned name (D-249, SY-7). Tests:
`a_servers_own_words_are_never_shown`, `device_names_are_shown_short_and_plain`.
Refusals a person can act on carry their own error codes, so the fixed words
can say what to do: `registration_token` (403, creating a household without
the server's token), `signup_code` (403, a hosted claim that is used, expired
or made up), `households_full` (403, `--max-households` reached),
`too_many_links` (409, the household's link limit); and `busy`,
`server_full`, `too_many_batches`, `trials_paused` and `json_only` have
sentences of their own. HTTP statuses are unchanged and the server's message
is still never shown. Tests: `codes_a_person_can_act_on_have_their_own_words`,
`every_server_code_has_words`; the browser test for turning on sync without
the token (`app/tests/sync.spec.ts`).

### The Home Assistant bridge (D-117, D-122, D-124)

`crates/bridge` is an ordinary sync client with role Member: it pairs with
the same code and safety number (the integration's setup shows the number;
`housewright-bridge join` prints it), keeps its device secret and key
chain in its own `bridge.db` (folder mode 0700) exactly as the app does
(D-95: not wrapped), and is subject to every check other devices apply.
It refuses an owner's "another device of mine" invitation, so Home
Assistant never gets owner powers by mistake. Completions it writes are
its own records (`by` = the bridge, D-104); `done_by` names the person
and is shown as "via Home Assistant".

The local API listens on 127.0.0.1:8788 unless told otherwise (in the
add-on, on the add-on network only; the port is not published). Every
route except `/api/v1/health` needs `Authorization: Bearer <token>`; the
token is 30 random bytes (240 bits, 48 Base32 letters; tokens made earlier
as 32 bytes keep working) in `api-token` or `HW_BRIDGE_TOKEN`, and both sides are hashed with SHA-256 before a
constant-time comparison, so neither length nor content leaks through
timing. No CORS headers are sent. Bodies are limited to 256 KB and inputs
with unknown fields are refused. Answers are built field by field
(`crates/bridge/src/dto.rs`): no serial numbers, custom fields, notes,
costs, contacts, facts, locations or attachments ever, and items marked
sensitive (with their tasks) are left out entirely and cannot be found by
name, **including through device matching and import** (D-299, BR-3: only
ordinary things are searched, so a device named like a sensitive thing is added
as a new, ordinary thing; test
`device_matching_does_not_reveal_a_sensitive_thing`). Errors only repeat what
was asked, and a failed request logs what happened and answers "Something went
wrong inside the bridge. Its log has the details." (test
`http::tests::a_panic_message_never_reaches_the_answer`).

*Limits on what Home Assistant can write* (D-298, BR-2, BR-6; every stored
change syncs to every phone and is kept, so each is bounded): at least 5
minutes between readings on one meter; at most 100 readings or events per
meter in any 24 hours; at most 16 meters and alert counters per thing; an event
name only if a task on the thing, or on its kind of thing, follows it (else
`400`, no meter made); at most 300 changes per clock hour (marked done, snoozed,
readings, events, bought); at most 250 devices imported per UTC day; a
completion at most 7 days back (a future one is still refused). The hour and
day budgets are counted in fixed windows in the bridge's own local table (not
synced), so a restart does not reset them, and a fixed window allows up to
twice the budget across a boundary. A refusal is `429 too_many`, and
`status.warnings` shows "Some changes from Home Assistant were refused (time):
message" for 24 hours (the 5-minute floor answers `429` without a warning).
Tests (`crates/bridge/tests/api.rs`):
`readings_have_a_floor_and_a_daily_cap`, `events_must_be_ones_a_task_follows`,
`an_event_its_kind_follows_counts_even_without_the_task`,
`meters_per_thing_are_capped`, `an_hourly_budget_for_all_changes`,
`budgets_survive_a_restart`, `a_daily_budget_for_imported_devices`,
`completion_time_is_at_most_a_week_back`.

*The bridge's own server* (D-299, BR-4, BR-7): it serves HTTP/1.1 itself (with
`hyper`, already in the dependency tree) and allows at most 64 connections at
once; a connection whose request head takes more than 30 seconds, or that sits
idle that long, is closed (Home Assistant's client closes idle connections
after 15 seconds, so it never meets this). The data folder is created mode
0700 and the token file mode 0600 from the first moment (`create_new`); an
existing readable token file gets a warning and is tightened; `serve --token`
warns that the value shows in the process list. Tests:
`slow_or_many_connections_cannot_starve_the_bridge`,
`data_folder_and_token_are_private_from_the_start`.

*What the add-on does* (D-297, D-299, BR-1, BR-5). `run.sh` no longer prints
either token. It writes the bridge token and the registration token, mode 0600,
into a folder `housewright/` (mode 0700) inside Home Assistant's own
configuration folder, and the log says where they are. The registration token
is made by `run.sh` (15 random bytes, Base32 in groups of four), kept in the
add-on's data folder (an existing one is reused, so households already set up
keep their token) and handed to the server alone in `HW_REGISTRATION_TOKEN`,
not exported to the bridge. For this `config.yaml` maps
`homeassistant_config:rw`, so the add-on can write to Home Assistant's
configuration folder. That is a wider grant than before (it already holds the
household's keys), and the files are readable by anything that can read that
folder (File editor, Samba, SSH add-ons, backups), which can already read
`secrets.yaml`; what no longer happens is the tokens ending up in a log shown
to every administrator and pasted into bug reports. The integration's setup
reads the bridge token from there when the box is left empty (`token_needed`
if the file is missing), and the registration token is read from
`housewright/registration-token` to set up sync in the app. `--behind-proxy`
is added only when the new add-on option `behind_proxy` is on (default off;
BR-5): with it off behind a proxy, the server sees every phone as the proxy, so
the household shares its limits on repeated attempts and nothing is opened up.
The diagnostics redact `warnings` and `last_error` as well as the token, the
address and every name. **Not verified (nothing was run under Supervisor):**
that Supervisor accepts `homeassistant_config:rw` next to `ssl:ro` and mounts
the folder at `/homeassistant`; that the add-on and Home Assistant Core both run
as root so a root-owned 0600 file is readable by the other; that the base image
has `base32` and `head -c`. Supervisor discovery was not used because it could
not be shown that a third-party service name is accepted. The server, run on
its own outside the add-on, still prints a registration token it makes
(Q-67). The Python changes (`config_flow.py`, `const.py`, `diagnostics.py`,
the strings, `tests/test_integration.py`, `tests/test_files.py`) were
syntax-checked, **not run**; `sh -n run.sh` and the token-writing function were
run locally. `crates/bridge/tests/api.rs`
checks the token on every route and that no sensitive value from a demo
household (with sensitive serials, a sensitive item, a code and a contact)
appears in any answer; the integration's diagnostics redact the token,
the address and every name.

What Home Assistant then holds: task titles and states, due dates,
things' names, make and model, rooms, people's names, and the token in its
config entry (Home Assistant's `.storage`, readable by anyone who controls
Home Assistant, who could read the bridge's database anyway).

Not built: TLS for the local API (it is meant for one machine or the
add-on network), per-route scopes for the token, per-address rate limiting
of requests (only the write budgets above), and rotating the token from Home
Assistant (delete `api-token` and restart).

### Reminders to other apps (D-341 to D-349)

*What leaves, and to whom.* A person can have their reminders also sent to
ntfy, Gotify, Telegram, Discord, Slack, Matrix, Pushover or a JSON webhook.
Only one device sends a channel: the household's Home Assistant bridge
(D-342). It makes outbound HTTPS requests from the machine it runs on to the
service the person chose, about once per reminder; nothing else in
Housewright contacts these services, and the sync server is not involved
beyond carrying the (encrypted) channel record. With details on, a message
holds what the phone's notification holds: a job's title, the thing, its
room (and the property when there are several), why it matters, how long it
takes. That service, and whoever else can read the channel or topic, then
has it; the setup says so (D-345). With "No details" a message is a fixed
sentence that names nothing. Jobs on things marked private and notices
about them are always sent in the fixed words (D-346). New tenant reports
and recall matches are never sent (D-344).

*Where the secrets live* (D-343). Bot tokens, webhook links, access tokens,
user keys and ntfy topics are typed on a phone and sealed there, at once,
to the sender: HPKE base mode, DHKEM(X25519, HKDF-SHA256) / HKDF-SHA256 /
ChaCha20-Poly1305 (the suite of the key envelopes), to the bridge's X25519
key from the verified roster (`crates/crypto/src/note.rs`). The sealing
device is named in the note and signs it with its Ed25519 key
(`transcript("housewright/v1/note-sig", household, recipient, sealer,
context, enc, ct)`); the HPKE `info` and `aad` also name the sealer, and the
context binds the channel's id, its person and its service. The phone stores
nothing in the clear (the serialised copy it seals is wiped; the form's own
copies are ordinary memory until freed); the synced record, every other
device, the sync server, exports and backups hold only the ciphertext,
flagged sensitive. Only the bridge opens it, each time it sends, and never
stores it opened. A bridge set up again cannot open older notes and says
so.

*Who may set up a channel* (D-343, review HIGH 1). Sync accepts any
member's change to any record's fields, so the app's rule (one's own
channels; an owner's for anyone) is only a convenience. The rule that
counts is on the sender: it opens a note only if the signature verifies
with the sealer's key from the latest signed roster (not the recovery
entry, not a removed device), and sends the channel only if that device
belongs to the channel's person or is an owner's; the note opens only for
the person and service it was sealed for. The record's `sealed`, `no_details`
and `paused` fields are outside the note; the sender takes each only if the
member who wrote its current value (`Store::field_author`, the author sync
checked against the sending device) is the channel's person or has an
owner's device in the latest roster, and otherwise fails safe: the details
are refused, "no details" is on, the channel is paused (re-review of
16f01a5), and the channel's status says which, so the person's app does
not show a channel as working when it is held back (D-363). Saving the
channel from the person's or an owner's device writes those fields again,
even unchanged, so the sender believes them. `sender_since` (when the
sender was chosen; a change starts the sender's own record afresh) is
believed only the same way, and a believed value later than the sender's
clock counts as now, so a member cannot silence a channel by moving it
into the future or reset its daily cap and retries by changing it
(D-363). This also stops a member replaying an older, validly signed
`sealed` value from the operation history. A member who reseals someone
else's channel to their own webhook, makes a channel in someone else's
name, or points their own channel at someone else gets nothing sent; the
household sees "Set up on a device that may not send this person's
reminders". When an owner removes a device, the channels it set up stop at
the bridge's next sync; the removal confirmation says so, so a routine phone
swap is not a surprise. An owner can still set one up for a person with no
device. A channel's status line is shown only if the sender's own member
wrote it (field authorship, checked by sync against the sending device), so
another member cannot make a broken channel look "working" (review LOW 7).
Only a device an owner marked as the household's Home Assistant bridge in
the signed roster (D-364) is offered or accepted as a sender, and the core
seals details to no other device. Member records cannot make a device a
sender: a member's own record (its kind, `can_send`) and the device's name
are written by that member, so before D-364 a member could make their own
phone look like the bridge, be chosen, and be sent someone's sealed token
(review of PR #51, Medium). Among marked bridges, only one that says it can
send (its own member lists the device in `can_send`, written by that
member) is offered; others are named as too old (D-363). A bridge paired
before the mark existed is marked by the next owner's device that syncs,
only when its member's kind was written by a member with an owner's device
(the owner who paired it), never when the member wrote it themselves; until
then it is not offered, though it goes on sending the channels it already
has. Channels sealed to a disguised phone before this change are not found
or undone; an owner who suspects one should look at each channel's "Sent
by" and set it up again. An owner sees which device is marked in the
device list and can say "Not our bridge" (D-365): the device is no longer
offered, nothing more is sealed to it, a bridge whose mark was taken away
sends nothing and says why on each channel, and an owner's device never
marks it again on its own. What was already sealed to it stays readable
by it, so the warning says to change those tokens at the services if it
never was the bridge. A bridge learns its mark was taken away at its next
sync, so it may still send for up to one sync interval after the owner
says so. The "This is our bridge" question names the device and its
person and says to answer yes only for a device the owner added with
Add a device → Home Assistant, since any device can carry that name.
Devices on D-364 alone read a mark as "marked in any version" and would
not see a revocation, so D-364 and D-365 ship in the same release. Tests:
`note::tests::only_the_recipient_opens_it_and_only_in_its_place`;
`crates/bridge/tests/notify.rs`
(`only_the_person_or_an_owner_can_set_up_a_channel_and_it_ends_with_their_devices`,
`a_change_the_bridge_does_not_believe_is_said_and_old_bridges_are_not_offered`,
`an_owner_takes_a_bridge_mark_away_and_it_stays_away`,
`roster::tests::an_owner_takes_a_mark_away_and_an_older_device_cannot_bring_it_back`,
`a_member_cannot_make_their_own_phone_a_sender`,
`roster::tests::an_owner_marks_the_bridge_and_an_older_device_may_drop_the_mark`,
and the export check in the first test).

*Never logged.* A request's debug form shows only the service; settings'
debug form shows nothing; a failure is one of a few fixed sentences naming
only its class, never the client's error text (which can repeat an
address), a status code or the service's answer; the bridge's log says how
many messages did not go and the kind of any error. Telegram's API carries
the bot token in the request's path (`/bot<token>/sendMessage`); it is
never logged, but a proxy between the bridge and Telegram that logs paths
would see it (as it would for any Telegram bot). Gotify's token goes in the
`X-Gotify-Key` header, not `?token=`, so a Gotify server's access log does
not keep it. Message ids sent out are an HMAC of the internal key with a
per-channel sealed secret, so a "No details" receiver cannot link messages
about the same job (review LOW 4).

*Outbound requests* (D-347). https only; plain http only for self-hosted
ntfy, Gotify, Matrix and webhooks on a private address (not link-local) or
a home-network name, with a warning. No request goes through an
environment proxy (the HTTP client, ureq 3, takes `HTTP_PROXY`/`HTTPS_PROXY`
by default; it is switched off for every request, https too, because
through a proxy the proxy looks the name up and the address check below
would see only the proxy's address; D-363, review of PR #51). A bridge on a
network that only reaches the internet through a proxy cannot send. The check is made when the
details are saved, when each request is built, and again just before it is
sent. Then the name is looked up once and every address it gives is
checked before connecting (D-363): for plain http each must be private (a
home-network name at a public address is refused; carrier-grade NAT,
100.64/10, is not private), and by any scheme none may be link-local,
"this network" (0/8), unspecified, multicast, reserved (240/4) or
broadcast, also when carried inside an IPv6 address (IPv4-mapped,
IPv4-compatible, NAT64 64:ff9b::/96, 6to4 2002::/16), whether looked up or
typed.
The client connects to exactly the checked addresses (ureq's resolver
hook; it does not look the name up again, so a second DNS answer cannot
point it elsewhere), and TLS and `Host` still use the name. A public name
over https may resolve to a private address, as an https address typed as
a private one may: refusing that would stop real home setups (a domain
with a home DNS entry) and protect nothing. A channel's status counts only
if the bridge's member wrote it, so the bridge writes it again as its own
when another member wrote the same words (otherwise the app would hide a
problem it should show). Server addresses have no query. Telegram, Pushover, Discord
(`/api/webhooks/` on discord.com and its variants) and Slack
(`hooks.slack.com`) are fixed hosts. Ten seconds per request in all, no
redirects followed (a 3xx is a failure), at most 16 KB of an answer read,
then dropped. Retries: three tries, a minute apart, only for failures that
may pass (no answer, 429, 5xx). At most 12 messages really sent per channel
in 24 hours, and a reminder more than six hours late is dropped, so a
confused plan or a long outage cannot flood a chat; a paused or broken
channel is moved past, not saved up. Titles cannot inject markup or
mentions (plain text on Telegram, mentions off on Discord and Matrix,
escaping on Slack). Because the webhook may point at a private address, a
household member can make the bridge send a fixed-shape JSON `POST` to a
device on the bridge's network; the body is only reminder text. Only the
class of the answer comes back to the household (answered, refused, could
not take it, moved, no answer), with no status code or timing detail: a
coarse signal of what answers at an address, not its content. That signal
stays, by design: a household member can still learn whether something at
a private address on the bridge's network answers HTTP (and roughly how),
one test a minute; the address check above does not change this. Tests:
`crates/notify` (request shape for each service; a local HTTP server for
ntfy, Gotify, Matrix, the webhook and stand-ins for Telegram and Pushover;
refusals, redirects, plain http to a public or link-local address, a server
address with a query, an unreachable address whose path never appears in
the words, failure words without codes; with an injected resolver, a home
name at a public, link-local or mixed address refused after one lookup,
and a name reached at exactly its checked address with its own `Host`).

*Once, quietly, and only from one device* (D-342, D-344). Tests in
`crates/bridge/tests/notify.rs`: the phone sends nothing for a channel whose
sender is the bridge; the bridge sends nothing planned before it took the
channel on; each reminder goes once, also across a restart; at most 12 a
day, counting only what really went; quiet hours hold a reminder until they
end; "No details" and private things name nothing, and message ids name no
job; a refused token is not retried and is reported; a failure that may
pass is retried; a paused channel sends nothing, and nothing it was paused
over comes out when it is unpaused.

### Phase 9: recall downloads and private contractor fields (D-136, D-141)

**Recall checks send nothing about the household.** When someone turns on
recall checks (off by default, per device), the device asks the US
Consumer Product Safety Commission's public API for recalls announced
between two dates: `GET https://www.saferproducts.gov/RestWebServices/Recall?format=json&RecallDateStart=YYYY-MM-DD&RecallDateEnd=YYYY-MM-DD`.
That URL is built by the core (`recalls::cpsc_url`, tested to carry only
those three parameters); the browser's `fetch` sends it with
`credentials: 'omit'` and `referrerPolicy: 'no-referrer'`, and the
Playwright test intercepts every request and checks that no make, model
or serial is in it. What the CPSC (and anyone on the path, under TLS) can
still learn: that this IP address uses some recall-checking client, when,
and the date ranges (which reveal roughly when recall checks were turned
on). The User-Agent is the browser's or WebView's own; Housewright adds no
identifier. The response is parsed as data only: records without an https
recall link are dropped, every string is shown as text (Svelte escapes
it), and links open through the platform (D-145), never inside the app.
Matching against make and model runs on the device. The downloaded list is
kept in a device-only table and never exported, backed up or synced; a
"not mine" answer is an ordinary record and syncs end-to-end encrypted.
Recalls are **not** proxied through the sync server: a proxy would see the
household's address and timing at least, which D-16 allows only as a
switched-on paid extra with a disclosure.

The app's content security policy (Android, desktop) allowed fetches to
exactly one outside origin, `https://www.saferproducts.gov`, besides its
own (the library hookup adds a second; see below).

**Private contractor fields.** A contractor's rating, "would hire again"
and private notes are ordinary fields of the contractor record, so they
are end-to-end encrypted in sync like everything else and readable by
every device of the household. They are hidden from limited members'
screens (the command surface does not send them), which is a screen rule,
not cryptography (as for every limited-member rule; D-98, Q-10). The
binder drops them before building any edition, the insurance inventory
never includes contractors, and the Home Assistant bridge never reads
contractors at all (`crates/bridge/tests/api.rs` checks that a
contractor's name, phone, costs and private notes appear in no answer).
They are in a full export or backup, which is the household's own data.

**External links.** Phone numbers, email addresses, contractors' websites,
registration pages and recall notices open outside the app: on Android
through the reminders plugin's `open_link`, which accepts only `tel:`
(dialer, nothing dialled), `mailto:` and `http(s):`; stored warranty
registration links must be https with a real host.

### Phase 9b: the recall feed, household ratings, outside look-ups (D-153 to D-165)

This section supersedes the paragraph above that says recalls are not
proxied through the sync server, and the description of private
contractor fields.

**Where a device's recall list comes from, and what each party learns.**

| Path | Request | What the other side can learn |
|---|---|---|
| Device → its sync server (household syncs, D-154) | `GET /v1/recalls?since=<number>`, signed with the device's key like every sync request; no body; any other query parameter is refused by the server | that a device of this household checks recalls, how often, and how far through the feed it is (the cursor). Nothing about any thing: matching happens on the device. |
| Sync server → CPSC (on its own schedule, D-159) | `GET https://www.saferproducts.gov/RestWebServices/Recall?format=json&RecallDateStart=…&RecallDateEnd=…`, user agent "Housewright sync server (recall feed)", optional `If-None-Match` / `If-Modified-Since`, no cookies | that a server at this address downloads recalls hourly. Nothing about any household: the request is the same whoever uses the server. |
| Device → CPSC directly (no sync, no feed, or the feed stale for three days; D-160) | as before (D-141): two dates and the format, `credentials: 'omit'`, no referrer | as before: this IP address checks recalls, and when. On Android the background check uses the app's own HTTP client with no cookies. |

The server keeps only public recall notices (table `recalls`, and its
download state in `recall_state`); `crates/sync/tests/recall_feed.rs`
syncs a household with a thing whose make and model are distinctive,
asks the feed, and checks that the one request carried only the cursor,
no body and no header naming the thing, and that no file the server keeps
contains its name or model. A device with recall checks off never asks.

**What a device does not take on trust from the feed (D-158).** The page
size (2 MB at most), its version, a cursor that never goes backwards,
no repeated recall, every field's length and every list's size, the
recall number's form, and an official link that must be https on
`cpsc.gov` or `saferproducts.gov` (so a feed cannot point people at
another site); and a SHA-256 of the recalls. The checksum comes from the
server itself, so it catches damage, not a server that lies: a hostile
or broken server could hold recalls back (the device falls back to the
CPSC only when the server's own "last downloaded" date is old, which a
lying server could fake) or invent one (shown with a link to a cpsc.gov
page that does not exist). Q-29 proposes a weekly spot check against the
CPSC. The server is the household's own (or the hosted one they chose),
and it never sees the household's data either way. The recall
notification (D-161) is planned on the device from the matched data, like
any reminder.

**Household ratings and notes (D-155, D-162).** Each person's rating and
every household note are ordinary records (`contractor_rating`,
`contractor_note`), end-to-end encrypted in sync and readable by every
device of the household, like every record. Owners and members see them;
limited members' screens do not get them unless an owner switches
`limited_see_opinions` on, which is a screen rule, not cryptography (D-98,
Q-10). The binder still never prints them (its gathering does not read
these kinds; `crates/api/tests/binder.rs` saves a rating and a note
through the app's own command and looks for them in every edition), the
insurance inventory never includes contractors, and the Home Assistant
bridge never reads them (`crates/bridge/tests/api.rs` saves a rating and
a note and checks no bridge answer contains them).

**Outside look-ups (D-156).** "Google Maps", "Yelp" and "BBB" on a
contractor's page are links built on the device from the contractor's
(or company's) name and the area they work in; nothing is fetched, and
nothing comes back into the app. Opening one shows that search, and
whatever those sites learn from a normal visit (cookies, IP address), to
that site; the page says so. The household's own address is never used.
No content security policy change was needed (the links open outside the
app).

### Library hookup: library updates and manual downloads (D-148, D-151)

**Library updates send nothing about the household.** "Get appliance
library updates" is off by default; "Check now" (or, when switched on, a
check at most weekly while the app is open) makes two plain GET requests,
the same for every user:
`https://raw.githubusercontent.com/holdTheDoorHoid/housewright-library/published/latest.json`
and the bundle file it names in the same folder. No query string, no
body, `credentials: 'omit'`, no referrer (`app/src/lib/library.ts`); the
Playwright test intercepts every request and checks this, and that a make
and model typed into the app appear in none of them. What GitHub (and
anyone on the path, under TLS) can still learn: that this IP address uses
Housewright, and when it checks. The User-Agent is the browser's or
WebView's own.

A downloaded bundle is untrusted until checked (`core::appliances::bundle`
and `Library::load` in strict mode): the release note is at most 4 KB and
must name a file `library-<version>.json.gz`; the file must be at most
2 MB, unpack to at most 8 MB (the decompressor stops reading there), hold
at most 5000 files of at most 64 KB each with only the paths a library may
have, match the note's size and SHA-256, and pass every library rule:
every link https with a plain host on the brand's own domains (or a
government domain), no URLs or line breaks in text, every family's
template and task overrides real. One problem refuses the whole update and
nothing changes. It must also be newer than the version in use and be the
version and commit the note names (no silent downgrade). Everything in it
is shown as text (Svelte escapes it) and links open outside the app
(D-145). After the 2026-11-29 review the rules also include (all in
`core::appliances`, strict mode refuses the whole update on one problem):

- *Version* (D-280, TL-2). `YYYY.M.D` or `YYYY.M.D.N`, a real date in 2000 to
  9999, release number 1 to 999; at most 7 days after the device's clock and at
  most 3653 days (about ten years) after the version the app shipped with
  (`bundle::version_problem(version, shipped, now_ms)`; the core reads no
  clock, the store's clock is passed in). A kept update that fails is ignored
  at start and the shipped library used. Before this a version of
  `4294967295` would have been newer than every real release for ever. Tests:
  `bundle::tests::tl2_versions_are_real_recent_dates`, `tl2_future_or_undated_versions_are_refused`,
  `tl2_a_frozen_device_heals_by_itself`. Left: `Library::load` and
  `tools/library-sync` still accept any dotted numbers (no clock).
- *Domains* (D-279, SH-7). A brand's domains and the shared domains
  (`reference/domains.toml`) must be public names: not a single label, not an
  address (a last label of only digits), not `localhost`, and not ending in
  `.local`, `.lan`, `.home.arpa`, `.internal`, `.localhost`, `.test`,
  `.invalid` or `.example`. A bad shared domain refuses the update (strict) or
  is dropped (the shipped snapshot's lenient load). Tests:
  `check::tests::sh7_local_and_address_domains_are_refused`,
  `sh7_local_brand_domains_are_refused`.
- *Model patterns* (D-278, CO-3 = TL-3). At most 3 `*` and 40 characters, and
  the matcher remembers partial answers so its work no longer grows with the
  stars (it used to try every split; 20 stars against a 40-character model did
  not finish in two minutes). The shipped library has at most 1 star and 14
  characters. Tests: `matching::tests::co3_many_stars_match_in_milliseconds`,
  `co3_every_real_pattern_matches_as_before`, `co3_patterns_with_many_stars_are_refused`.

**Releases are signed** (D-281, D-282, TL-1; `crates/crypto/src/library.rs`,
`crates/api/src/library.rs`, `tools/library-sync`). `latest.json` carries three
more fields: `not_after` (the last day, UTC, the note may be used), `sig` and
`key`. The owner signs offline with an Ed25519 key of its own (never the tenant
page release key):

```
message = T("housewright/v1/library-release",
            u32be(library_format),
            version, commit, published, bundle, sha256,
            u64be(size),
            not_after)
```

`T` is the transcript encoding above, so no field can run into the next. Text
fields are their bytes exactly as in `latest.json`. `sig` is 64 bytes and `key`
32 bytes, both lowercase hex. The app checks it with `verify_strict` and
accepts it only when `key` is, exactly (lowercase, no case folding), one of
`TRUSTED_LIBRARY_KEYS`: at most two keys, the owner's main key and an offline
spare. `TRUSTED_LIBRARY_KEYS` and the tenant page's `TRUSTED_RELEASE_KEYS` are
different lists with different labels (a test refuses a key in both), so no
signature crosses over.

*What holds while the key list is empty* (which it is until the owner makes the
keys, Q-63): the app accepts no update and does not look for one. "Check now"
says "Library updates are not available in this version of the app yet. The
library that came with the app is in use." and sends nothing; the weekly check
does nothing; the checkbox stays and takes effect once a key ships. (The
TypeScript text `UPDATES_NOT_AVAILABLE` must equal the Rust constant; no test
ties them.)

*Order of checks* (the weekly check or "Check now"): (1) the interface reads
the status and, with no trusted key, stops. (2) It fetches `latest.json` (at
most 4 KB) and hands it to the core (`library_check`): shape, then signature
and key, then dates: `published` a real date at most 7 days after the device's
clock, `not_after` a real date from `published` to 180 days after it, today
(UTC) not after `not_after`; then the version rules; only then does the core
give the interface the file's address, otherwise nothing is downloaded. (3) The
interface downloads the file (at most 2 MB); `library_import` checks the note
again, then the file's size and SHA-256 against the note, every library rule,
that it is the version and commit the note names, the version rules and the
rule below. One problem changes nothing. (4) The file is kept exactly as
downloaded (base64 of the `.json.gz`) beside the signed note. At every start
both are checked again against the app's *current* key list (signature, key,
size and SHA-256, library rules, version and commit, version rules, the
app-release rule), but not `not_after`: a library valid when taken stays in
use. Anything wrong: the kept update is ignored and the shipped library used.
Updates kept by builds before signing (stored under the old key, with no note)
are never read.

*What only an app release may change* (D-282). For every brand the app shipped
with, an update may not add a domain (removing one is fine), change or add the
support phone number (removing is fine), add a shared domain, or add a new brand
whose name or alias (normalised) is a shipped brand's
(`Library::app_release_changes`). Such an update is refused whole. New brands
with their own names and domains, new families, new links on existing domains,
facts, steps, intervals and patterns may change.

*What an attacker can do now.* With write access to the `published` branch,
GitHub or the library's CI, but without the key: change any field of a note,
serve a different file under a real note, add an unsigned release or sign with
another key: **cannot** (each refused before the file is requested). **Can**
serve an old genuinely signed note (refused if it is not newer than the device's
library; on a device that has not updated it can hold back newer releases until
that note's `not_after`, at most 180 days after publication), serve nothing, and
learn which addresses check. With the key stolen: **can** publish misleading
facts, steps or intervals for existing families, new families with links on the
brands' real domains, and new brands with domains of their own (shown only for a
make typed as that brand's name); advice is copied into a household's tasks only
when the person chooses it (D-150), and free-text facts may contain a phone
number in prose (text may hold no URLs or line breaks, but digits are allowed).
**Cannot** point a shipped brand's links or "Save the official manual"
downloads at a new domain, change a shipped brand's phone number, add a shared
domain, make a new brand answer to a shipped name, freeze devices with a
far-future version, run code or read household data. Recovery: ship an app
release without the stolen key; devices on it ignore everything that key signed.
Free-text facts and steps from a key holder are not limited beyond the
existing rules.

*Tests.* Crypto: `the_test_key_belongs_to_the_test_seed`,
`a_signed_note_verifies_against_a_trusted_key`,
`unsigned_or_unknown_keys_are_refused`, `every_field_is_covered`,
`a_tenant_page_signature_is_never_a_library_signature`,
`the_compiled_in_list_is_well_formed`, `no_repository_seed_is_trusted`. Core:
`tl1_note_dates`, `signed_fields_round_trip_and_unsigned_notes_still_parse`,
`tl1_a_normal_update_needs_no_app_release`,
`tl1_brand_domains_phones_and_names_wait_for_an_app_release`. API
(`crates/api/tests/library.rs`): `tl1_this_test_build_trusts_only_the_test_key`,
`tl1_with_no_trusted_key_no_update_is_accepted`,
`tl1_unsigned_or_unknown_key_notes_are_refused`,
`tl1_any_field_changed_after_signing_is_refused`,
`tl1_expired_or_future_dated_notes_are_refused`,
`tl1_kept_updates_are_checked_again_at_start`,
`tl1_a_stolen_key_cannot_move_shipped_brands_links_or_phones`. Tools
(`tools/library-sync`): the `signing::tests` and `diff::tests` tests, and a
hand smoke run of `bundle`, `keygen`, `sign`, `verify` and `diff`. With the
note check and the app-release rule switched off, five of the seven API tests
failed (the other two check the build's key list and the start-up path). The
test key is public, in the repository, and trusted only in a build with the
`library-test-key` feature, which then trusts only that key and refuses to
compile without debug assertions, so release builds cannot contain it. Not run:
the two Playwright specs for this (`app/tests/library.spec.ts`), and whether the
test-key web build flags work. Not done: the library repository's publish job
must stop pushing to `published` and upload an unsigned note as an artifact,
and its checker (`libcheck`) needs the pattern, domain and app-release rules
(Q-64). The library repository's `published` branch should also be owner-only
(Q-62).

**Saving a manual downloads from the manufacturer only, and only on a
tap.** On Android and desktop, "Save the official manual to this thing"
fetches one of the thing's family's `manual-pdf` links. The core first
checks the link is one of that family's (never a URL from anywhere
else), then the native shell downloads it hop by hop: every hop and
redirect must be https on the brand's own domains (at most 5 redirects;
a redirect anywhere else is refused before it is followed), at most
25 MB, and the answer must begin `%PDF` and not be labelled as another
type. **Only public addresses** (D-290, SH-7): a link written as an IP
address is refused; the name is looked up by the downloader's own resolver and
only public addresses are kept (private, loopback, link-local, carrier-NAT,
multicast, documentation and benchmarking ranges are refused; IPv6 forms
carrying an IPv4 address are judged by it); it connects to exactly the
addresses the resolver returned, so a DNS answer that changes between check
and connect cannot get round it, and it uses no proxy (so a desktop person
behind an HTTP proxy cannot save manuals). Checked by 7 unit tests of
`guards.rs`, compiled and run in a stand-in crate because the desktop shell
cannot be built on that machine. The request is the URL, `Accept: application/pdf` and the user agent
"Housewright (saving an appliance manual)": no cookies, no account, nothing
about the home. The manufacturer learns that this IP address fetched that
manual. The PDF is stored like any file the person adds (an attachment of
kind `manual`, with its source link), so it reaches only the household's
own devices through end-to-end encrypted sync (D-14). PDFs are never
opened inside the app (the phone's viewer opens them, D-79). On the web
nothing is downloaded by the app: the manufacturer's page opens in a new
tab, and the person can add the PDF they saved.

The app's content security policy (Android, desktop) now allows fetches
to two outside origins besides its own: `https://www.saferproducts.gov`
(D-141) and `https://raw.githubusercontent.com` (library updates). Manual
downloads do not go through the WebView at all.

### Phase 12: report links and job links (D-179 to D-184)

**In plain language.** A *report link* lets a tenant tell the household
about a problem from any browser, with no app and no account. A *job link*
shows one contractor one task and lets them send notes, photos and "done".
Both open a small page on the household's own sync server. What the tenant
or contractor types is locked in *their* browser before it is sent, so the
server stores only locked boxes, exactly as it does for the household's own
data. The household can stop a link at any time; links also run out (a year
for report links, 30 days for job links, never more than 400 days). Nothing
that arrives changes the household's plan by itself: a report becomes a task
only when someone taps "Make it a task", and a contractor's "done" becomes a
completion only when someone taps "Confirm it is done" (it is then shown as
"via Rivera Plumbing's link, confirmed by Ana").

**What a leaked link exposes.** Anyone holding a report link can see what
the page shows (the name the household gave it, the room list, the
emergency numbers the household chose to share and the household's note)
and can send reports, within the link's limits. They **cannot** read what
anyone else sent, and they cannot see replies to other people's reports.
The page also shows the property's name, which is often its street
address (Phase 12 review N1).
Anyone holding a job link sees that one job: its title, the room and thing
if the household ticked "where it is", its steps if ticked, the household's
note, what the task needs (part names and sizes), its title with the
property's name ("Flush the water heater at 12 Oak Street"), and up to four
photos the household picked. Only a photo of **the task's own thing**, not
marked sensitive, can go in, and only if that thing is not marked sensitive
either (D-287, CO-10: a photo of another thing, a home fact, a completion, an
inspection, a floor plan or a contractor is refused, at creation and again at
Extend); for a thing marked sensitive the link does not name it, say where it
is, or list its parts, and its steps start unticked (D-192, D-193). A thing
whose *location note* is marked sensitive counts as sensitive for "where it
is": the place is left out, and the screen says so. Link photos must be JPEG, so
a PNG photo of the thing is left out (the screen says how many chosen photos
were left out). The task's own title is always
shown, and the steps if ticked, so a task named after something private
says so: the job-link screen warns about this and suggests renaming the
task. Nothing else about the
household is reachable from a link.
Stop a leaked link from Home, Report and job links.

**Links that last until move-out (D-328, Proposed).** A report link made
with "Works until they move out" is renewed by the household's own devices
for another year whenever it is within 60 days of its end; each renewal is
the same signed "Extend" a member can press, so the server's limits (at
most 400 days per record, the per-link quotas, the rate limits) are
unchanged and the server learns nothing new. It stops by itself, exactly as
"Stop this link" does (D-191), once a move-out inspection of its property
or unit, dated after the link was made, has come. The trade-off: a leaked
link of this kind does not run out on a timer while any household device
still runs the app; it lives until someone stops it or a move-out is
recorded. If no device runs for the last 60 days, it runs out like any
other (closed, not open). The Links screen says so when it is made.

**One contractor's jobs (D-330).** "Copy all their job links" puts each of
that contractor's open job links, one per line with the job's title, into
one message for the household to send. Nothing new reaches the server and
each link still opens only its own task. The message is plain text in
whatever the household sends it with, so a task on a thing marked private
is called "A job" there.

**Alerts for new reports (D-327).** The notification names only the
household's own words (the unit, the property, the contractor), never the
sender's text, area or name. Like any notice it is in the reminder plan,
so a household that sends reminders by e-mail with titles (D-214) sends
"New report from 2B" too.

**"Report a problem" stickers (D-352 to D-357, Proposed).** A report
sticker is a report link printed as a QR code, with a short opaque hint
after it naming one thing: `https://<server>/l/#<link>.<hint>`. Everything
after `#` stays in the browser, so the server sees neither the link nor
which sticker was scanned. The hint is 12 characters derived from the link
secret and the thing's id; it holds no name or id, and means nothing
without the link. What a sticker exposes is exactly what the link exposes,
plus the list of things the household chose for stickers on that link (by
the household's own name, with the room when it is one of the link's
areas), which anyone holding the link or any of its stickers can read in
the page's manifest. A thing marked private never gets a sticker: adding
one is refused, it is never put in a manifest, and one marked private
after printing is taken off the link at the next check (D-354). Stickers
are physical, so anyone who visits can photograph one: the per-link limits
(10 reports a day, 300 in all), the per-address rate limits and Stop apply
unchanged, and the sticker screen says so where they are printed. A
stopped link stops all its stickers; the page then says "This sticker no
longer works". What arrives is untrusted as before: the hint is checked
for shape, used only if it matches one of the link's things on the
household device, and otherwise ignored. Stickers are got ready only when
the sync server serves a genuine page release that reads them (release 3
or newer, `STICKER_PAGE_RELEASE`); an older or unknown page would open them
as an error.
Stickers get a link of their own by default (D-358): a sticker on a tenant's
own link would let anyone who sees it use up that tenant's daily reports, and
stopping it would stop the tenant's link too, so the screen warns and asks
before allowing it. On a link for one unit only that unit's own things can have
a sticker (D-359), so a unit's page never names other units' things and reports
are never filed under the wrong unit. After each finished sync a household
device compares the thing list the server actually serves with its records and
re-sends it whenever they differ (a rename, a place marked private; D-360); a
device that has not received every thing on a link yet leaves that link alone,
so a device that is behind never sends an older list, though a thing that must
leave the page (marked private) still does; these reads of the page use the
same per-link and per-address limits as a tenant's (D-189),
and a thing can be taken off a link (D-361). An incoming hint names a thing on
the report only if that thing may still have a sticker (D-362).

#### Design for a reviewer

Code: `crates/crypto/src/link.rs` (Rust), `crates/server/page/link-crypto.js`
(the page's copy, Web Crypto only), `crates/server/src/links.rs` (server),
`crates/sync/src/links.rs` (signed requests), `crates/api/src/landlord.rs`
(household side), `crates/core/src/landlord.rs` (records, plaintext formats,
checks). The two implementations are tied together by fixed vectors made by
Rust (`crates/crypto/tests/link_vectors.rs` writes
`crates/crypto/tests/fixtures/link-vectors.json`, which
`app/src/lib/link-crypto.test.ts` opens in Node's Web Crypto, and which
Rust re-opens on every run) and by the Playwright test
`app/tests/landlord.spec.ts` (a real browser seals, Rust opens).

**Why these primitives.** The page must run in any browser without the
app, so it uses only what Web Crypto has everywhere: SHA-256, HMAC-SHA256,
HKDF-SHA256, ECDH on P-256 and AES-256-GCM. No JavaScript cryptography
library is loaded and nothing is implemented by hand. On the Rust side the
same operations come from `p256` 0.14 (`ecdh`) and `aes-gcm` 0.11
(RustCrypto). The composition below is ours (like the batch format); it is
an ECIES-style construction, not RFC 9180 HPKE, because Web Crypto has no
HPKE. Rust's household side and the sync batches keep using HPKE and
XChaCha20-Poly1305 as before.

`T(label, parts…)` is the transcript encoding above. Byte strings are
base64url without padding in JSON; ids are 32 lowercase hex characters (16
bytes).

```
S            = 32 random bytes (the link secret)
(sk, vk)     = an ECDSA P-256 key pair per link, made on the household
               device; vk is the 65-byte uncompressed point (Web Crypto
               "raw"); sk never leaves the household's encrypted data
fp           = SHA-256(T("housewright/v1/link/manifest-key", vk))[0..16]
The link is    https://<server>/l/#<base64url(S ‖ fp)>      (64 characters)
A sticker is   https://<server>/l/#<base64url(S ‖ fp)>.<hint>     (D-352)
hint(thing)  = base64url(HMAC-SHA256(k("housewright/v1/link/thing-hint"),
               T("housewright/v1/link/thing", thing_id))[0..9])  (12 characters;
               computed only by household devices; the page looks it up in
               the manifest's `things: [{h, name, area}]`)

link_id      = SHA-256(T("housewright/v1/link/id", S))[0..16]
k(label)     = HKDF-SHA256(ikm = S, salt = link_id, info = label), 32 bytes
server_token = k("housewright/v1/link/server-token")
content_key  = k("housewright/v1/link/content")
auth_key     = k("housewright/v1/link/auth")

version      = u64, grows with every manifest the household sends for
               the link (at creation: the time in ms; then
               max(previous + 1, time in ms))
sig          = ECDSA-P256-SHA256(sk, T("housewright/v1/link/manifest-sig",
               link_id, u64be(version), JSON)), as raw r ‖ s (64 bytes,
               not DER), s <= n/2 (RFC 6979 nonce, then low-s normalised)
inner        = vk(65) ‖ u64be(version) ‖ sig(64) ‖ JSON
manifest wire= "HWM2" ‖ n(12) ‖ AES-256-GCM(content_key, n, inner,
               aad = T("housewright/v2/link/manifest", link_id))

(d, pk)      = a P-256 key pair per link (for ECDH, separate from the
               signing key because Web Crypto does not let one P-256 key
               do both), made on the household device; pk (65-byte
               uncompressed point) travels inside the manifest JSON;
               d never leaves the household's encrypted data.

submission (in the sender's browser):
  report_id    = 16 random bytes
  R            = 32 random bytes (the sender's reply secret, kept in the
                 browser's localStorage under the link id)
  e            = a fresh P-256 key pair; z = ECDH(e, pk) (the x coordinate)
  k_sub        = HKDF-SHA256(ikm = z, salt = link_id,
                 info = T("housewright/v1/link/submit", report_id, e_pub, pk))
  ct           = AES-256-GCM(k_sub, n(12), pad(JSON, 4096),
                 aad = T("housewright/v1/link/submission", link_id, report_id, e_pub))
  tag          = HMAC-SHA256(auth_key, T("housewright/v1/link/submission-tag",
                 link_id, report_id, e_pub, n, ct))
  wire         = "HWS1" ‖ e_pub(65) ‖ n(12) ‖ tag(32) ‖ ct
  JSON         = {v: 1, kind, area, urgency, text, name, contact,
                  contact_pref, photos: [base64 JPEG], done, reply: base64url(R),
                  thing?: hint (only from a sticker, D-352)}

replies (household to sender):
  rk(label)    = HKDF-SHA256(ikm = R, salt = link_id ‖ report_id, info = label)
  report_token = rk("housewright/v1/link/report-token")
  reply_key    = rk("housewright/v1/link/reply")
  reply wire   = "HWR1" ‖ n(12) ‖ AES-256-GCM(reply_key, n, JSON,
                 aad = T("housewright/v1/link/reply", link_id, report_id, reply_id))
  JSON         = {v: 1, at_ms, status, status_label, text}
```

`pad` is the length-prefixed zero padding used for batches. Every AES-GCM
key encrypts at most a handful of messages with random 96-bit nonces
(`k_sub` exactly one; `content_key` once per manifest update; `reply_key`
at most 50 replies), far inside GCM's random-nonce bounds.

**Checks on the page, in order** (`openManifest` in
`crates/server/page/link-crypto.js`, then `start()` in `report.js`; D-285, CR-2,
CR-3): anything after the first `.` in the fragment is a sticker hint (D-352),
kept only if it is 1 to 32 base64url characters and used only to look up a
thing in the verified manifest; the rest decodes to exactly 48 bytes (a 43-character old link is
refused: "It was made by an earlier version of the app. Ask for a new one.");
the wire starts with `HWM2`; it decrypts under `content_key` (this proves only
that the sender knew the link, which every holder does); `vk` is 65 bytes
starting `04`; the labelled SHA-256 of `vk`, cut to 16 bytes, equals the
fragment's `fp`, compared in full; `s` is at most n/2; Web Crypto `verify`
(ECDSA, SHA-256, `raw` key import, which also checks the point is on the curve)
accepts `sig` over the transcript; the version fits a JavaScript safe integer;
the JSON parses, `kind` is `report` or `job` and `pk` is a string; the version
is not lower than the highest this browser has stored for the link
(`localStorage`, `hw-link-<id>-version`). Only then is anything shown and the
version stored. Any failure shows "This link does not work" (or "This page is
out of date: The server sent an older copy of this page than this browser has
already seen, so it is not shown. Try again later, or contact them another
way."). The Rust side (`LinkSecret::open_manifest`) does the same checks except
the stored-version one, which is the caller's.

*Why these choices.* ECDSA P-256 with SHA-256 because the page may use only Web
Crypto in every browser (Ed25519 is only in recent ones); Rust uses the `p256`
crate already locked (feature `ecdsa`; `Cargo.lock` gained nothing). The
signature covers the plaintext JSON and sits inside the encryption (sign then
encrypt): the encryption key is known to every link holder, so only the
signature authenticates, and it covers exactly the bytes the page parses; the
AEAD label moved to `v2` so an `HWM1` body is never read as `HWM2`. The
fingerprint, not the key, is in the fragment so the link and its QR code stay
short (128 bits is far beyond a second-preimage search). Signatures are raw
`r ‖ s`, low `s` only, on both sides: `p256` does not normalise `s`, so the
signer does; Node's Web Crypto **accepts** the high-`s` twin of a valid
signature, so the page checks `s` itself (a 32-byte compare). Rust also refuses
`r` or `s` of zero or not below n; in JavaScript those cases are left to Web
Crypto, which the specification requires to return false.

**What each party holds.**

| | S | d | sk | fp | vk | R | server_token | report_token |
|---|---|---|---|---|---|---|---|---|
| Household devices (in E2E-encrypted, synced data; marked sensitive) | yes | yes | yes | derivable | derivable | yes, per report | derivable | derivable |
| The link page (tenant or contractor) | yes (fragment) | no | no | yes (fragment) | yes (inside the manifest) | own reports only | derivable | own reports only |
| The sync server | no | no | no | no | no (encrypted) | no | SHA-256 only | SHA-256 only |

**What a leaked link plus a hostile server can do now.** *Cannot:* make a
browser that opened the genuine link use their key for reports, or show other
emergency numbers, another note, another job, another title or other photos
(any manifest not signed by `sk` is refused before use); take the household's
signature from one link to another (the link id is signed); change the version
of a genuine manifest. *Still can:* read what the page shows and send reports
within the limits (as before); **serve an older genuine manifest to a browser
that has never opened the link, has cleared its storage, or uses a private
window** (the version store is per browser; it keeps the genuine `pk`, so
reports stay private, but old numbers, note or expiry can be shown); withhold
the manifest or block reports; hand someone a *different* link of their own
making with their own fingerprint (the fix protects people who got the link
from the household and cannot vouch for a link from someone else). The server
alone sees only sizes and timing.

**Checks, in order, on a household device** (`Api::import_item`), for each
inbox item: the link id is one of the household's links (else skipped);
the server's receive time is before the link's local `revoked_at` and
`expires` (else skipped: the household's own record of stopping a link wins
over the server's); the report is not already imported (ids are derived
from the link and report id, so two devices make one record); the size is
under the limit; the tag verifies under `auth_key` (constant time); the
AEAD opens under `d` with the AAD above; the JSON parses as version 1; the
kind matches the link (a job update on a report link is refused); there
are at most 4 photos of at most 1.5 MB each; the reply secret is 32 bytes;
the text is not empty unless there are photos or "done". Text is then
cleaned (`landlord::clean_text`: control characters other than line breaks,
and the Unicode direction overrides and isolates, removed; three or more
blank lines shortened; length capped: 4000 for the text, 120 for names and
areas, 200 for contact details); the area must be one the link offered. A
refused item is counted (`links_refused`) and never shown.

**Photos.** The page draws each photo on a canvas at most 1600 px and saves
a new JPEG, which drops the camera's metadata (EXIF, including location)
before encryption. The household device accepts **JPEG only** from a link,
reads the size from the file's header and refuses anything over 2048 px on
a side before decoding a single pixel, and decodes with a 64 MB memory
ceiling (`image::Limits`; `housewright_media::photo::prepare_link_photo`,
D-190). It then stores a fresh JPEG and thumbnail it made itself, so what
anyone sees is pixels the household's own encoder wrote. Any other photo is
dropped; the report's text is kept. The household's own photos are also
checked from the header before decoding: at most 16384 px on a side and
50 megapixels, and the decoded pixels (width × height × bytes per pixel of
the header's colour type) at most 256 MB, because `image::Limits` alone
does not bound the PNG decoder's output (review pass 2, P3; a complete
381 KB 16-bit PNG bomb is refused in the tests). An inbox item is counted
before it is imported and the count cleared after; one whose import never
finished twice on a device (for example because it crashed the app) is
skipped there, not tried again at every check, and is not acknowledged, so
another device may still import it.

**Rendering.** Everything that came through a link is shown as text only:
Svelte's `{text}` interpolation everywhere in the app (no `{@html}` of
outside text; the only `{@html}` on the link screens is the QR code SVG,
which the app draws itself from the link URL); `textContent` everywhere in
the link page (no `innerHTML`, `eval`, `document.write` or inline handlers,
checked by `crates/sync/tests/links.rs`); Typst string literals in PDFs
(`typeset::lit`, as for all household text); and CSV cells that start
with `= + - @`, tab or carriage return are prefixed with an apostrophe
(spreadsheet formula injection). Phone numbers become `tel:` links only
after reduction to digits and one leading `+`. The tests send
`<img src=x onerror=…>`, a right-to-left override, a bell character and
Typst markup and check they arrive as inert text.

**The page.** `GET /l/` serves the same static page for every link (no
per-link content, so it can be cached and reveals nothing). Headers:
`Content-Security-Policy: default-src 'none'; script-src 'self';
style-src 'self'; img-src 'self' blob: data:; connect-src 'self';
form-action 'none'; frame-ancestors 'none'; base-uri 'none'`,
`X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`,
`X-Frame-Options: DENY`, `Cross-Origin-Opener-Policy: same-origin`, a
`Permissions-Policy` that denies the camera, microphone, location, payment,
USB, serial, Bluetooth, HID, MIDI, screen capture and clipboard (the page
takes photos through a file picker, which needs none of them), and
`Cache-Control: no-store`. Requests from the page use `credentials: 'omit'`. The secret
stays in the fragment, which browsers never send (the Playwright test
checks every request the tenant page makes for it).

**What the server sees.** For each link: its id, its kind (report or job,
used only for limits), its expiry, whether and when it was stopped, the
SHA-256 of its server token, the encrypted manifest's size, and which
household created it (the link is created by a signed device request). For
each report: the link it came to, a random report id, the time it arrived,
the ciphertext size (padded to 4096 bytes before encryption; photos make it
larger), the SHA-256 of the report token, and the sender's IP address
(used for rate limiting; not stored in the database, but visible to the
server and any proxy logs). For each reply: its id, time and size. It also
sees when the household's devices fetch the inbox and when a sender reads
their replies (timing correlates the two). It cannot read the property
name, the rooms, the numbers, the text, names, contacts, photos, statuses
or messages.

**Who may call what.**

| Route | Who |
|---|---|
| `POST /v1/s/{space}/links` (create), `PUT …/links/{id}` (new manifest and expiry), `DELETE …/links/{id}` (stop), `GET …/links/inbox?after=N`, `POST …/links/{id}/replies` | a signed request from an owner's or member's device of that household (limited members and the recovery identity are refused) |
| `GET /v1/l/{id}` (manifest) | `hw-link-token: <server_token>` |
| `POST /v1/l/{id}/reports` | `hw-link-token` |
| `GET /v1/l/{id}/reports/{report}` (replies) | `hw-link-token` and `hw-report-token` |
| `GET /l/`, `/l/report.js`, `/l/link-crypto.js`, `/l/report.css` | anyone |

Each public request is checked for its link and token **before** any rate
limit is spent and before a report's body is read (D-189). Requests to
unknown links or with wrong tokens draw only on their own buckets
(`link-bad`: 30 then 10 a minute per address, 300 then 100 a minute in
all), so junk can never use up the budget of real link holders; requests
with a valid token draw on per-address buckets only (no server-wide
ceiling: each link has its own quota). Token checks compare SHA-256 values
in constant time. An unknown link id and a wrong token give the same 404; only a holder of the right token
learns that a link was stopped or expired (410). Stopping a link deletes
its manifest at once; it then refuses the manifest, new reports and reply
reads. Reports already sent stay until a household device fetches them.
A device acknowledges a report
(`DELETE /v1/s/{space}/links/{id}/reports/{report}`), and the server drops
its ciphertext at once, keeping only the row so the sender can still read
replies (D-189), **only for outcomes every device would reach**: imported,
already here, sent after a (synced) stop, or refused for what it is (tag,
decryption, format, version, kind, size). It never acknowledges after a
storage or other local failure (the item stays, and this device tries it
again at the next check), for a report on a link it does not know yet, or
for an item it skipped after two unfinished attempts. Expiry is enforced by
the server, which refuses reports after the expiry the household set; a
device also passes over (without acknowledging) a report received after
its own copy of the expiry, which may predate an "Extend", so a device with
the newer record imports it (review pass 2 P1, pass 3 Q4). A link whose
saved secret or key cannot be opened on a device is passed over the same
way, the other links' reports still come in, and the Reports and Links
screens say which link is affected (Q1). An acknowledgement the server did
not take is kept and sent again at the next check (Q3). The server forgets a link and everything sent to it 90
days after it was stopped or expired. Stopping a link is carried out on
the server by whichever household device is online first: the stop syncs,
and each device sends it until the server has confirmed it to that device
once (D-191).

**Limits** (`crates/server/src/links.rs`, `limits`): at most 200 running
links per household; a manifest at most 2.5 MB; a report at most 3.3 MB of
ciphertext (route body limit about 4.4 MB for the base64), the same number
on the server, on household devices and in the page, which refuses before
sending anything larger (photos at most 1.5 MB each and 2.4 MB together;
D-190); at most 10 reports per link in any 24 hours and 300 in all; at most
50 replies per report; replies at most 16 KB; per sender address (IPv6 by
/64) 10 reports then 1 a minute, and 60 page loads then 30 a minute; per
link, 120 page loads and reply reads a minute whatever the addresses
(review pass 2, P2). A holder whose link is stopped or expired is counted
as a holder (they see "no longer active", never junk's rate limit). Link
data has **its own quota per household** (`--link-quota-mb`, default 256
MB), separate from the sync quota: links can never stop the household's
sync (D-189). A
repeated report id is refused (409); a repeated reply id is kept once.
Proof-of-work was considered and not built (D-182): the per-link quota
already bounds what one leaked link can do, and the household can stop it.

**Abuse handling.** Spam from a leaked link: stop the link and make a new
one (the old QR code then shows "This link is no longer active"); delete
the spam reports (a tombstone, synced). Nothing a link sends is ever
applied automatically, so the worst a link holder can do is fill the inbox
up to the link's limits (and the links' own quota until the household's
devices fetch and acknowledge the reports) and send photos the household
then sees.

**The household never auto-trusts a submission.** A report becomes a
task (owner chosen, one-off, due by its urgency, counted as a repair) only
by "Make it a task"; viewing a report sends "Seen" back; a job update
becomes a completion (with the contractor's notes and photos, attributed
to the confirming member and marked `via_link`) only by "Confirm it is
done", once.

**Tests** (`crates/crypto/src/link.rs`, `crates/crypto/tests/link_vectors.rs`,
`crates/sync/tests/links.rs`, `crates/api/tests/landlord.rs`,
`app/src/lib/link-crypto.test.ts`, `app/tests/landlord.spec.ts`): the server
stores no plaintext from submissions, manifests or replies (every byte on
disk searched for the text, name, contact, property name, secret, server
token and reply secret); tampered (one byte), moved (to another report id),
forged (right key, wrong link secret) and wrong-kind submissions are
refused and counted; wrong tokens and unknown links get 404; stopped and
expired links get 410 for the page, sending and replies; quotas, sizes and
duplicate ids; replies only with the report token; another household's
device can neither read the inbox nor stop, change or answer the link;
the page's headers and the absence of inline code; hostile strings stay
inert in the app, the page, the PDF and the CSV; camera metadata does not
survive.

*Tests added after the 2026-11-29 review* (D-285 to D-287): in
`crates/crypto/src/link.rs`, `manifest_round_trip_and_tamper`,
`a_link_holder_cannot_forge_a_manifest` (fails with the fingerprint check off
and with the signature check off) and `signatures_are_raw_low_s_and_strict`
(fails with the low-`s` check off); `crates/crypto/tests/link_vectors.rs`
writes vectors (`fragment`, `manifest`, `manifest_newer`, `manifest_version`,
`signing_public`, `forged_other_key`, `forged_lower_version`,
`forged_altered_pk`, `forged_high_s`) that Rust re-opens and that
`app/src/lib/link-crypto.test.ts` opens with the page's code (it refuses the
three forgeries and builds two of its own; they fail with the page's checks
switched off; `isRollback` reports the lower version); `crates/sync/tests/links.rs`
`link_ids_must_be_lowercase_hex` (a link id is `0-9a-f` only, also at creation)
and the page-policy test now covering `link-crypto.js`; `crates/api/tests/landlord.rs`
`manifests_are_signed_and_each_update_has_a_higher_version`,
`a_link_from_before_signing_is_shown_as_needing_to_be_made_again`,
`job_links_take_only_the_tasks_own_thing_photos_and_skip_unreadable_ones`
(**not yet run**: it failed once in its own setup, was corrected, and has not
been compiled since). On a hosted server the tenant page is release 2
(`PAGE_RELEASE`, digest `21224611c1130ca1257d086126df7d69e8551915d4e573767d129ef8712708d1`);
an app built with release 1 will not match a server serving release 2 unless a
signed release is published (nothing has shipped).
*Since 2026-11-30 the page is release 3* (D-356, "Report a problem"
stickers; digest `d05de796d3e16fece22b30c77d979d61d8e90db8d4b1d5c0f35d25373590e01e`):
the same rule applies between release 2 and 3, so until the release key exists
(Q-51) the hosted server and the apps ship together.
*Not tested:* the page in a real browser (`app/tests/landlord.spec.ts` was
updated and not run; Safari and Firefox untested), the "out of date" and "made
by an earlier version" page states (only the `isRollback` helper is covered), and the Svelte notices on
the Links and job-link screens.

*Links made before signing* (test builds only): `ShareLink` gained
`signing_key` (sensitive, like `secret`) and `manifest_version`, both with
defaults, so old records load. The API returns `needs_remaking: true` and no URL
or QR code; Extend refuses; Stop works, and reports already sent are still
imported (D-286).

**Known weaknesses of the link design.**

- *A link is a bearer capability.* Whoever has it can send reports until
  it is stopped or expires; the page cannot tell a tenant from someone who
  photographed the QR code on the fridge.
- *The server can withhold or delay, and show an old manifest.* It can hide
  reports from the household, hide replies from the sender, or refuse a link; it
  cannot read, forge or alter them. It can also serve an older genuine manifest
  (older numbers, note or expiry) to a browser that has never opened the link,
  has cleared its storage or uses a private window: the rollback check is per
  browser (D-285). It can also ignore a "stop", in which case the
  household's devices still drop anything it later says arrived after the
  local stop time, but the sender's page would keep working.
- *The server's clock is trusted for expiry* on the server side; on the
  household side the receive time it reports is trusted for "after it was
  stopped". A lying server could backdate a report to before the stop.
- *The tenant's reply secret lives in the browser's localStorage.* Anyone
  with the phone (or a browser extension) can read the status and replies of
  that phone's reports. Clearing site data loses the status view (the page
  says so when it cannot keep a note).
- *Metadata*: the server learns how often a link is used, when, from which
  address, and roughly how large each report is.
- *A compromised household device* holds every link secret and private key
  (as it holds everything else).
- *The tenant's browser is trusted* to run the page as served. A server
  operator who changes the page's JavaScript could capture what a tenant
  types (the same is true of any web page); the link secret, the household's
  private key and other tenants' reports stay out of its reach. Self-hosters
  control their own server; on the hosted service this would be a promise.
- *Photo decoding* parses untrusted image bytes on household devices
  (in Rust, memory-safe; resource limits are those of the `image` crate).
- *No proof-of-work*; per-address limits can be spread over many addresses.
  Junk without a valid token cannot touch link holders' budget (D-189),
  but someone holding a link can spread its per-day quota over addresses.
- *What the tenant's browser keeps*: the page saves the first 80
  characters of each report beside its reply secret in localStorage, puts
  the property's title in the page title (so in browser history), and the
  full link (with its secret) is in browser history too. Anyone with the
  phone can see them.
- *The page shares its origin with the sync API* (`/l/` on the same
  server). That is safe while every other response is JSON or a file with
  `nosniff`. Never serve the household web app (which keeps the
  household's database and keys in the browser) from the same origin as
  the link page: a future page bug could then reach them (SELF-HOSTING.md).
- *The links' quota can fill while nobody checks* (review pass 2, P5). The
  quota is shared by a household's links and counts what has not been
  acknowledged; if no household device fetches for about a week, one
  leaked link at its daily limit can fill it, and every other link then
  gets "cannot take more" until a device checks. Bounded, and it no longer
  touches sync; a per-link share of the quota would remove it.
- *Links stay on the server they were made on* (P6, Q2). Stops and inbox
  fetches go to the household's current sync server, compared in one form
  (scheme and host lowercased, default port dropped, path without a
  trailing slash), so the same server written differently still gets the
  stop. After the household moves to another server, links made on the old
  one cannot be stopped or read from the app: the Links screen shows them
  as "Stopped here, not on the server" with the old address. A stop not yet
  confirmed by the server shows as "Stopped here, not yet on the server".
  Stop links before moving, or let them expire.
- *Two devices confirming the same job while both offline* each record a
  completion; both are kept and attributed (append-only). On one device a
  second confirmation through the same link asks first (N11).
- *A report for a link a device does not know yet* (the link record has not
  synced to it) is left for another device; if every device fetches before
  the record arrives, that report waits on the server until a device that
  knows the link fetches from the start (review N5).
- *Bodies on the household routes* (signed requests) are read only after the
  headers, the clock and the device have been checked (the pre-check in
  "Signed requests"), and then before the full signature is checked, up to the
  route's limit; the public submit route reads the body only after the token
  and the rate limit.
- *A phishing link made by someone else* carries its own fingerprint and
  passes its own checks: the signature protects people who got the link from
  the household, not a link from a stranger.

### Phase 11: Housewright hosting (D-195 to D-220)

Status: built and tested in test mode (fake providers), 2026-11-28; not
yet independently reviewed. Code: `crates/server/src/hosted/`,
`crates/sync/src/hosting.rs`, `crates/api/src/hosting.rs`,
`crates/crypto/src/page.rs`. Tests: `crates/sync/tests/hosted.rs`,
`crates/api/tests/hosting.rs`, `app/tests/hosting.spec.ts`.

#### In plain language

Hosting is the same sync server, run by the seller for many households.
**Nothing about the encryption changes**: a hosted household's records
are exactly as unreadable to the operator as on a self-hosted server (all
of the above applies). What hosting adds is the part a business needs to
know, kept in a separate database, and the extras a household chooses to
switch on.

**What the operator can read, and why:**

| What | Why | Kept |
|---|---|---|
| The payer's e-mail address | Sign-in (no password) and messages about the plan | Until the account is deleted |
| Plan state and dates, extra storage, Paddle's customer and subscription numbers (never a card) | Billing | Until the account is deleted |
| Which encrypted household belongs to which plan (an opaque reference) | Quota and read-only | While hosted |
| Storage used, number of devices, when they connect (as for any sync server) | Running the service | While hosted |
| Counts of texts sent and labels read per month | Allowances | 13 months |
| Daily counters (codes sent per address or number, sign-in e-mails and wrong codes per mailbox, per network; service totals), each as a keyed hash (HMAC-SHA-256), not the address itself | Abuse limits | 2 days |
| A keyed hash of each mailbox that has had a free trial | One free trial per mailbox (D-262) | Kept after the account is deleted |
| **Only if switched on:** reminder addresses and phone numbers, due times of the person's upcoming reminders, and task titles where the person ticked "include titles" | Sending the reminders | Until sent (plus a week), or until the extra is turned off |
| **Only when used:** the one label photo sent to AI label reading | Reading it | Not stored; passed to Anthropic and dropped |
| Internet addresses | Rate limits | In memory for minutes; as a keyed hash (HMAC-SHA-256 under a server key, `hash-key`, kept apart from the databases and not in backups) in `signins.source` (until the sign-in expires plus an hour) and in daily counters (2 days); never in backups (D-268, HO-12) |

**What the operator still cannot read:** everything in the household
(tasks, things, rooms, notes, photos, documents, codes, costs,
contractors, plans, names), and which person is which.

**Signing in** is a link by e-mail with a code. The app shows four
digits that are never in the e-mail; the page the link opens asks for
them, so only the person holding the device that asked can finish. "This
was not me" kills the link. Nobody can tell from the sign-in page whether
an address has an account.

**When a plan ends**, devices keep everything; the server copy is
read-only for 60 days and then deleted for real: rows, files, and the
bytes they occupied in the database files. Backups age out within the
retention period (D-219, Q-48).

**The tenant page.** On hosting the operator serves the page tenants type
into. The page is published as a fixed release; the household app
checks the server's copy, file by file and including its security
policy, before making any link, and stops making hosted links if it ever
differs or cannot be fetched (D-204, D-216, D-228). This detects careless
or broad changes; a server that shows the honest page only to household
devices and a changed one to tenants is not detected (see the weaknesses
below).

#### Design for a reviewer

*Separation (D-213).* `accounts.db` holds `accounts`, `signins`,
`sessions`, `households` (plan, Paddle references, `space`), `usage`,
`topups`, `extras`, `destinations`, `reminders`, `webhook_events`.
`housewright-server.db` and `blobs/` are unchanged. Lock order: the main
database may be held while taking the accounts one, never the reverse.
Both run `secure_delete = ON` in hosted mode; deletion ends with
`wal_checkpoint(TRUNCATE)`.

*Hosted mode is opt-in (`--hosted`).* Without it no hosted route exists,
`accounts.db` is never created, quotas and the registration token work
as before (test `a_self_hosted_server_has_no_hosting`, and every earlier
sync test runs unchanged).

*Creating a household.* `POST /v1/account/household` (session) returns a
one-time claim (24 random bytes; its SHA-256 stored); the device passes
it as `registration_token` to the unchanged `POST /v1/spaces`, which in
hosted mode binds the space to the plan atomically (`UPDATE ... WHERE
claim_hash = ? AND space IS NULL`) and undoes it if creating fails. Since the
2026-11-29 review (D-253, SV-2) the server answers `429` before reading the
body when the address is already out of its `create-bad` budget (a peek at that
address's own bucket, so junk from elsewhere cannot make it refuse anyone), then
reads only `registration_token` and looks the claim up (`claim_open`: hash, one
indexed query on `households`, unbound and in a live state). A miss spends
`create-bad` and answers as before; only a hit parses the roster, verifies the
genesis, authenticates and stores the nonce (nonces are stored only after every
check). Index `households(claim_hash)`. Test: `sv2_made_up_claims_store_nothing`.
*One free trial per mailbox* (D-262, HO-5): a new account's household is made
with a trial only if the mailbox key has never had one (table `trials`, keyed
hash, kept after deletion; existing households' mailboxes are recorded at the
first start); otherwise `POST /v1/account/household` answers `402 plan_needed`
"This e-mail address has already had a free trial" and the account can pay. At
most `daily_new_trials` (300) new trials a UTC day, then `503 trials_paused`
and an `ALERT` once a day. A free-disk watermark (`statvfs` on the data folder):
below `trial_min_free_gb` (10) trial households can no longer add data, below
`min_free_gb` (2) nobody can, answered `507 server_full` (the device keeps the
change and sends it later; checked in `write_check`, so pushes, files and
links); free space that cannot be read refuses nothing. Tests:
`ho5_one_trial_per_mailbox_and_a_daily_ceiling`,
`ho5_a_nearly_full_disk_refuses_trials_first`. Not done: a service-wide cap on
total trial storage (the watermark covers the danger), a smaller trial quota
(Owner decision, D-201; Q-73).

*Sign-in (D-212).* Start: per-address bucket (5, then 1 per 2 minutes)
and per-mailbox bucket keyed by the mailbox key (3 an hour; the key is an
HMAC of the address with the `+tag` dropped and, for gmail.com and
googlemail.com, the dots dropped; D-263); the
response is `{signin, poll_secret, match_number, expires_ms}` with
fixed-length random values in every case, and an e-mail is sent in
every case; no account row is created before confirmation. Stored:
`sha256(poll_secret)`, `sha256(token)`, `sha256(id + ":" + code)`.
Confirm needs the four digits shown on the device that asked (never in
the e-mail; three wrong tries or "This was not me" cancel the sign-in) and
clears the token hash (single use); poll hands the session out once and
moves the sign-in to `used`; codes are compared in constant time, five
tries. Each source (IPv4 address, IPv6 /64) keeps at most three waiting
links per mailbox, a new start replacing its own oldest, and causes at
most four e-mails an hour to it (counted in `accounts.db`); sign-in has no
service-wide ceiling (D-225, D-229). Sessions: 32 random bytes, `Bearer`, hashed, 90 days.
Added after the 2026-11-29 review (D-263, D-264, D-265; HO-6, HO-7, HO-11):
addresses are accepted only in a strict ASCII form (a dot-atom local part, no
quotes, comments or spaces, a domain of two or more letter-digit-hyphen labels,
international domains as `xn--`, at most 254 characters); each network (IPv6
/48, IPv4 /24) may cause 200 sign-in e-mails a UTC day, past which the sign-in
is made without mail with the same answer; all `/v1/account/signin*` routes
need `content-type: application/json` (`415 json_only`); the preflight for
starting a sign-in is answered only for `tauri://localhost`,
`http://tauri.localhost`, `https://tauri.localhost`, the hosting page's own
origin and the `--app-origin` origins, while the routes that need a secret the
page does not have keep any-origin CORS; each code try is taken by one
`UPDATE ... WHERE attempts < limit` before the comparison; wrong codes are
capped at 50 a UTC day per mailbox over all its sign-ins (the e-mailed link
still works; with 40-bit codes and 50 tries, about 1 in 2×10^10 a day).
Tests: `ho6_tags_and_dots_share_one_mailboxs_limits`,
`ho7_one_network_cannot_use_up_the_days_sign_in_mail`,
`ho7_web_pages_cannot_start_sign_ins`, `ho11_wrong_codes_are_capped_per_mailbox`,
`hosted::accounts::tests::emails`. Not tested by a real race: the counter
(one SQL statement).

*Billing webhooks (Paddle).* `Paddle-Signature: ts=..;h1=..` is
HMAC-SHA256 over `ts:body` with the webhook secret (the `h1` must be lowercase
hex, D-241), compared in constant
time, any of several `h1`; `|now - ts| <= 5 minutes` (a captured
delivery cannot be replayed later). **The signature and its age are checked
first, and a signed delivery is never rate limited**; only a failed one spends
`webhook-bad` (30 then 10 a minute per address, no server-wide ceiling), and a
refusal logs an `ALERT` line (at most 50 a day) (D-258, HO-1). Then, in one transaction, the event
id is inserted into `webhook_events` (a resent event changes nothing),
and subscription events older than the newest applied one are ignored
(out-of-order delivery cannot undo a newer state). The household comes
from the server's own records, never the event's custom data: the one
already holding the subscription, else the one whose server-created
checkout (by transaction id) started it. The plan is granted only for
exactly one plan price, blocks only for the block price, top-ups only for
a top-up checkout the server made; `trialing` is not paid; a second or
orphaned subscription is cancelled; anything else is ignored and written
to `billing_flags` (D-223); every such row now also logs
`housewright-server: ALERT: billing needs a look: ...` (`hosted::alert`).
*A lost first notice is recovered* (D-258): an event naming a subscription the
server has no record of, whose transaction is not one of its checkouts (or is
absent), makes the server ask Paddle for that subscription's transactions
(outside the database lock) and match them against its own checkouts; and once
a UTC day (counter `job:reconcile`) it asks about every monthly or yearly
checkout of the last 7 days whose household still has no subscription (at most
200 a day) and applies what it finds through the same `apply_event` as a
webhook (event id `reconcile:<sub>:<day>`, time = Paddle's `updated_at`, so a
later real event still applies in order), with an `ALERT` for each recovery.
Tests: `ho1_junk_webhooks_do_not_block_signed_ones`,
`ho1_a_lost_created_event_is_recovered_from_the_next_one`,
`ho1_the_daily_check_finds_a_payment_whose_webhooks_were_all_lost`. **Not run
against Paddle**: `lookup_subscription` (`GET /subscriptions/{id}` then `GET
/transactions?subscription_id=...`), `subscription_of` (`GET
/transactions/{id}`) and the customer calls are written from Paddle Billing's
documentation; ids are checked to be plain `[A-Za-z0-9_-]` before going into a
path.

*Customer binding* (D-261, HO-4). At the first checkout the server makes (or
finds) the household's customer at the payment service from the account's
verified e-mail (Paddle: `GET /customers?email=`, else `POST /customers`),
stores it and names it on every checkout; a checkout without one is refused by
both providers. An event can never replace a stored customer: the event's other
parts apply, the customer is kept and an `ALERT` is logged; a household without
a customer (older rows) is never given one another household has. "Manage
billing" returns the subscription's own payment-method page
(`urls.subscriptions[].update_subscription_payment_method`), never the
customer's whole account, and answers `409` without a paid subscription (the
page may not list past invoices; Paddle e-mails receipts). Test:
`ho4_an_event_cannot_hand_a_household_someone_elses_customer`. The assumption
about how Paddle reuses customers is unconfirmed (Q-66).

*Refunds and changed subscriptions* (D-266, HO-13, HO-14). `adjustment.*`
events are read: an approved refund or chargeback of a top-up takes its units
back (never below zero) and is flagged, of anything else is flagged for the
operator; each top-up's credit is kept 400 days (`topup_credits`); a
`transaction.completed` holding a top-up price and any other item credits
nothing and is flagged. For a subscription the server already applies, an event
whose items are not exactly one plan price applies its status (cancellation,
pause, past due) but never its period or blocks, and is flagged. Tests:
`ho13_refunds_take_top_ups_back_and_mixed_ones_credit_nothing`,
`ho14_a_cancellation_counts_even_when_the_items_changed`. The adjustment
payload fields (`action`, `status`, `transaction_id`) are not run against Paddle.

*Read-only (D-209).* `write_check` refuses pushes, file uploads, link
creation, link updates and replies with `403 read_only`; pulls, file
downloads, roster changes (removing a device), invitations, extras off,
destination removal and the archive keep working. Quotas come from the
plan (`quota_for`), inside the same lock as the existing atomic quota
check.

*Deletion.* `purge_space` deletes the space's rows from every table in
one transaction, removes `blobs/<space>/`, checkpoints; the plan row is
kept as `deleted` with its space cleared (and its subscription cleared); extras,
usage and top-ups go. The deletion tick **claims** each due household first
(`UPDATE ... SET state = 'deleting' WHERE ref = ? AND state = 'read_only' AND
delete_at_ms <= ?`) and deletes only if the claim changed a row, and it finishes
any left `deleting` by a stopped server; a payment event for a household being
deleted gets `503` (nothing recorded, so Paddle retries and then restores a
fresh, empty household, D-229 (1)). Test:
`ho9_a_payment_during_deletion_is_retried_not_lost`.
Account deletion cancels the subscription first (refusing to delete if
Paddle cannot be reached), then deletes the household and the account's
rows. Tests check that no 64-byte window of a deleted file's ciphertext
or of a deleted batch is left anywhere in the data folder.

*Extras (D-214).* Every request body type has `deny_unknown_fields`.
`ExtraOn.disclosure` must equal `EXTRAS_DISCLOSURE_VERSION`. Destinations
are bound to the household and the device that added them; another
household's id answers 404. E-mail and text destinations are unusable
until a six-digit code (hashed, 15 minutes, five tries) is typed back,
so the service cannot be used to message strangers. Titles are refused
for a destination created without `include_title`, and are cleaned (one
line, no control characters, 120 characters). The send loop skips
households not in a running state and extras not on, drops reminders
more than 6 hours late, retries a failed send at most three times.
Added after the 2026-11-29 review (D-244, D-260; HO-3, SY-2): the device, not
the server, decides where reminders go and whether they carry titles (a client
rule: the device keeps `hosting:consent:dest:<id>` and
`hosting:consent:extra:<extra>` records in its own sync state and uploads only
to destinations listed by the server and recorded there, with a matching
channel, only while the extra is on there, taking `include_title` from its
own record; it forgets records the server no longer lists, and a device with no
records sends nothing until the person adds the address again); the sending is
fair: at most 5 due reminders per household per minute's round (ordered by
`ROW_NUMBER() OVER (PARTITION BY household ORDER BY due_ms)`), then by due
time, 500 a round; `PUT .../reminders` refuses a due time more than 10 minutes in
the past (`400`) and is limited per destination (`reminders-put`: 20 then 2 a
minute); daily caps of 50 sends per destination and 200 per household
(`reminders_per_destination_day`, `reminders_per_household_day`, past them that
day's reminders are dropped, marked sent); service-wide daily ceilings
`daily_reminder_mail` 20,000 (fallbacks from texts count) and `daily_push`
100,000, past which an `ALERT` is logged once a day and reminders **wait
unsent** (the 6-hour stale rule still applies, so the ceiling is an emergency
brake, not a queue); a full round (over 500 due) logs an `ALERT` once a day.
Tests: `ho3_one_household_cannot_starve_the_others`,
`ho3_daily_send_caps_hold`, and the sync-side
`reminder_consent_is_kept_on_the_device_not_the_server`. Billing calls are
limited per account (D-265, HO-10): 10 checkouts a day, 30 billing-page
sessions an hour, 20 plan changes (blocks, cancel, resume) a day (`429
rate_limited`); a monthly or yearly checkout opened in the last hour for the
same household is offered again (the URL is stored, `checkouts.url`); checkouts
are pruned after 90 days (`ho10_checkouts_are_reused_and_capped`). Archive
tickets, reminder destinations and label readings are limited per household
(signed requests, after the signature) with no server-wide ceiling (HO-8).

*Push (D-215, D-228).* Endpoints are parsed with the `url` crate and
must be `https://`, a host name (never an IP literal) matching the
allow-list exactly or by `*.suffix` on a label boundary, with no user
info, port or fragment; the parsed URL is what is requested, it is
checked again at send time, VAPID's `aud` is its parsed origin, and the
push client follows no redirects. So `?`, `#` or `@` cannot smuggle
another host past the list. Payloads: none (contentless) or `{"title": ...}`
encrypted per RFC 8291 (`aes128gcm`, a fresh P-256 key and salt per
message), verified against RFC 8291 Appendix A. VAPID (RFC 8292):
ES256 JWT, `aud` the endpoint's origin, 12-hour expiry, the server's key
in `vapid-key` (0600).

*AI label reading (D-211).* One JSON body with the photo (at most 5 MB
decoded, JPEG/PNG/WebP), counted only after a successful read; the
request to Anthropic carries a fixed system text, the one image and
"Read this label." (test `claude_request_carries_one_image_and_nothing_else`);
the output is schema-constrained and clipped; the server logs neither.
The system text tells the model to ignore instructions in the image; a
hostile label can at worst produce a wrong draft, which the person sees
and corrects before anything is saved.

*Caps (D-208, D-221, D-222).* `spend` first takes one of the service's
daily ceiling, then this month's count or, past the cap, one top-up,
inside the accounts lock, before the provider is called; a failed call
gives it back (`refund`). When nothing is left the caller falls back
(texts) or refuses calmly (labels, `409 labels_used_up` or
`503 labels_busy`). Texts and AI label reading need a paid plan. Text
destinations accept only US area codes. No code path charges money.

*The archive (D-217).* `POST /v1/s/{space}/archive` (device-signed) gives
a 32-byte one-time ticket (hashed, 10 minutes); `GET /v1/archive/{ticket}`
streams a ustar file of the space's ciphertext. `import-archive` checks
every name before writing a file. Since the 2026-11-29 review (D-259, HO-2,
HO-8): at most `archive_streams` (4) downloads at once service-wide and one per
household, else `503 busy` (the ticket stays valid for another try; it is
consumed only by the download that runs); the writer waits for each piece at
most `archive_stall_seconds` (60): a reader that takes nothing for that long
ends the download (cut short; `import-archive` refuses a cut archive) and the
thread, slot and household's place are freed. A real ticket spends nothing; a
wrong one spends `archive-bad` (30 then 10 a minute per address; 300 then 100
in all). Tests: `ho2_stalled_downloads_are_capped_and_released`,
`ho8_bad_tickets_cannot_block_real_downloads`. Checked, not changed: a file
download (`get_blob`) streams on the async runtime, so a client that stops
reading pins no thread, but it holds a file handle and a connection until the
kernel gives up (hyper has no write timeout); it is bounded by `LimitNOFILE`,
the per-address connection cap in `nftables.conf` (128), and Caddy's idle
timeout once the stream ends.

*Keyed hashes and test mode* (D-268, D-267; HO-12, HO-15). Addresses (IPv4,
IPv6 /64), networks, mailboxes and phone numbers in `counters` and
`signins.source` are HMAC-SHA-256 under a server key, `hash-key` in the data
folder (32 random bytes, made at first start, mode 0600); tokens, codes and
sessions stay plain SHA-256 (random, high-entropy). `snapshot` does not copy
`hash-key` and empties `signins` and `counters` in its copy of `accounts.db`
(secure_delete, then VACUUM). On upgrade every counter resets once and waiting
sign-ins expire within 15 minutes; if `hash-key` is lost (a restore onto a new
machine) counters reset and the one-trial memory is lost, so keep an offline
copy with the backup password. Not done: the in-memory limiter keeps addresses
up to its 10,000-key bound rather than an hour. A settings file naming any
`fake` provider is refused unless `public_url` is this machine or `test_mode =
true` (checked whenever a hosted setup is built); `paddle.environment` must be
exactly `sandbox` or `live`. Tests:
`ho12_no_plain_hashes_and_no_sign_in_records_in_backups`,
`hosted::config::tests::fake_providers_only_in_test_mode`.

*Deployment files* (D-269, HO-16; **none was run**). `Caddyfile`: global
`servers { timeouts { read_header 10s; read_body 65m; idle 2m } }`, no `write`
timeout (a big household's download takes hours; the server ends stalled
ones), and an optional, commented webhook allow-list for Paddle's published
addresses. `nftables.conf`: `admin4`/`admin6` and at most 128 connections at
once per address to ports 80 and 443. `cloud-init.yaml`: the ruleset is written
at first boot and installed only if `nft -c` accepts it, before nftables is
enabled; unattended-upgrades reboots at 04:30 when needed.
`housewright-hosted.service`: `SystemCallFilter=@system-service`,
`ProtectClock`, `ProtectHostname`, `ProtectKernelLogs`, `RestrictSUIDSGID`,
`RestrictRealtime`, `ProtectProc=invisible`, `ProcSubset=pid`, `PrivateIPC`,
`LimitNOFILE=65536` and a commented `--app-origin` line.
`housewright-backup.service`: cleanup in `ExecStopPost`, `ProtectSystem=strict`
with `ReadWritePaths` for the snapshot and data folders.

*The tenant page release (D-216).* Manifest: per served path the SHA-256
of its bytes, plus the CSP header; digest = SHA-256 of the length-prefixed
transcript `"housewright tenant page manifest v1"`, CSP, then each path and
hash in order. Signature: Ed25519 over `"housewright tenant page release
v1\n" + digest`, verified strictly, key compared with the app's
`TRUSTED_RELEASE_KEYS`. The client fetches `/l/`, `/l/report.js`,
`/l/link-crypto.js`, `/l/report.css` and `/l/release.json` and requires
the same CSP header on every file.

#### What the tests prove (`crates/sync/tests/hosted.rs`)

| Claim | Test |
|---|---|
| Self-hosted mode is unchanged | `a_self_hosted_server_has_no_hosting` |
| Review M4: the number is typed, never e-mailed; "not me" and wrong numbers kill the link | `magic_links_are_single_use_expire_and_do_not_enumerate`, `a_sign_in_can_be_refused_from_the_e_mail` |
| Review M5: many addresses cannot lock everyone out; mailbox limit by waiting links | `many_addresses_cannot_lock_everyone_out_of_signing_in` |
| Review M2, L3: only our checkouts and the plan price grant a plan; duplicates and orphans cancelled; stale state | `only_the_plan_price_from_our_own_checkout_grants_the_plan`, `cancel_and_delete_work_when_the_local_state_is_stale` |
| Review H2: no texts or AI in the trial; US area codes only; service-wide ceilings | `caps_fall_back_never_bill_and_top_ups_count`, `the_service_wide_daily_ceiling_falls_back_calmly`, `nanp` unit tests |
| Review M3: codes limited per recipient and household, across remove and re-add | `codes_to_one_address_are_limited_even_after_remove_and_re_add` |
| Review M1: push endpoints parsed; tricks refused | `push_endpoints_cannot_smuggle_another_host`, `config::tests` |
| Review L2, N2: retention and the 61-day horizon | `shared_reminders_follow_the_documented_retention_and_horizon` |
| Review N1: the test checkout page only in test mode | `the_test_checkout_page_is_only_for_the_test_provider` |
| Review H1: server-supplied addresses checked; unsafe schemes never opened | `crates/sync/src/hosting.rs` tests, `app/src/lib/safe-href.test.ts` |
| Review L1: an unchecked page means no hosted link | `crates/api/tests/hosting.rs` |
| Review N5: signed release numbers, no rollback | `crates/crypto/src/page.rs` tests |
| Pass 2 P1: a deleted household pays again and starts fresh | `a_deleted_household_can_pay_again_and_start_fresh` |
| Pass 2 P2: attackers cannot keep a person from a working link | `attackers_cannot_keep_a_person_from_getting_a_working_link`, `magic_links_are_single_use_expire_and_do_not_enumerate` |
| Pass 2 P3: per-household code limits, refunds, trial share | `code_limits_are_per_household_and_trials_have_their_own_share` |
| Pass 2 P6: rollback notice and "trust again" | `page::tests`, `app/src/screens/Extras.test.ts` |
| Pass 3 Q1: sign-in mail bounded per network, mailbox and service | `a_network_of_sources_cannot_flood_a_mailbox`, `limit::tests::network_keys` |
| Pass 3 Q3: own sign-in address exempt from the per-address total | `the_accounts_own_address_cannot_be_used_up_by_others` |
| Pass 3 Q4: "trust again" bounded by the app's own release | `crates/api/src/hosting.rs` `trusting_a_page_again_never_goes_below_the_apps_own_release`, `Extras.test.ts` |
| Magic links: single use, expiry, code tries, no enumeration, mailbox rate limit | `magic_links_are_single_use_expire_and_do_not_enumerate` |
| Claims are single use; quota follows the plan and blocks | `trial_claim_quota_and_payment` |
| Webhook forgery, tampering, replay, idempotency, order | `webhooks_refuse_forgery_and_replay_and_apply_once_in_order` |
| Read-only after a lapse, two warnings, deletion removes rows, files and bytes | `lapse_is_read_only_warns_twice_then_deletes_everything` |
| Cross-household isolation (spaces, destinations, sessions, archives) | `households_are_isolated` |
| Extras accept only disclosed fields; titles only when chosen; off deletes | `extras_receive_only_what_was_disclosed_and_off_deletes_it` |
| Push only to push services; contentless is empty | `push_is_limited_to_push_services_and_can_be_contentless` |
| Caps, fallback, no billing, top-ups; label photo not stored | `caps_fall_back_never_bill_and_top_ups_count` |
| Account deletion is complete and cancels billing | `deleting_the_account_removes_it_all_and_cancels_billing` |
| The download moves a household to a self-hosted server | `the_encrypted_download_moves_to_a_self_hosted_server` |
| Backups restore | `a_backup_snapshot_restores_to_a_working_server` |
| The tenant page check | `the_tenant_page_check_passes_on_an_honest_server`, `crates/crypto/src/page.rs` tests |

After the 2026-11-29 review, in `crates/sync/tests/hosted_hardening.rs` (in
process, fake providers; `hosted_hardening_net.rs` uses real sockets). Each was
run with its fix switched off and failed, except
`ho1_the_daily_check_finds_a_payment_whose_webhooks_were_all_lost` (new
behaviour, passes either way with the lookup on). **Everything that touches
Paddle runs against a fake only.**

| Claim | Test |
|---|---|
| Junk webhooks do not block signed ones; a lost `created` is recovered | `ho1_junk_webhooks_do_not_block_signed_ones`, `ho1_a_lost_created_event_is_recovered_from_the_next_one`, `ho1_the_daily_check_finds_a_payment_whose_webhooks_were_all_lost` |
| Stalled downloads are capped and released | `ho2_stalled_downloads_are_capped_and_released` |
| One household cannot starve the others; daily send caps hold | `ho3_one_household_cannot_starve_the_others`, `ho3_daily_send_caps_hold` |
| An event cannot hand a household someone else's customer | `ho4_an_event_cannot_hand_a_household_someone_elses_customer` |
| One trial per mailbox and a daily ceiling; a nearly full disk refuses trials first | `ho5_one_trial_per_mailbox_and_a_daily_ceiling`, `ho5_a_nearly_full_disk_refuses_trials_first` |
| Tags and dots share one mailbox's limits | `ho6_tags_and_dots_share_one_mailboxs_limits` |
| One network cannot use up the day's sign-in mail; web pages cannot start sign-ins | `ho7_one_network_cannot_use_up_the_days_sign_in_mail`, `ho7_web_pages_cannot_start_sign_ins` |
| Bad tickets cannot block real downloads | `ho8_bad_tickets_cannot_block_real_downloads` |
| A payment during deletion is retried, not lost | `ho9_a_payment_during_deletion_is_retried_not_lost` |
| Checkouts are reused and capped | `ho10_checkouts_are_reused_and_capped` |
| Wrong codes are capped per mailbox | `ho11_wrong_codes_are_capped_per_mailbox` |
| No plain hashes, and no sign-in records in backups | `ho12_no_plain_hashes_and_no_sign_in_records_in_backups` |
| Refunds take top-ups back; mixed purchases credit nothing | `ho13_refunds_take_top_ups_back_and_mixed_ones_credit_nothing` |
| A cancellation counts when the items changed | `ho14_a_cancellation_counts_even_when_the_items_changed` |

#### After the Phase 11 review (2026-11-28)

Every finding of
[security-reviews/2026-11-28-phase11-review.md](security-reviews/2026-11-28-phase11-review.md)
is fixed (its "Fixes" section maps each to code and tests). What remains,
by design or for later:

- **N3** Archive tickets are now rate-limited per address; the ticket map
  is in memory and cleared each minute.
- **N4** A failed `import-archive` removes everything it had written.
- **N6** There is no "sign out everywhere"; sessions last 90 days, and
  deleting the account ends them all. Proposed for later.
- **N7** The backup snapshot is written with `UMask=0077`.
- **N8** While read-only, adding devices (invitations, joins, roster
  changes) and tenant reports to existing links still work, deliberately:
  a household can still move its devices, and a lapse never silences a
  tenant reporting a problem (bounded by each link's quota).
- **N9** The Claude request's `anthropic-version`, `anthropic-beta`,
  `fallbacks` and `output_config` values follow the API reference used
  when building; they have not been called for real. Check them against
  the API documentation at go-live; a wrong value fails closed ("the label
  couldn't be read").
- **Fresh sign-in before account deletion** (suggested in M4) is not
  built: deletion needs the session and the address typed again.
- **Review pass 2 (D-229).** A deleted household can pay again and
  start fresh; sign-in links are counted per mailbox and source (a new
  start replaces that source's oldest; at most four e-mails an hour per
  source), so attackers cannot hold a person's slots; code limits are per
  (address, household) with a higher per-address ceiling and a smaller
  trial share, and refused codes give their counters back; the hosting
  address is one build setting; backups rely on B2 Object Lock (restic
  must delete its lock files); the tenant page minimum is per server and
  can be reset by the person after a confirmation. A many-source attacker
  can still send a mailbox up to four sign-in e-mails an hour per source,
  as any sign-in-by-e-mail service can.
- **Review pass 3 (D-230, D-231).** Sign-in mail is capped per mailbox
  and network (/48, /24), per mailbox in all (10 an hour, 30 a day) and
  service-wide (with an alert); during a flood a person may need an
  earlier e-mail's link or code, or to wait for the hour to turn, while
  their sessions keep working and cancelling stays possible through
  Paddle's portal or support. Backups: the server's bucket is its own to
  ruin; the owner's copy in a separate Backblaze account, filled by
  replication and locked, is out of its reach. A household's own sign-in
  address cannot be used up by other households' codes. "Trust again" is
  bounded and explained.
- **Accepted trade-off: sign-in mail can be withheld from a person
  (review pass 4, R1).** The per-mailbox e-mail totals that stop floods
  (D-231) also let a stranger who starts about 40 sign-ins a day from a few
  networks keep a person from getting *new* sign-in e-mails until midnight
  UTC, every day. Nothing is lost or charged: existing sessions, syncing,
  devices and Paddle's own portal (Paddle sends its own mail) keep working.
  What waits is signing in on a new device, first sign-up, and account
  deletion or the server-copy download from a device without a session;
  support can help meanwhile. A "returning device" key with its own small
  budget would end this (proposed, owner question Q-55).
- **Backups (review pass 4, R2, R3; D-232).** A break-in can destroy or
  overwrite the working bucket. The owner's copy in account 2 keeps every
  version, locked for 30 days, so it can be restored from a point in time
  before the attack (rehearsed with `rclone --b2-version-at`). What was
  hidden there is deleted 270 days later, bounding how long anything
  lives. The rehearsals and a staleness alert are go-live requirements.
- **Plain-http links** from data (a manufacturer page without https) are
  no longer opened by the app (D-226).

### Core data rules (2026-11-29 review: D-270 to D-277, D-283, D-284)

*The rule that matters for every refusal* (D-271). Every device applies the same
operations in different orders and must end in the same state, so any rule that
refuses or ignores an operation looks only at the operation: its kind, field
and value. It never looks at what the device holds, at the device's clock, or at
anything else that can differ between devices. Refused operations are not
stored in the operation log, so they are never exported, re-sent or counted as
"seen"; sync's `ApplyReport` has a `rejected` count beside `too_far_ahead`.
Test: `crates/core/tests/hostile_convergence.rs` (honest and hostile operations
in any order, any batches, duplicated, through sync and the plain merge; it
fails with the attachment rule switched off).

- **The household, members and properties cannot be deleted**
  (`EntityKind::deletable`); a tombstone for one is logged and ignored
  everywhere. Migration 11 puts a database that already applied such a
  tombstone into the state the new rule gives. A record that no longer decodes
  is read from safe defaults (household "Household" in UTC; member "Member" with
  role *limited*; property "Home" in UTC, climate unknown) plus every stored
  field that still decodes (`store::decode`, `read_leniently`). A time zone that
  is not real is UTC (`repo::zone_or_utc`). A task whose property is missing uses
  the household's zone; Today skips a task whose status cannot be worked out
  and says how many (`skipped_tasks`). Joining adopts the household the
  invitation names (D-251). Test file `crates/core/tests/core_hardening.rs`,
  `crates/api/tests/core_hardening.rs` (fails with the fix off: `status failed:
  not_found: household ...`), `crates/api/tests/today_skipped.rs`.
- **Values are at most 32 levels deep** (`oplog::MAX_VALUE_DEPTH`, enforced in
  `oplog::op_problem` on every path: local, sync, merge, import, and again in
  `apply_op`). An export reads its own output back (`export::to_json`), and
  `backup::write` reads the export back out of the finished zip; failure is an
  error "would not restore" and nothing is offered. A database that already
  holds a too-deep value gets that error on every backup (no repair command).
- **Attachment records** must have `sha256` and `thumb_sha256` of 64 lowercase
  hex characters and `media_type` exactly `image/jpeg` or `application/pdf`
  (`oplog::attachment_problem`, `model::ATTACHMENT_MEDIA_TYPES`), on every
  path; `Attachment::validate` runs the same check. Adding a type later needs
  every device updated first. `blobs::referenced` skips non-hash names in
  records stored before. A record that does not decode at all is not refused
  (it is invisible to every reader).
- **Restoring a backup** reads each entry through `take(limit + 1)` and
  refuses it as soon as it passes its limit, whatever its header claims: one
  file at most 25 MB (`MAX_DOCUMENT_BYTES`), all files at most twice the zip's
  size, the export at most 40 times the zip's size capped at 512 MB, and 64 MB
  of each always allowed for a small backup. Files are hashed and stored one at
  a time.
- **An import is one transaction** (`Store::batch` also restores the in-memory
  clock and author on failure); a change dated more than 5 minutes after the
  file's `exported_at` (the same `MAX_CLOCK_AHEAD_MS` as sync) is left out and
  counted in `ImportReport.refused`; a file whose `exported_at` is more than a
  day ahead of this device's clock is refused (the local clock is acceptable
  here: it refuses the whole file or nothing, on one device, before anything is
  written). `Hlc::bump` saturates.
- **Bounded work**: `housewright_plan::faces` looks at no more than 2,000 walls
  (10,000 took 17.6 s in a debug build before); the schedule engine leaves out
  completions dated more than a day after the `now` it is given (it stays pure);
  `Store::floor_plan` drops or clamps out-of-range walls, outlines, pins,
  labels and backgrounds on read. Not done: the geometry functions
  (`crates/plan/src/geom.rs`) still assume in-range points, so new code that
  runs geometry on a room it did not get from `floor_plan` must apply the same
  check.
- **Attachment types are never taken from a record** (D-284):
  `attachment_out` reports `image/jpeg` or `application/pdf` only, else
  `application/octet-stream`; `attachment_file` checks the first bytes
  (`photo::sniff_image`, `photo::is_pdf`) before handing a file out. Sniffing is
  where the bytes are handed out, not when listing, which would read every file
  in full. Test: `we1_attachment_types_are_never_taken_from_the_record`.
- **Printing** (D-283): `photo::decode_stored` (JPEG only, at most 2,048 px a
  side and 64 MB, checked from the header) is used for stored photos; a photo
  that is missing, unreadable or too big is skipped and each section says how
  many (`binder::prepare`; section fingerprints are taken before this). The
  household currency prints only as three capital letters (else USD), and the
  insurance CSV's Total line goes through `cell()`. Tests:
  `co7_co8_bad_or_missing_photos_never_stop_a_document`,
  `co8_stored_photos_are_decoded_with_the_link_budget`,
  `co4_the_total_currency_cell_is_never_a_formula`. Not done:
  `Household::currency()` itself still returns whatever was stored (every other
  reader only compares or displays it as text).
- **Tests for the rest** (`crates/core/tests/core_hardening.rs`):
  `co1_migration_brings_back_tombstoned_household_member_and_property`,
  `co1_household_member_and_property_cannot_be_deleted_locally`,
  `co2_deeply_nested_synced_value_is_refused_and_backups_restore`,
  `co2_deeply_nested_value_in_an_import_is_refused`,
  `co2_backup_that_would_not_restore_is_reported_at_once`,
  `co7_sy3_we1_malformed_synced_attachments_are_refused`,
  `we1_html_attachment_in_an_imported_file_never_lands`,
  `sy3_old_bad_attachment_hashes_are_not_referenced`,
  `co5_zip_bombs_are_refused`, `co6_failed_import_is_rolled_back`,
  `co6_imported_clocks_are_checked_against_the_file`,
  `co6_export_after_the_clock_went_back_imports`,
  `co9_far_future_completion_does_not_count`,
  `co12_out_of_range_plan_records_are_dropped_or_clamped_when_read`; unit tests in `hlc.rs`, `oplog.rs` and
  `crates/plan/src/faces.rs`. Each was run with its fix off and failed. The
  `housewright-sync`, `-binder`, `-bridge` and `-server` crates were not run on
  the core-data branch.

### The app shell and the web build (2026-11-29 review: D-288 to D-296)

None of this was run on a phone, emulator, Simulator or browser (see "Not yet
run").

- **Files handed to other apps** (D-288, SH-2, SH-4, SH-5). `save_for_viewer`
  returns the file's name, not its path; `view_file` and `share_file` take
  `{ name, mime, title }` and Kotlin (`Guards.kt`, `SharedFiles`) and Swift
  (`RemindersCore`, `SharedFiles`) join the name onto their own `shared` folder
  (Android `cacheDir/shared`, iOS `Caches/<bundle id>/shared`), resolve links and
  refuse anything that is not a plain file directly inside it. Names:
  `guards::shared_name` (ASCII letters, digits, `.`, `-`, `_`, never a leading
  dot, at most 120 characters); an openable type gets its extension. `share_file`
  takes pdf, jpeg, png, webp, csv, zip, text/plain, octet-stream or a
  calendar file; `view_file` only pdf, jpeg, png, webp or a calendar file
  (`.ics`) and only when the name ends with that type's extension (Quick Look
  goes by the name). A calendar file is one the app writes itself; it is never
  the type of an attachment, because the core reports only photos and PDFs. Android's `file_paths.xml` lists
  only `<cache-path name="shared" path="shared/"/>`. The folder is emptied at
  start and on return; on Android files older than 2 minutes are deleted on
  every return and the folder is swept 2 minutes later (`SHARE_GRACE_MS`: no
  "viewer closed" signal, and some apps may still be reading); on iOS it is
  emptied at start, on return to the foreground unless Quick Look or the share
  sheet is open, and when either closes.
- **The window stays on the app** (D-289, SH-6): the inline plugin
  `navigation-guard` (`guards::navigation_allowed`) allows `tauri://localhost`,
  `http://tauri.localhost` and `https://tauri.localhost` (no port, no user name),
  `about:blank`, and the configured dev server only in debug builds; anything
  else is refused and logged without the address. Native links
  (`ExternalLinks.allowed`, `Links.isAllowedExternal`): https with a host,
  `mailto`, `tel`, plain http only to localhost, 127.0.0.1 or ::1, never a user
  name.
- **Public-only manual downloads** (D-290, SH-7): see "Library hookup".
- **Secret screens** (D-291, SH-8): `secure_screen { on }`. Android sets
  `FLAG_SECURE` (no screenshots or recording, blank recents card); iOS puts a
  plain cover over the window when the app resigns active (no screenshot block
  on iOS). `holdSecureScreen()` counts holders. Used by Sync (recovery key,
  pairing code or QR), JoinHousehold (the whole screen), and Thing, ThingEdit
  and Home once a sensitive value is revealed.
- **Launch token and overlays** (D-292, SH-9, SH-10): `BootReceiver` returns
  unless the action is one of the four protected broadcasts in the manifest;
  `LaunchToken` is 32 random bytes made once per install; `AlarmReceiver.launch()`
  adds it to notification intents and `RemindersPlugin.capture` honours
  `housewright_action` and `housewright_task` only if it matches (constant-time),
  removing the extras either way. Sticker links (`housewright://item/<id>`) are
  public by design and unchanged. `android:taskAffinity=""` on `MainActivity`
  and `filterTouchesWhenObscured = true` on the WebView.
- **Commands scoped** (D-293, SH-14): `build.rs` declares an app manifest of
  five app commands; `capabilities/default.json` grants `allow-api`,
  `allow-api-upload`, `allow-api-download`, `allow-save-for-viewer`,
  `allow-save-manual`, the devtools toggle (debug only) and `reminders:default`;
  `core:default` is gone. Risk: a permission Tauri itself needs at run time
  that this reading missed would show as a console error naming it.
  `freezePrototype` was not turned on. **Desktop database** (SH-16): folder
  0700, file 0600 on desktop Unix. No single-instance guard (Q-72).
- **Lock screen** (D-296): see D-296. Stored in the core's `meta` table
  (`reminders_lock_screen_hidden`), this device only, never synced, not in the
  export. Tests: `crates/api/tests/lock_screen.rs`
  (`reminders_show_in_full_unless_this_device_hides_them`,
  `the_setting_stays_on_this_device`), `app/src/screens/Settings.test.ts`.
  Android uses `VISIBILITY_SECRET`, so nothing shows on a locked phone when the
  setting is on (the owner has been asked to confirm, Q-68); not checked on a
  phone.
- **The web build** (D-294, D-295). `app/src/lib/origin.ts` `isSameOrigin`
  makes Sync setup, Move server, Join, Restore and Hosting sign-in refuse the
  app's own address (web build only). `main.ts` shows "Open Housewright in its
  own tab" and starts nothing when `window.top !== window.self`. Attachments:
  one allow-list of `image/jpeg`, `image/png`, `image/webp`, `application/pdf`
  exactly as written (`app/src/lib/files.ts`); a calendar file the app wrote
  is saved with its own type and never shown in a tab; anything else downloads
  under a cleaned name; the new tab is opened with its `opener` set to null; an image
  source is made only from jpeg, png or webp (`isShowableImage`). A crash in
  the WebAssembly core is caught per call (`worker-guard.ts`), the worker says
  `stopped` once and every later call is answered "stopped"; `App.svelte` shows
  "Housewright stopped". Downloads are size-checked with `Content-Length`, then
  a reader that stops at the limit (`limited.ts`: recall page 2 MiB, library file
  2 MiB, library note 4096 bytes); the worker's synchronous XHR sync answers
  are checked as soon as they arrive (64 MiB). The content policy has
  `worker-src 'self'`, `frame-src 'none'` and no `'unsafe-inline'` for styles
  (a unit test fails if a screen gains a `style=` attribute); its
  `connect-src` is `'self' https: http://localhost:* http://127.0.0.1:*`, with
  no IPv6 loopback source, because a policy cannot name an IPv6 address and
  `localhost` covers it (a unit test fails on any other source); Trusted Types
  were not attempted (a policy for the five `{@html}` QR codes would be the
  only change). `webHref` shows "Website" only for links `safeHref` accepts.
  **The host must send**, for every response: `Content-Security-Policy:
  frame-ancestors 'none'`, `X-Frame-Options: DENY`,
  `Cross-Origin-Opener-Policy: same-origin`, `X-Content-Type-Options: nosniff`,
  `Referrer-Policy: no-referrer`, and the web app must be served on its own
  origin, never the sync server's or the link page's (the app now refuses the
  first; nothing refuses the second). Tests: `app/src/lib/files.test.ts`,
  `app/src/lib/origin.test.ts`, `app/tests/web-security.spec.ts` (not run). The Rust half of WE-1 (D-284)
  is in "Core data rules".
- **Not done** (shell): a stopped sync already set up on the web app's own
  origin is not stopped; `recall_check_background` (Android, iOS) can still hold
  the core's lock for its 25 s / 20 s budget plus one 60 s request plus the pause
  between feed pages, because no stepped form exists (it needs a change in
  `crates/api/src/recalls.rs`).

### Build pipeline and tools (2026-11-29 review: D-300 to D-303)

Every GitHub Action in `.github/workflows/ci.yml` is pinned to a full commit
with its version in a comment (a tag can be moved by whoever controls that
action; a 40-character commit cannot), and Rust (1.99.1), wasm-pack (0.15.1),
tauri-cli (2.12.6), cargo-deny (0.22.2, through the pinned action), `ruff`
(0.17.6) and `mypy` (2.4.1) are pinned. The Gradle download has a
`distributionSha256Sum`, and the manual Android job validates the wrapper jar.
The job `deny-app` runs cargo-deny over the app's own lock file (727 packages
the old job never read), and the `web` job runs `npm audit --omit=dev
--audit-level=high`. Dependabot's version updates (weekly; minor and patch
grouped into one pull request per kind of dependency, each major version on
its own) run from `.github/dependabot.yml` as soon as it is on `main`; they
only ever open pull requests, which run the whole of CI and merge only when
someone merges them. `CODEOWNERS` asks the owner to review every pull
request. Dependabot alerts and security updates, and requiring a code
owner's review, are repository settings the owner turns on (Q-62). `library-sync` refuses symbolic links in library files and
`fetch --expect-commit` needs a full 40-character commit; `hw export` writes
0600, refuses to replace without `--force`, never follows a symbolic link, and
warns that the file holds sensitive values. `crates/media/tests/ocr_model_hashes.rs`
checks the two text-reading model files against the README's size and SHA-256.
Tests run: `cargo test -p housewright-cli`, `-p housewright-library-sync` (5),
`-p housewright-media --test ocr_model_hashes` (2), clippy and `cargo fmt
--check` on those. **Not run:** anything in `.github/` (it parsed as YAML and a
`grep` found no unpinned `uses:`), and `deny-app` may be red on its first run
(then: update the dependency, or add an entry with a reason to `deny.toml`; do
not make it a required check before it has been green once). CI now builds with
Rust 1.99.1 instead of "stable" (1.100.1 in the last run). *Still open:*
branch and tag protection (CI-1) and release-signing design (CI-5) are the
owner's (Q-62, Q-65); the library repository's publish job (CI-3, Q-64); the
Home Assistant add-on image has no build pipeline and its Dockerfile copies the
whole folder and runs as root (CI-8, Q-75); Docker base images are by tag, not
digest; Gradle dependency verification does not exist; the Python tools'
own dependencies are unpinned.

### Known weaknesses and open questions

- **The web preview on GitHub Pages lacks WE-3's headers** (D-366, accepted
  by the owner for the preview only). Pages sends none of `frame-ancestors`,
  `X-Frame-Options`, `Cross-Origin-Opener-Policy`, `nosniff` or
  `Referrer-Policy`; the meta policy cannot carry `frame-ancestors` (browsers
  ignore it there). The app's own guard (`app/src/main.ts`,
  `lib/frame-guard.ts`) refuses to start inside a frame, so no worker or
  database is opened for a framing page; a frame sandboxed without scripts
  shows an empty page. The origin `holdthedoorhoid.github.io` is shared by
  every Pages site of the account, and browser storage (OPFS, localStorage)
  is per origin, so those sites could read the preview's data. Revisit both
  before the full launch: own domain, real headers. Tests:
  `app/src/main.test.ts`, `app/src/lib/frame-guard.test.ts`.
- **Reminders to other apps disclose what they say** to the chosen
  service (D-345). The tokens are opened only in the bridge's memory
  while it sends; on every other device and the server they are sealed to
  the bridge. Telegram's token is in the request path. A household member
  can learn whether something on the bridge's network answers HTTP (the
  answer classes, under "Reminders to other apps"). The review's LOW 2 and
  LOW 3 follow-ups are closed (D-363).
- **Hosting: the operator knows who pays for which encrypted household**
  (one opaque reference joins them; D-213), and sees the household's size
  and activity as any sync server does.
- **Hosting: extras' data is readable by the operator** by design: the
  disclosed addresses, due times and chosen titles, and (in transit) the
  one label photo. It is minimal, opt-in and deleted when switched off,
  but a compromised hosted server would see it.
- **Hosting: targeted serving of the tenant page.** The household app
  checks the copy it is served; a malicious operator could serve the
  honest page to household devices and a changed one to a tenant's
  browser. The published release lets anyone check what their browser
  got (`sha256sum`), but tenants will not; the check makes a broad change
  detectable, not a targeted one (D-216).
- **Hosting: e-mail is the account.** Whoever controls the payer's
  mailbox can sign in and cancel, download the encrypted copy or delete
  the account (the household's data stays on its devices, and the copy is
  unreadable without a device or the recovery key). Q-52.
- **Hosting: the match number is a hint, not a guarantee.** A person who
  confirms a sign-in link without comparing the number could sign in an
  attacker's device to their account (billing only; not the household).

- **Report and job links** (Phase 12): bearer capabilities; the server
  can withhold, delay or backdate but not read or forge; the reply secret
  sits in the sender's browser; a changed page could capture what a tenant
  types. Details in "Phase 12: report links and job links" above.
- **The recall feed is trusted for completeness.** A sync server that
  lies can hold recalls back or invent well-formed ones (D-158, Q-29);
  the device checks shape, size, links and damage only. It never learns
  what anyone owns.
- **Feed requests show activity.** A server sees when each device asks
  the recall feed, so it can tell that a household has recall checks on
  and when its devices are used.
- **The Home Assistant machine holds the keys.** A bridge is a full
  member device (see above). Encrypting its database at rest would protect
  only against a stolen disk, not against someone who controls Home
  Assistant (Q-14). The local API is plain HTTP: anyone who can reach it
  and has the token can mark tasks done, so keep it on 127.0.0.1 (or the
  add-on network). Home Assistant's own users and integrations can all
  call the Housewright services once it is set up.
- **Equivocation and rollback.** A malicious server can withhold the
  newest roster version or hold back batches. Each batch now carries its
  author's newest roster version and hash inside the encryption (D-103):
  a device that sees a version it cannot get stops sealing, and a
  different hash for a version it has is flagged as a fork. What remains:
  a server that hides a version from every device at once (including from
  the device that made it, after it was made) is not detected, and a
  restoring device trusts the newest roster the server shows it (it is
  warned only if a later batch names a newer one).
- **After "OK", a signer's claims only raise notices.** To stop a stolen
  owner phone pausing sync forever, each device pauses sending at most once
  per signing device (D-115). After the person presses OK, a later roster
  change that this signer reports but the server hides is shown only as a
  notice, not a pause. Take those notices seriously: check the device list
  on an owner's device. A stolen owner phone can still add new owner
  devices (each announced on every device), and each of those can pause
  sending once.
- **A failed sync during pairing drops the invitation.** If the sync the
  owner's device runs while confirming a new device fails, start pairing
  again.
- **No forward secrecy within an epoch.** Keys change only when someone is
  removed. Whoever compromises a current device gets every epoch's key and
  can read the whole history, including old files the server still holds.
- **Recovery key = master key** (see the threat table). The cosignature
  rule (D-101) stops a stolen phone; it cannot stop someone who has the
  paper. Notices on every device make a takeover visible, not impossible.
- **Deletes are permanent.** Any member's delete wins over every edit on
  every device; only a backup brings the thing back.
- **Record conflicts are first-applied wins** (D-104). Honest devices
  never collide (record ids are random); an attacker who could guess an id
  before it was sent, or a server that reorders batches, could make devices
  disagree about one record. A file import replays history in clock order
  and could choose differently in that (attack-only) case.
- **Withheld batches**: a gap in a device's chain is refused (and counted),
  not yet explained to the person.
- **Metadata** listed above is visible to the server, including the time of
  each batch's newest change (`max_wall_ms`).
- **Limited members are limited only in the interface** (D-98): their
  devices hold the full household key.
- **Members can rewrite shared data** (that is what members are for), and a
  member's device could write a role change into the household data; roles
  in the data are not cryptographically enforced. Only key distribution is.
- **A device whose clock was far ahead** when changes were made keeps those
  changes until real time catches up; there is no tool yet to re-stamp them.
- **The safety number** is only as good as the person's comparison; the
  interface asks plainly and both sides must confirm.
- **The PDF with the recovery key**, printed at setup, passes through the
  platform's viewer. Since the 2026-11-29 review the app's shared folder is
  emptied at start and when the viewer or share sheet closes (iOS), and on
  Android files older than 2 minutes are deleted on every return to the app
  (SH-4; not yet run on a device), so the file can stay for up to a couple of
  minutes after the person is back; the browser keeps it in a blob URL until
  the tab closes.
- **Dependency advisories**: `cargo deny check` passes except two
  denial-of-service advisories in quick-xml 0.38 (RUSTSEC-2026-0194, -0195),
  reached only through Typst's bibliography code, which the binder never
  uses on outside input; ignored with that reason in `deny.toml` until
  Typst upgrades.
- **Server robustness**: SQLite sits behind one lock, now held only briefly (no
  body hashing, signature checking or file writing under it) and with a
  running storage total instead of a recount; heavy handlers run on blocking
  threads, files are streamed, and requests have timeouts and body slots. A
  very busy server would still want a connection pool. A client that stops
  reading a file download holds one connection and file handle until the
  operating system gives up (bounded by the open-file limit and, in hosting,
  the per-address connection cap). The limiter keeps at most 10,000 keys, so
  an attacker cycling more than 5,000 networks can reset its own per-address
  buckets (the "-bad" server-wide buckets still bound junk).
- **Server restored from an old backup** (D-107, D-114), including one
  taken before a removal: devices notice (the
  server's newest batch number is below theirs), read everything again,
  and send back what it lost: each device its own batches (it keeps every
  batch it sealed) and an owner's device the roster versions, with fresh
  key envelopes. A lost change of recovery key cannot be sent back without
  the paper; the app asks for a new recovery key then. Changes made by a
  device that was itself lost (or removed) since the backup are gone from
  the server, as they would be anyway; devices that already had them keep
  them. Removed devices are revoked again when an owner's device repairs
  the server; until then a member's device keeps its changes and says it
  is waiting for an owner's device.
- **Households set up before commit 3d058c3** (test households only;
  nothing has shipped) have no history commitment in their genesis roster:
  devices joining them now refuse the founder's pre-sync history. Set such
  households up again.
- **A server can hide a removal from one device** if it also hides the
  remover's later batches from that device. That device then shows
  "Some changes from … are missing": act on it (open the other device, look
  at the device list on an owner's device, check who runs the server).
  Until it clears, that device may keep sealing under the old key.
- **Pairing rests on comparing the two screens.** The confirmation is bound
  to the safety number's inputs (D-111), but someone who has the code and
  joins first computes it for their own keys; only the person looking at
  both screens stops that. The app says so on both screens.
- **A removed device and a hostile server can still withhold** that
  device's real pre-removal batches from a new device (they can always
  withhold); they cannot block them by flooding forks (the walk back from
  the recorded hash fetches the needed batch by number).
- **Storage on devices**: each device keeps every batch it sealed (to send
  again after a server restore), and one small record per batch it applied.

**Weaknesses that remain after the 2026-11-29 fixes** (each is a known limit,
listed in the fix notes; the owner's items are in DECISIONS.md, Q-62 to Q-77):

- *Link rollback is per browser.* A browser that never opened a link, has
  cleared its storage or uses a private window can still be served an older
  genuine manifest by a hostile server (old numbers, note or expiry; reports
  stay private). A link from someone else carries its own fingerprint and
  passes its own checks (D-285).
- *A stolen library signing key can still add misleading free text.* It cannot
  move a shipped brand's links, downloads or phone numbers, but it can publish
  wrong facts, steps and intervals, new families with links on a brand's real
  domains, and new brands with their own domains; text may hold digits, so a
  phone number in prose is possible. A note can be replayed until its
  `not_after` (at most 180 days). Until the owner makes the key no update is
  accepted (D-281, Q-63). The library repository's checker (`libcheck`) and
  publish job are not changed yet (Q-64).
- *Joining can still fall back to the old choice.* An offer or recovery anchor
  without the household id (made before the change), or an id whose household
  has not arrived after the first complete pull, falls back to the household
  whose first operation sorts earliest; a hostile member can backdate an
  operation (the clock guard refuses only the future), so a *new* device can
  still be steered into a forged household in that case. Existing devices are
  not affected. A household restored from an old anchor falls back until an
  owner makes a new recovery key (D-251).
- *A hostile server can still make one screen wait.* Finishing a join or a
  restore runs one whole first sync inside one command, bounded by the 5 and 10
  minute limits; the Android and iOS background recall check can hold the core's
  lock for its budget plus one request (D-245).
- *The request signature is not bound to one server address* (SY-11, SV-9):
  `move_server` proves nothing about which server a request was meant for. A
  protocol change, not made. The payment-page check accepts any Paddle seller's
  checkout (SY-13), not made.
- *Web build.* The browser follows redirects itself and the page cannot stop
  it; the worker's synchronous XHR cannot be stopped part way (the size is
  checked as soon as the answer arrives); a sync already set up against the web
  app's own address is not stopped; the stricter content policy has not been seen
  in a browser.
- *Old tenant page releases cannot be revoked* (CR-9): a fresh install accepts
  any signed release above the app's own, including an old one later found
  vulnerable, and only the CSP header is covered. Not changed; matters once
  release keys exist (Q-51).
- *Core data.* An unreadable role is read as *limited*, so if the only owner's
  role is made unreadable nobody can change roles in the app until a device
  rewrites it (Q-70). A completion dated more than a day ahead does not count
  until then. The geometry functions assume in-range points; any reader not
  going through `Store::floor_plan` must check. `Household::currency()` still
  returns what was stored. The "only the owner sees sensitive values" rule is
  enforced unevenly below the screens (CO-11, accepted under D-98).
- *Hosted service.* Calls to Paddle that were never run (Q-66); a service-wide
  cap on total trial storage does not exist, and one trial per mailbox is only as
  strong as the cost of a mailbox, bounded by 300 trials a day and the disk
  watermark (Q-73); the in-memory limiter keeps addresses up to its 10,000-key
  bound; losing `hash-key` resets counters and the one-trial memory; a real
  claim holder whose address made five wrong claims waits about 12 minutes per
  attempt; the budgets of the bridge use fixed windows (up to twice the budget
  across a boundary); Postmark bounce handling is not set up (Q-74); the
  sign-in harassment case is still Q-55.
- *Reminders.* A person who ticks "include titles" sends the titles of tasks on
  sensitive things too (Q-69); a device restored or paired again sends no
  reminders to any address until the address is added again there (D-244); on an
  iPhone hiding reminder details hides them everywhere, not on the lock screen
  only (D-296); on Android the choice of "secret" visibility is unchecked on a
  phone (Q-68).
- *Job links.* Photos of a thing whose location note is sensitive can still
  show where it is (Q-71).
- *The phone's own backup.* The household's database and keys travel in phone
  backups and phone-to-phone transfer (Q-57), but since SH-1 the sync keys do
  not: they are sealed under a key that stays on the phone. What remains: the
  web build is unchanged (no device key, as above); the Home Assistant bridge
  and the CLI keep their keys unsealed, because a key file beside the database
  would be copied with it; a backup made by an earlier test build holds the
  keys in plain form; a restored phone must be emptied (remove, install again,
  join) before it can join again, which is the owner's question Q-77; on Android
  a Keystore key that is gone while the wrapped file is present can never be
  opened, so a new key is made and the database is treated as a copy (the old
  identity is lost, by design); and nothing was run on a real Keystore,
  Keychain, backup or transfer (see "Not yet run").
- *Desktop* has no guard against two windows opening one database (Q-72);
  desktop is not a shipped target.
- *The Home Assistant add-on* can now write to Home Assistant's configuration
  folder and its token files are readable by anything that can read that folder
  (File editor, Samba, SSH add-ons, backups); the server run on its own still
  prints a registration token it makes; Supervisor's handling of the new
  mapping is unverified (Q-67). A person with a proxy who leaves `behind_proxy`
  off shares limits across the household.
- *Build pipeline.* Nothing in CI has run on GitHub with the new pins; `deny-app`
  may be red at first; branch and tag protection and release signing are not set
  up (Q-62, Q-65); the library repository's publish job runs build code while
  holding a write token (CI-3, Q-64); Docker base images are by tag, Gradle
  dependency verification does not exist, and Python tools' own dependencies
  are unpinned.
