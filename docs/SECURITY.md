# Security: sync and encryption

Status: Phase 6, 2026-11-28; Housewright hosting added in Phase 11 (2026-11-28, not yet independently reviewed); report and job links added in Phase 12
(2026-11-28, not yet independently reviewed); revised the same day after the independent
review ([security-reviews/2026-11-28-phase6-review.md](security-reviews/2026-11-28-phase6-review.md)). Written for the owner first (plain language),
then for a reviewer (exact constructions and byte layouts). Decisions are
D-89 to D-98 in [DECISIONS.md](DECISIONS.md). Code: `crates/crypto` (every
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

## Threat model

| Who | Can | Cannot (by design) |
|---|---|---|
| Server operator, or anyone who copies the server's disk | see the metadata above; delete or withhold data, including hiding a new device list from every device at once (denial of service, and delayed removals); replay old data it holds; make chosen devices refuse a batch by lying about receive times | read any household content; change content undetected; add a device to a household; impersonate a device; make devices accept an operation from outside the household, or a second batch under a device's used number; move data between households or key epochs |
| Network attacker (no TLS, or broken TLS) | the same as the operator, plus see who talks to which server | the same as the operator: TLS protects metadata only, the content is end-to-end encrypted anyway |
| Someone who sees the pairing code (a photo of the QR) | try to join in the ten minutes before the real device | join unnoticed: the safety number would not match (see "Pairing") |
| A removed member | keep what was already on their device; with the help of the server operator, read what other devices still seal under the old key while the server hides the removal from all of them (D-103) | read anything sealed after the other devices know of the removal; push or pull through the server; inject batches through a colluding server (refused by every device, D-99) |
| A household member | read everything (they hold the household key); write changes in their own name, including edits and deletes of shared things (a delete is permanent on every device; only a backup brings it back) | add or remove devices; write changes, or records ("done by"), in another member's name; replace another member's records (all refused by every device, D-104) |
| Whoever controls the Home Assistant machine (Phase 7) | read the bridge's whole copy, sensitive values included, from its database; with the bridge's API token, mark tasks done, snooze them, add readings, events and things (in the bridge's name, labelled "via Home Assistant") | act as an owner (the bridge is a member); add or remove devices; write in another member's name (`done_by` is only a label); anything after the bridge is removed |
| A program on the Home Assistant machine without the bridge's token | reach `/api/v1/health` | read or change anything (every other route needs the token, compared in constant time); a web page in a browser cannot read answers (no CORS) |
| A thief with an unlocked device | read everything on it; act as that device until it is removed; if an owner's: add devices, remove members' devices (everyone is told) | remove the owner's other devices or replace the recovery key without the paper (D-101); anything after removal |
| A thief with the recovery key paper and the server address | read everything; add a device as owner; with that device and the paper, remove the owner's devices and replace the key, i.e. take the household over | do it unseen: every remaining device is told; nothing, if the owner replaced the key first |

Out of scope for Phase 6: a compromised device operating system, attacks
on the app's update channel, side channels on the device, and a server that
equivocates (shows different devices different histories; see "Known
weaknesses").

## Design for a reviewer

All primitives come from mainstream RustCrypto and dalek crates; no
primitive is home-made. Versions as locked on 2026-11-28:

| Crate | Version | Used for |
|---|---|---|
| `ed25519-dalek` | 3.0.0 | Ed25519 signatures (`verify_strict` everywhere) |
| `hpke` (rust-hpke) | 0.15.2 | RFC 9180 HPKE, base mode, DHKEM(X25519, HKDF-SHA256), HKDF-SHA256, ChaCha20-Poly1305 |
| `x25519-dalek` / `curve25519-dalek` | 3.0.0 / 5.0.0 | inside `hpke` and `ed25519-dalek` |
| `chacha20poly1305` | 0.11.0 | XChaCha20-Poly1305 |
| `hkdf` | 0.13.0 | HKDF-SHA256 |
| `hmac` | 0.13.0 | HMAC-SHA256 |
| `sha2` | 0.11.2 | SHA-256 |
| `zeroize` | 1.9 | wiping secrets from memory |
| `getrandom` | 0.4.3 | the operating system's random number generator (Web Crypto `getRandomValues` in the browser) |

Earlier versions of the dalek crates and of `chacha20poly1305` were audited
(Quarkslab 2019 for curve25519-dalek/ed25519-dalek; NCC Group 2020 for the
RustCrypto AEADs); the exact versions above have not been separately
audited, and `hpke` has had no published audit (it is tested against the
RFC 9180 vectors). A reviewer should treat "audited" as "audited family".

### Encodings used everywhere

- `transcript(label, parts…)` = `u32be(len(label)) ‖ label ‖ u32be(len(p1)) ‖ p1 ‖ …`.
  Every signature input and every AEAD associated data is a transcript with
  its own label (`housewright/v1/...`), so no two contexts can collide.
- Binary values in JSON are base64url without padding; ids are lowercase hex.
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
per number) while the missing numbers are fetched by device and number; a
second, different batch under a number already used is refused (counted as
tampering). A removed device's batches are held (signed by it, at most four
candidates per number, within its recorded count) until the chain ending
at the `last_hash` recorded in the roster is present, then applied in
order; anything else from it is refused.

The founding device's exception to rule 5 covers exactly the batches the
genesis roster commits to (their number and the last one's hash, D-110),
sealed at setup.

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
read (from a newer app) is kept and retried after an update, never
dropped.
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
  recovery identity listed in the previous version; entries never change;
  removals are permanent and carry `last_seq`; a removed id can never be
  re-added; any removal forces `epoch + 1`; there is always at least one
  owner device and exactly one recovery identity.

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
(token buckets in memory: 30 per minute for pairing, 5 per hour for new
households, 10 per minute for recovery lookups). Bodies are limited to 4 MB
(26 MB for files). CORS allows any origin: there are no cookies or ambient
credentials to protect.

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

The device secret and the key chain are stored in the app's database
(`sync_state` table), in the app's private storage: Android's app data
folder, the browser's origin-private file system. The household's data sits
in the same database unencrypted (as since Phase 1), so wrapping the keys
alone would not protect the data from someone who can read the folder.
**TODO:** wrap the device secret with an Android Keystore key (and on the
web, a non-extractable WebCrypto key in IndexedDB). On the web this gives
little: whoever can run script in the page's origin can use the key.
Secrets are wiped from memory (`zeroize`) when dropped; JSON and HTTP
buffers holding plaintext operations are not all wiped.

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

### Size limits (D-100)

The server refuses a batch over 1 MiB of ciphertext; clients keep batches
under 512 KiB and keep a single change too large to send on the device
(said plainly). Pull pages stop at 8 MB; a client that cannot read a page
asks for fewer batches, down to one; a stored batch over the limit is
skipped and counted, never fetched forever. Each household has a storage
quota (2 GB by default) and, by default, a registration token is needed to
create a household (D-105).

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
token is 32 random bytes in Base32 in `api-token` (mode 0600) or
`HW_BRIDGE_TOKEN`, and both sides are hashed with SHA-256 before a
constant-time comparison, so neither length nor content leaks through
timing. No CORS headers are sent. Bodies are limited to 256 KB and inputs
with unknown fields are refused. Answers are built field by field
(`crates/bridge/src/dto.rs`): no serial numbers, custom fields, notes,
costs, contacts, facts, locations or attachments ever, and items marked
sensitive (with their tasks) are left out entirely and cannot be found by
name. Errors only repeat what was asked. `crates/bridge/tests/api.rs`
checks the token on every route and that no sensitive value from a demo
household (with sensitive serials, a sensitive item, a code and a contact)
appears in any answer; the integration's diagnostics redact the token,
the address and every name.

What Home Assistant then holds: task titles and states, due dates,
things' names, make and model, rooms, people's names, and the token in its
config entry (Home Assistant's `.storage`, readable by anyone who controls
Home Assistant, who could read the bridge's database anyway).

Not built: TLS for the local API (it is meant for one machine or the
add-on network), per-route scopes for the token, rate limiting, and
rotating the token from Home Assistant (delete `api-token` and restart).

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
(D-145). What this does not protect against: someone who controls the
library repository (or GitHub) can publish a well-formed bundle with
misleading facts or links to pages on a brand's real domains, or change
a brand's listed domains. Signing releases with a key kept offline is
proposed (Q-24); until then automatic checks stay off by default.

**Saving a manual downloads from the manufacturer only, and only on a
tap.** On Android and desktop, "Save the official manual to this thing"
fetches one of the thing's family's `manual-pdf` links. The core first
checks the link is one of that family's (never a URL from anywhere
else), then the native shell downloads it hop by hop: every hop and
redirect must be https on the brand's own domains (at most 5 redirects;
a redirect anywhere else is refused before it is followed), at most
25 MB, and the answer must begin `%PDF` and not be labelled as another
type. The request is the URL, `Accept: application/pdf` and the user agent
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
photos the household picked. A photo marked sensitive, or of a thing marked
sensitive (or of a sensitive home fact), never goes in; for a thing marked
sensitive the link does not name it, say where it is, or list its parts,
and its steps start unticked (D-192, D-193). The task's own title is always
shown, and the steps if ticked, so a task named after something private
says so: the job-link screen warns about this and suggests renaming the
task. Nothing else about the
household is reachable from a link.
Stop a leaked link from Home, Report and job links.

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
S            = 32 random bytes (the link secret). The link is
               https://<server>/l/#<base64url(S)>
link_id      = SHA-256(T("housewright/v1/link/id", S))[0..16]
k(label)     = HKDF-SHA256(ikm = S, salt = link_id, info = label), 32 bytes
server_token = k("housewright/v1/link/server-token")
content_key  = k("housewright/v1/link/content")
auth_key     = k("housewright/v1/link/auth")

manifest wire  = "HWM1" ‖ n(12) ‖ AES-256-GCM(content_key, n, JSON,
                 aad = T("housewright/v1/link/manifest", link_id))

(d, pk)      = a P-256 key pair per link, made on the household device;
               pk (65-byte uncompressed point) travels inside the manifest;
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
                  contact_pref, photos: [base64 JPEG], done, reply: base64url(R)}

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

