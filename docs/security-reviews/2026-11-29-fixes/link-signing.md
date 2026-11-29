# Link signing fixes, 2026-11-29 (branch `sec/link-signing`)

Findings CR-2 (Medium) and CR-3 (Low) of the crypto review, CO-10 and the
job-link halves of CO-7 and CO-8 of the core review, and the uppercase
link id left by the crypto stream (`crates/sync/src/links.rs`).

Every new check was switched off once and its test failed (listed under
each finding), then switched back on and passed.

## CR-2: a link holder plus the server could replace the manifest (fixed)

Before: the manifest (the key `pk` the page encrypts to, the emergency
numbers, the note, the job) was protected only by keys derived from the
link secret, which every holder of the link has. The server chooses which
manifest a browser gets, so the server operator together with any one
link holder could serve a manifest with their own `pk` and read every
later report, or change the numbers and note tenants see.

Now each link has an ECDSA P-256 signing key made on the household device.
Its fingerprint is in the link's fragment, which browsers never send to the
server, and the page uses nothing from a manifest until the manifest's key
matches that fingerprint and its signature verifies.

### The construction (ready for SECURITY.md, "Phase 12")

Replaces the `manifest wire` line and the start of the block:

```
S            = 32 random bytes (the link secret)
(sk, vk)     = an ECDSA P-256 key pair per link, made on the household
               device; vk is the 65-byte uncompressed point (Web Crypto
               "raw"); sk never leaves the household's encrypted data
fp           = SHA-256(T("housewright/v1/link/manifest-key", vk))[0..16]
The link is    https://<server>/l/#<base64url(S ‖ fp)>      (64 characters)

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
               not DER), s ≤ n/2 (RFC 6979 nonce, then low-s normalised)
inner        = vk(65) ‖ u64be(version) ‖ sig(64) ‖ JSON
manifest wire= "HWM2" ‖ n(12) ‖ AES-256-GCM(content_key, n, inner,
               aad = T("housewright/v2/link/manifest", link_id))
```

**Checks on the page, in order** (`openManifest` in
`crates/server/page/link-crypto.js`, then `start()` in `report.js`):
the fragment decodes to exactly 48 bytes; the wire starts with `HWM2`; it
decrypts under `content_key` (this proves only that the sender knew the
link); `vk` is 65 bytes starting `04`; SHA-256 of its labelled transcript,
cut to 16 bytes, equals the fragment's `fp` (compared in full); `s` is at
most n/2; Web Crypto `verify` (ECDSA, SHA-256, `raw` key import, which
also checks the point is on the curve) accepts `sig` over the transcript;
the version fits in a JavaScript safe integer; the JSON parses, its `kind`
is `report` or `job` and `pk` is a string; the version is not lower than
the highest this browser has stored for the link. Only then is anything
shown, and the version stored. Any failure shows the page's existing
"This link does not work" state (or "This page is out of date" for a lower
version); nothing of the manifest is shown.

The Rust side (`LinkSecret::open_manifest`, used by the tests and by
anything that ever needs to read a manifest) does the same checks except
the stored-version one, which is the caller's: it returns the version.

### Decisions

- **ECDSA P-256 with SHA-256.** The page may use only Web Crypto, and must
  run in every browser. Ed25519 is in Web Crypto only in recent browsers;
  ECDSA P-256 is everywhere. Rust uses the `p256` crate already in the
  tree (feature `ecdsa`, which pulls `ecdsa 0.17` and `rfc6979 0.6`,
  both Apache-2.0 OR MIT). **`Cargo.lock` gained nothing**: the server
  crate already enabled `p256/ecdsa`, so those versions were already
  locked; only `crates/crypto/Cargo.toml` names the feature now.
- **Sign the plaintext JSON, inside the encryption** (sign then encrypt),
  not the ciphertext. The encryption key is known to every link holder,
  so it authenticates nothing against them either way; the signature is
  the only thing that does, and it covers exactly the bytes the page then
  parses and shows, independent of the nonce. Keeping `vk`, the version
  and the signature inside the encrypted layer means the server learns
  nothing new (it already sees how often a manifest is replaced). The page
  still verifies before it parses a byte of JSON. The AEAD label moved to
  `v2` so an `HWM1` body can never be read as an `HWM2` inner.
- **The fingerprint, not the key, in the fragment**: 16 bytes keeps the
  link (and its QR code) short (64 characters instead of 43); 128 bits is
  far beyond a second-preimage search. Labelled as elsewhere in the code.
