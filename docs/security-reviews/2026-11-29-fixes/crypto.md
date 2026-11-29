# Crypto fixes, 2026-11-29 (branch `sec/crypto`, from main 2083c66)

Findings CR-1, CR-4, CR-5, CR-6 and CR-7 of the crypto review. CR-2, CR-3
and CR-9 (link manifest, page release) are left to a later stream. Only
`crates/crypto` and the root `Cargo.lock` changed.

Each finding was confirmed by a test that failed on 2083c66 before the fix
and passes after it.

## CR-1 (High): a repeated removal record froze the roster

Confirmed: version k+1 could carry a second, different `RemovedEntry` for a
device removed in version k, and every later version then failed.

What changed (`roster.rs`):

- `check_devices` (used by both `verify_genesis` and `verify_next`) now
  requires `removed` to be strictly sorted by device id, so no device can
  appear twice.
- `verify_next` also requires the new `removed` list to be exactly the
  previous one plus the devices removed in this version (belt and braces:
  the old list has no repeats, and nothing extra may be added).

Behaviour others will notice: a roster version whose `removed` list is not
sorted by device id is now refused. Honest code always calls
`RosterBody::sort` before signing (`crates/sync/src/client.rs` setup,
`remove_device`, recovery-key replacement; the sync tests too), and that
sort orders `removed` by device id, so no honest roster is affected. The
server calls the same `verify_next`, so it now answers a repeated removal
with its usual refusal.

Not done: the finding also suggests a server-level test (posting the bad
version gives 400). That belongs in `crates/sync/tests` or `crates/server`,
outside this stream's files.

Tests: `roster::tests::a_repeated_removal_is_refused`,
`roster::tests::honest_removals_still_verify`.

## CR-4 (Low): an unneeded co-signature changed a version's hash

Confirmed: `cosig` is part of `SignedRoster::hash()` but was only checked
when the version removed an owner device or the recovery identity, and
never in genesis.

What changed: `verify_genesis` refuses any `cosig`; `verify_next` refuses a
`cosig` unless the version removes an owner device or the recovery
identity (where it is still required and checked as before).

Callers checked: `client.rs` attaches a co-signature only when removing an
owner's device and when replacing the recovery key (which removes the old
recovery identity); both need one. Genesis and restores never co-sign.
`crates/sync/tests/verify2.rs` co-signs the removal of Ana's tablet, which
is an owner device (paired as `MyDevice` by an owner).

Test: `roster::tests::an_unneeded_cosignature_is_refused`.

## CR-5 (Low): lax hex decoding

Confirmed: `u8::from_str_radix` takes uppercase and a leading `+`, so
`"+a"`, `"0A"` and `"0a"` all decoded to the same byte.

What changed (`encoding.rs`): `unhex` accepts only `0-9a-f`, so each byte
string has one spelling. Everything in the crate decodes through it
(`unhex_array`, device and household ids, batch id and `prev`, link ids,
request nonces, page release keys). A new `is_hex(s, n)` is used for the
roster's `last_hash` (previously `is_ascii_hexdigit`, which took uppercase)
and, new, for the genesis `history_head` when present (previously not
checked at all).

Behaviour others will notice:

- `housewright_crypto::encoding::unhex` is also used by
  `crates/server/src/hosted/providers.rs` (webhook `h1=` signature). It now
  refuses uppercase hex there. Payment providers send lowercase hex, so this
  should not matter, but it is a behaviour change in another crate.
- `page.rs` still compares a release's `key` with the trusted list ignoring
  case, but then decodes it strictly, so an uppercase key is now refused.
  The signer writes lowercase. Left as it is because page release is
  another stream's work (CR-9).
- Outside this crate, `crates/sync/src/links.rs:102` checks a link id with
  `is_ascii_hexdigit` (takes uppercase). Not changed (not this stream's
  file); the id is then decoded by `id16`, which now refuses uppercase.

Tests: `encoding::tests::hex_is_strict_lowercase`,
`keys::tests::ids_are_strict_lowercase_hex`,
`batch::tests::tampering_is_rejected` (extended: a respelled `prev` or
batch id fails `verify_batch`),
`roster::tests::roster_hashes_are_strict_lowercase_hex`.

## CR-6 (Low): recovery key parsing could panic

Confirmed: 30 letters + an en dash + 3 letters is 36 bytes, and
`split_at(32)` panicked inside the dash.

What changed: `RecoveryKey::parse` refuses any non-ASCII character left
after removing separators, before splitting. A new
`encoding::is_code_separator` treats whitespace, `-` and the dashes phones
and word processors substitute for it (U+2010 to U+2015, U+2212 minus,
U+FF0D full-width hyphen) as separators. `unbase32` (pairing codes) uses
the same helper, so those codes accept the same dashes.

Design decision: these dashes are read as separators rather than refused,
because a person copying the key from a document or a phone note will get
them without noticing.

Test: `recovery::tests::non_ascii_input_is_refused_or_read_as_a_dash`.

## CR-7 (Info): zeroize and constant-time gaps

- `KeyChain::rotated` now allocates the final size once instead of cloning
  then pushing (which reallocated and freed the old buffer unwiped). Test
  `keys::tests::rotating_does_not_reallocate` (fails with the old code:
  capacity 4 for 2 keys).
- `derive_key` now runs HKDF's extract itself and wipes the returned
  pseudorandom key. The HMAC state that holds it inside `Hkdf` is wiped on
  drop by turning on the existing `zeroize` features of `sha2` and `hmac`
  in `crates/crypto/Cargo.toml`. No new crate; `Cargo.lock` only gains a
  `zeroize` dependency edge for `block-buffer` and `digest`. Because Cargo
  unifies features, this also applies to every other user of `sha2` in the
  workspace (harmless: a little extra work on drop). Test (compile-time):
  `primitives::tests::hkdf_state_wipes_itself`.
- `HouseholdKey` equality is now constant time (`subtle`, already a
  dependency). There was no known oracle; this only removes the question.

Left undone: inside `hkdf::expand` the crate keeps short-lived copies of
each output block on the stack (`prev`/`output`), which it does not wipe.
For our single 32-byte block that copy is the output key itself, already
returned in a `Zeroizing`. Wiping it would mean writing our own HKDF over
HMAC, which this crate avoids (it calls audited crates, it does not
re-implement primitives).

## Verification

See the stream's report for the exact commands and results
(`cargo test -p housewright-crypto`, `cargo test -p housewright-sync`,
clippy, rustfmt).
