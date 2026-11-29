# Housewright crypto review (crates/crypto + crates/server/page/link-crypto.js, main @ 2083c66)

1 High, 1 Medium, 4 Low, 3 Info.

## CR-1 (High). A duplicate `removed` entry freezes the roster permanently
Where:
- crates/crypto/src/roster.rs:230-260: check_devices checks `devices` sorted+unique, never checks `removed`.
- roster.rs:323-342: `old` built with last-wins collect() into a BTreeMap; loop :328-332 compares each prev.removed entry with n.find_removed(id), which returns the first match (:202-204); loop :334-337 skips any entry whose id is already in `old`.
- roster.rs:362-387: removed_now leaves out ids already in `old`, so duplicates escape the co-signature rule and the "recovery identity may only add" rule.
- crates/server/src/handlers.rs:358 (verify_next) and :399-401 (removal_stale loop skips already-removed ids): server accepts.

Flaw: version k removed device A with A(last_seq 5). An owner signs k+1 with removed = [A(5), A(999, any 64-hex last_hash)], the extra copy after the original. verify_next(k, k+1) passes. For every k+2, prev.removed holds two different entries for A; line 328 needs n.find_removed(A) to equal both: impossible. Every successor fails ("a removal was undone or changed") on clients (client.rs:484, state.rs:180) and on the server.

Attack: thief with an unlocked owner phone, or hostile co-owner (no recovery paper needed): one signed POST /v1/s/{space}/roster. Needs one earlier removal in the chain (else first remove a member device, no cosig needed). Result: no further version can ever be appended; the stolen phone can never be removed, keys never rotate, it keeps reading; recovery-key replacement, adding devices, pairing, restoring all impossible. Only way out: a new household.

Fix: in check_devices require `removed` strictly sorted by device id (honest code already sorts: RosterBody::sort) so duplicates are impossible; in verify_next also require n.removed.len() == prev.removed.len() + newly_removed, and reject duplicate ids while building `old`.
Test: genesis -> v2 removes a member -> v3 = v2.successor with a second different RemovedEntry for the same id appended: verify_next(v2, v3) must be Err. Server test: posting v3 gives 400.

## CR-2 (Medium). The link manifest and its `pk` are authenticated only by the shared link secret
Where: crates/crypto/src/link.rs:115-136 (manifest key from link secret S; AAD binds only link id); crates/server/page/link-crypto.js:123-128 (openManifest), :143-156 (sealSubmission); crates/server/page/report.js:425, :177 (page encrypts to m.pk); crates/core/src/landlord.rs:314 (pk field).
Flaw: every link holder can derive content key + auth key from S. Server decides which manifest the page gets. Together (server operator + any link holder, or operator who photographs a QR) they can seal a manifest with pk = attacker's key (and change emergency numbers/note), read every later report incl. reply secret R, re-encrypt to the real pk with a valid tag and forward; household sees nothing. D-216 page-release check does not catch it (page JS unchanged).
Fix: anchor integrity in something holders cannot derive: 16-byte fingerprint of a household manifest-signing key (P-256 ECDSA, Web Crypto verifiable) in the link fragment; sign T("housewright/v1/link/manifest-sig", link_id, version, json); page checks fingerprint then signature before using pk/numbers/note. Minimal variant: fingerprint of pk alone in the fragment (confidentiality only). Bump to HWM2. Nothing shipped, so the format can change.
Test: vitest forge a manifest with the vector's S and a fresh key: openManifest must throw.

## CR-3 (Low). Server alone can roll back a link's manifest
link.rs:115-136: manifest AAD carries no version/time. Server serves an older stored manifest (old emergency numbers/note/steps). Fix: monotonic manifest version in AAD/signature (free with CR-2); page stores highest version seen per link and warns on lower.

## CR-4 (Low). Unchecked co-signature makes a roster version's hash malleable
roster.rs:176-186: hash() includes cosig. roster.rs:373-387: cosig verified only when an owner/recovery identity is removed; verify_genesis (:263-283) ignores it. crates/sync/src/client.rs:1209-1230: a claim with a different hash passing verify_next is treated as a fork, then pause_once(signer).
Attack (malicious server): attach 64 random bytes as cosig to version k for device A; A stores a different hash, can never verify k+1 (wedged); A's batches carry its copy of k: every other device sees a "verified fork" signed by an honest owner, pauses, tells the person to remove that owner's device. On genesis: pairing-offer hash and recovery anchor stop matching, pairing/restore fail.
Fix: require cosig absent unless the rule needs it, in verify_genesis and verify_next.
Test: v2 adds a member with cosig = Some([7;64]): verify_next Err. Same for genesis.

## CR-5 (Low). Lax hex decoder makes signed fields malleable
crates/crypto/src/encoding.rs:105-117: u8::from_str_radix accepts uppercase and a leading '+' ("+f" -> 0x0f; confirmed by rustc). batch.rs:239-256: AAD/signature use decoded batch_id and prev bytes, not the strings. client.rs:865, :983, :1020, :1090: chain checks compare the prev string. server handlers.rs:591: dedup by batch_id string. keys.rs:47: DeviceId/SpaceId parsing rejects uppercase but not '+'. roster.rs:316-318: last_hash allows uppercase.
Attack: server rewrites prev "0a.." to "+a.." or "0A..": signature and decryption pass, string check fails, honest batch counted as tampering and dropped.
Fix: strict [0-9a-f] decoder (or require hex(unhex(s)) == s) everywhere incl. last_hash and history_head.
Test: unhex("+f"), unhex("AB"), DeviceId "+0+1.." all Err; a batch with a changed prev fails verify_batch.

## CR-6 (Low). RecoveryKey::parse panics on some non-ASCII input
crates/crypto/src/recovery.rs:199-210: 36-char check counts bytes, then clean.split_at(32) splits at byte 32. Only whitespace and ASCII '-' filtered; en dash / U+2010 / U+2011 not. 30 key chars + "–" + "BBB" = 36 bytes, panics ("end byte index 32 is not a char boundary"). Crashes the restore path.
Fix: reject non-ASCII before splitting; treat common Unicode dashes as separators.
Test: parse("A"x30 + "–BBB") returns Err without panic; a key with en dashes parses.

## CR-7 (Info). Zeroize/constant-time gaps
keys.rs:331-335 KeyChain::rotated clones then pushes (realloc frees old buffer unwiped; use Vec::with_capacity(len+1)). primitives.rs:278-284 HKDF PRK not wiped. keys.rs:281, :387-391 HouseholdKey derived PartialEq (no oracle).

## CR-8 (Info). Rust-vs-JS decoder differences, none exploitable. Link crypto parity exact.

## CR-9 (Info). Page-release trust (matters once release keys exist)
page.rs:277-302: fresh install (min_release 0) accepts any signed release above PAGE_RELEASE incl. an old signed one later found vulnerable: add MIN_SIGNED_RELEASE floor or revoked-digest list. Only the CSP header is covered (Refresh, Link, Service-Worker-Allowed, Content-Type are not).

## Checked and solid
Transcripts, verify_strict everywhere, HPKE (all-zero DH rejected, info/aad binding), P-256 point parsing, AEAD nonce use, padding after auth, roster rules other than CR-1/CR-4, key chain lengths, recovery key, pairing commitment/safety number, signed request nonce storage, constant-time token compares, RNG on every target, panics (CR-6 only).