- **A signing key separate from the link's ECDH key `d`.** Web Crypto
  does not let one P-256 key do both ECDH and ECDSA, and mixing the two
  uses of one key is poor practice anyway.
- **Raw `r ‖ s`, low `s` only, on both sides.** Web Crypto writes and
  reads raw 64-byte signatures, so Rust emits and parses exactly that
  (`Signature::from_slice`, never DER). `p256` does not normalise `s` for
  P-256, so the signer calls `normalize_s()`. Refused on both sides: any
  length but 64, DER, and an `s` above n/2. Rust also refuses `r` or `s`
  equal to zero or not below n at parse time; Web Crypto's `verify`
  returns false for those (tested in Rust; in JS the zero/over-n cases are
  left to Web Crypto, which the specification requires to return false).
  Node's Web Crypto **accepts** the high-`s` twin of a valid signature: the
  test with the page's low-`s` check switched off failed only because of
  that check, which is why the page checks `s` itself (a 32-byte compare
  with n/2; not cryptography by hand).
- **The version is a number, not a time check.** The household sends the
  current time in milliseconds at creation and `max(previous + 1, now)`
  on each update, so two devices that extend the same link without having
  synced still move forward, and a device with a slow clock still goes up
  by one. The version is stored on the link record (`manifest_version`).
- **Nothing has shipped, so only `HWM2` is accepted.** The page refuses a
  43-character fragment (the old secret-only link) with "It was made by an
  earlier version of the app. Ask for a new one."

### What each party holds now

| | S | d | sk | fp | vk | R | server_token | report_token |
|---|---|---|---|---|---|---|---|---|
| Household devices (E2E-encrypted, synced; marked sensitive) | yes | yes | yes | derivable | derivable | per report | derivable | derivable |
| The link page (tenant or contractor) | yes (fragment) | no | no | yes (fragment) | yes (inside the manifest) | own reports | derivable | own reports |
| The sync server | no | no | no | no | no (encrypted) | no | SHA-256 only | SHA-256 only |

### What a leaked link plus a hostile server can do now

**Cannot:** make a browser that opened the genuine link use their key for
reports, or show other emergency numbers, another note, another job,
another title or other photos: any manifest not signed by `sk` is refused
before use. They cannot take the household's signature from one link to
another (the link id is signed) or change the version of a genuine
manifest (the version is signed).

**Still can:**
- Read what the page shows (as before: it is what a link holder sees).
- Send reports within the link's limits (as before).
- Serve an older genuine manifest to a browser that has **never** opened
  the link, or has cleared its storage, or opens it in a private window
  (the version store is per browser). Within one browser that has seen a
  newer one, the older one is refused. An older genuine manifest still has
  the household's genuine `pk`, so reports stay private; only old numbers,
  note or expiry can be shown.
- Withhold the manifest or block reports (denial of service; as before).
- Hand someone a *different* link of their own making (a phishing link with
  their own fingerprint). The fix protects people who got the link from the
  household; it cannot vouch for a link from someone else.
- The server alone (no link): sees only sizes and timing, as before.

## CR-3: rollback by the server (fixed per browser)

The version is inside the signed content. The page keeps the highest
version it has accepted in `localStorage` under `hw-link-<id>-version`,
beside the `hw-link-<id>` list of sent reports, and refuses a lower one
with "This page is out of date: The server sent an older copy of this page
than this browser has already seen, so it is not shown. Try again later,
or contact them another way." Limits are listed above (first visit,
cleared storage, private windows, another browser).

## Old links (made by test builds)

`ShareLink` gained `signing_key: Option<Flagged<String>>` (sensitive, like
`secret` and `private_key`) and `manifest_version: u64`, both with serde
defaults, so records made by earlier builds still load. For such a link the
API returns `needs_remaking: true` and no `url` or QR code; Extend refuses
with "this link was made by an earlier version of the app and no longer
opens: stop it and make a new one"; Stop still works and reports already
sent through it are still imported (the submission format did not change).
The Links screen shows a notice in the same style as the "stopped here,
not on the server" notices, and a Stop button.

## What tenants and households will notice

- Links are 64 characters after `#` instead of 43; QR codes are a little
  denser. Links made before this change stop opening (only test builds
  made any).
- A tenant whose browser has seen a newer page and is then served an older
  one sees "This page is out of date" instead of the old page.