**What each party holds.**

| | S | d | R | server_token | report_token |
|---|---|---|---|---|---|
| Household devices (in E2E-encrypted, synced data; marked sensitive) | yes | yes | yes, per report | derivable | derivable |
| The link page (tenant or contractor) | yes (fragment) | no | own reports only | derivable | own reports only |
| The sync server | no | no | no | SHA-256 only | SHA-256 only |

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

**Known weaknesses of the link design.**

- *A link is a bearer capability.* Whoever has it can send reports until
  it is stopped or expires; the page cannot tell a tenant from someone who
  photographed the QR code on the fridge.
- *The server can withhold or delay.* It can hide reports from the
  household, hide replies from the sender, or refuse a link; it cannot
  read, forge or alter them. It can also ignore a "stop", in which case the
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
- *Bodies on the household routes* (signed requests) are read before the
  signature is checked, up to the route's limit, as for all sync routes;
  the public submit route reads the body only after the token and the rate
  limit.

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
| Daily counters (codes sent per address, as a hash; service totals) | Abuse limits | 2 days |
| **Only if switched on:** reminder addresses and phone numbers, due times of the person's upcoming reminders, and task titles where the person ticked "include titles" | Sending the reminders | Until sent (plus a week), or until the extra is turned off |
| **Only when used:** the one label photo sent to AI label reading | Reading it | Not stored; passed to Anthropic and dropped |
| Internet addresses | Rate limits | Not stored (minutes, in memory) |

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
claim_hash = ? AND space IS NULL`) and undoes it if creating fails.

*Sign-in (D-212).* Start: per-address bucket (5, then 1 per 2 minutes)
and per-mailbox bucket keyed by `"e:" + sha256(email)` (3 an hour); the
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

*Billing webhooks (Paddle).* `Paddle-Signature: ts=..;h1=..` is
HMAC-SHA256 over `ts:body` with the webhook secret, compared in constant
time, any of several `h1`; `|now - ts| <= 5 minutes` (a captured
delivery cannot be replayed later). Then, in one transaction, the event
id is inserted into `webhook_events` (a resent event changes nothing),
and subscription events older than the newest applied one are ignored
(out-of-order delivery cannot undo a newer state). The household comes
from the server's own records, never the event's custom data: the one
already holding the subscription, else the one whose server-created
checkout (by transaction id) started it. The plan is granted only for
exactly one plan price, blocks only for the block price, top-ups only for
a top-up checkout the server made; `trialing` is not paid; a second or
orphaned subscription is cancelled; anything else is ignored and written
to `billing_flags` (D-223).

*Read-only (D-209).* `write_check` refuses pushes, file uploads, link
creation, link updates and replies with `403 read_only`; pulls, file
downloads, roster changes (removing a device), invitations, extras off,
destination removal and the archive keep working. Quotas come from the
plan (`quota_for`), inside the same lock as the existing atomic quota
check.

*Deletion.* `purge_space` deletes the space's rows from every table in
one transaction, removes `blobs/<space>/`, checkpoints; the plan row is
kept as `deleted` with its space cleared; extras, usage and top-ups go.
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
every name before writing a file.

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

### Known weaknesses and open questions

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
  platform's viewer (Android keeps it in the app's cache until the next
  shared file replaces it; the browser in a blob URL until the tab closes).
- **Dependency advisories**: `cargo deny check` passes except two
  denial-of-service advisories in quick-xml 0.38 (RUSTSEC-2026-0194, -0195),
  reached only through Typst's bibliography code, which the binder never
  uses on outside input; ignored with that reason in `deny.toml` until
  Typst upgrades.
- **Server robustness**: SQLite sits behind one lock; heavy handlers run
  on blocking threads and files are streamed, but a very busy server would
  want a connection pool.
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