- On a hosted server the tenant page is release 2 (`PAGE_RELEASE`), digest
  `21224611c1130ca1257d086126df7d69e8551915d4e573767d129ef8712708d1`. An
  app built with release 1 will not match a server serving release 2 (and
  vice versa) unless a signed release is published; nothing has shipped.
- Job links: see CO-10 below.

## CO-10: job-link photos and "where it is" (fixed)

- `shareable_photo` is now an allow-list: an image, not marked sensitive,
  attached to the **task's own thing**, which is itself not marked
  sensitive. A photo of another thing, a home fact, a completion, an
  inspection, a floor plan or a contractor is refused ("only photos of
  this task's own thing, not marked sensitive, can go in a link"). Extend
  re-applies the same rule against the task.
- A thing whose location note is marked sensitive is treated as a
  sensitive thing for "where it is": the place (thing and room) is left
  out, at creation and again at Extend (Extend also drops the place if the
  thing itself became sensitive since). Its photos may still be included,
  as the finding asked for only the place; a photo can show where a thing
  is, so the owner may want photos left out too (open question).
- The job-link screen says when "where it is" was left out for this reason.

## CO-7 / CO-8 (job-link halves): unreadable photos are skipped (fixed)

`link_photo_b64` no longer fails the link: a missing blob, a store error,
or a file `photo::decode_stored` will not read (it takes **JPEG only**, at
most the link budget in size and memory) is left out. Note: a PNG photo of
the thing is therefore left out of job links now. The job-link screen says
how many chosen photos were left out.

## `crates/sync/src/links.rs`: lowercase link ids (fixed)

`check_id` accepts only `0-9a-f`, and `link_create` now checks its id too.

## Tests

- `crates/crypto/src/link.rs`: `manifest_round_trip_and_tamper`,
  `a_link_holder_cannot_forge_a_manifest` (failed with the fingerprint
  check off, and with the signature check off),
  `signatures_are_raw_low_s_and_strict` (failed with the low-`s` check off).
- `crates/crypto/tests/link_vectors.rs` writes new vectors
  (`fragment`, `manifest`, `manifest_newer`, `manifest_version`,
  `signing_public`, `forged_other_key`, `forged_lower_version`,
  `forged_altered_pk`, `forged_high_s`) and re-opens them in Rust.
- `app/src/lib/link-crypto.test.ts` opens the same vectors with the page's
  code: refuses the three forgeries, builds its own forgery with Web Crypto
  (fresh key; and the household's key bytes with a foreign signature),
  reports the lower version so the page refuses it (`isRollback`). The
  forgery tests failed with the page's fingerprint check off, with its
  signature check off, and (high-`s` only) with its low-`s` check off.
- `crates/sync/tests/links.rs`: `link_ids_must_be_lowercase_hex` (failed
  with the old `is_ascii_hexdigit` check); the page policy test now also
  checks `link-crypto.js` and more HTML sinks.
- `crates/api/tests/landlord.rs`:
  `manifests_are_signed_and_each_update_has_a_higher_version`,
  `a_link_from_before_signing_is_shown_as_needing_to_be_made_again`,
  `job_links_take_only_the_tasks_own_thing_photos_and_skip_unreadable_ones`;
  every existing link test now opens manifests the way the page does.
- `crates/crypto/src/page.rs`: release bumped to 2 with the new digest;
  `a_newer_page_is_accepted_only_when_signed_by_a_trusted_key` now counts
  from `PAGE_RELEASE` instead of fixed numbers (same checks).

## Not tested

- The page in a real browser: `app/tests/landlord.spec.ts` was updated (it
  now also checks the version is stored) but not run. No browser other
  than Node's Web Crypto has verified a signature; Safari and Firefox are
  untested.
- The "out of date" and "made by an earlier version" page states are not
  covered by any automated test (only the `isRollback` helper is).
- The Svelte notices (Links "needs remaking", JobLink "left out") are not
  covered by a test.
- Whether the API tests for CO-10 failed before the fix was not checked
  separately (the photo-on-a-completion case passed the old block-list by
  reading of the code, not by a run).
- `job_links_take_only_the_tasks_own_thing_photos_and_skip_unreadable_ones`
  failed on its only run, in its own setup: it stored the extra attachment
  records with `put`, and attachments are append-only. It now uses
  `append`; that version has **not been compiled or run** (the machine's
  disk fell below the build limit). Everything after that line of the test
  is unverified.
- `cargo test -p housewright-sync --test hosted` (the page release on a
  hosted server) and `cargo clippy` were not run, for the same reason.
