# Device keys at rest (finding SH-1)

Branch `sec/device-keys`, from the integration branch with every other
security fix. Finding SH-1 (Medium) of the native shell review: with sync
on, the device's secret seeds and the household's key chain sat in plain
form in the app's database, and the database goes into Android cloud
backup and phone-to-phone transfer, `adb backup` (Android 8 to 11), iCloud
backup and unencrypted Finder backups.

Nothing here was run on a phone, an emulator or the iOS Simulator. Kotlin
and Swift were not compiled. What was compiled and run is listed at the end.

## 1. What in `sync_state` is secret (written down before coding)

`sync_state` (one key/value table, `crates/core/src/store.rs`) holds:

| Key | What | Secret? |
|---|---|---|
| `device_secret` | base64 of `DeviceSecret`: the device's signing seed and key-agreement seed | **yes**: whoever has it *is* this device |
| `chain` | base64 of `KeyChain`: every household key epoch | **yes**: reads everything the household syncs |
| `hosting:session` | JSON `{server, session, email}`: the hosting account's bearer session | **yes (capability)**: plan, billing portal, cancel, delete the account and with it the server's copy |
| `hosting:pending` | JSON `{server, email, signin, poll_secret}`: a hosting sign-in being finished | **yes (capability)**: finishing that sign-in |
| `config` | server, space id, device id, member id, role | no (identifiers; requests are signed) |
| `rosters` | the signed device list | no (public, signed) |
| `cursor`, `push_cursor`, `next_device_seq`, `acked_*`, `heads`, `own_head`, `status`, `seen:*`, `gaptop:*`, `adopt_household` | counters, hashes, ids, status | no |
| `sent:*`, `hist:*`, `held:*`, `gap:*` | saved batches | no: already sealed under the household keys |
| `unread:*` | opened batches the app could not read yet | household data (the same class as the rest of the database; Q-57), not a key |
| `hosting:plan`, `hosting:page_check`, `hosting:hosted:*`, `hosting:uploaded:*`, `hosting:page_min_release:*`, `hosting:consent:*` | cached plan, page check, flags, consents | no |

Pairing secrets (an open invitation, a join in progress) live only in
memory (`SyncClient.invite` / `.join`), never in `sync_state`. Report and
job link secrets live in synced data, not here (out of scope).

The four secret keys are `housewright_sync::SECRET_KEYS`.

## 2. Design as built (for SECURITY.md, "Keys at rest on the device (D-95)")

> **Keys at rest on the device (D-95, review SH-1).** The device secret,
> the key chain and the hosting sign-in are stored in the app's database
> (`sync_state`) sealed with XChaCha20-Poly1305 under a *device-local key*:
> `"hwdk1:" || base64(nonce(24) || ciphertext || tag)`, with associated
> data `transcript("housewright/sync-state/device-key/v1", [key name])`, so
> a sealed value cannot be moved to another key name. The device-local key
> is 32 random bytes that never leave the device and are never in a backup:
>
> - **Android**: wrapped by a non-exportable AES-256-GCM key in
>   AndroidKeyStore (StrongBox when the phone has it, otherwise the normal
>   Keystore; no user authentication, because "Done" on a reminder must
>   work while the phone is locked), the wrapped bytes in
>   `noBackupFilesDir`. The plugin's Kotlin unwraps it at start and hands
>   it to the core through the JNI bridge.
> - **iOS**: a Keychain generic-password item with
>   `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` (never synced to
>   iCloud Keychain, never restored onto another phone). The plugin's Swift
>   hands it to the core through the C bridge. The app's data folder is set
>   explicitly to "complete until first user authentication" (not
>   "complete", which would stop background work while the phone is locked).
> - **Desktop**: a 0600 file `housewright.key` beside the database. This is
>   not a backup defence (a desktop backup copies both); it keeps one code
>   path.
> - **Web build, Home Assistant bridge, CLI**: no device-local key; these
>   values are stored base64-encoded as before, protected only by the
>   platform's private storage. (In a browser, a key the page can use is a
>   key any script in the page's origin can use, so wrapping gives little.)
>
> The core never decides from the platform's silence. Three cases:
>
> 1. **The right key**: sealed values open; sync works as before.
> 2. **No key right now** (an Android Keystore failure; an iPhone woken in
>    the background before its first unlock; the bridge or CLI opening an
>    app's database): sealed values are left exactly as they are, sync does
>    not run, and the Sync screen says "Sync is paused on this device until
>    it can open its own secure key storage". When the key arrives (the next
>    reminder, the next return to the app), sync carries on.
> 3. **A key that does not open them** (the database came from a backup or
>    another phone): the household's data stays and works offline; the
>    sealed values and the sync settings are removed (as "stop syncing"
>    does, with `secure_delete` and the write-ahead log emptied), so the
>    copy keeps no identity and nothing half-works; the app says once, in
>    plain words, that this phone's copy came from a backup or another phone
>    and must be added as a new device.
>
> A platform makes a new key only when it knows it has none (Android: no
> wrapped file, or a wrapped file whose Keystore key does not exist; iOS:
> the Keychain answers "item not found"). Every other failure is "not now".
> A "not now" never replaces a key already given in the same process.
>
> Values written by earlier builds in plain form are sealed the first time
> the app opens with a device-local key, in one transaction with
> `secure_delete` on, and the write-ahead log is then checkpointed and
> truncated, so the plain bytes are gone from the file and its log.

## 3. What someone with a backup can and cannot do now

The phone's backup (Google, iCloud, `adb backup`, a Finder backup, a
phone-to-phone transfer) still holds the household's **data** (Q-57,
unchanged). With it, someone **can** read everything that was on the phone
when the backup was made. They **cannot**:

- act as the phone: the device secret in the backup is sealed under a key
  that stayed in the phone's Keystore or Keychain;
- read anything synced after the backup: the key chain is sealed the same
  way;
- use or cancel the hosting account: the hosting session is sealed too.

Not covered: a backup taken by an earlier build of the app (plain values).
None has shipped; development installs that synced before this change have
plain copies in any backup made before their first start with this build.

On Android, `noBackupFilesDir` is never backed up and Keystore keys never
leave the phone, so even a full file-level copy of the app's folder would
not carry a working key. On iOS, `ThisDeviceOnly` Keychain items are not
restored onto another phone (an encrypted backup restored onto the *same*
phone may bring the item back; then the same phone keeps its own identity,
which is correct).

## 4. What a person changing phones will see

1. They restore the new phone from a backup, or transfer from the old one.
2. They open Housewright. Everything is there: things, tasks, history,
   photos. Reminders work.
3. On Today, once: "This phone's copy came from a backup or another phone.
   Your home's records are all here. To sync again, add this phone as a new
   device from a phone that is already syncing." with **How** and **OK**.
   Settings › Sync shows the same line. Sync is off on this phone.
4. **How** opens Sync and devices, which says why (each phone's sync key
   stays on that phone) and the steps:
   1. If the old phone is lost or given away, remove it from the device list
      on a phone that is still syncing.
   2. A phone can only join when Housewright on it is empty; anything
      changed on this phone since the restore should be saved with a full
      backup first.
   3. Remove Housewright and install it again, choose "Join a household on
      another device", and add it from a phone that is already syncing; with
      no phone syncing any more, "Restore with a recovery key". Everything
      that was synced comes back.
5. The old phone (if kept) goes on syncing as itself; nothing on it changes.

Step 4.2/4.3 exist because joining (`join_start`) and restoring
(`restore`) refuse a device that already has a household. **Owner
question:** should a phone whose copy came from elsewhere be able to join
the household without being emptied first (keeping its records and
merging)? That needs a sync-protocol design of its own (re-pushing local
operations authored by other members is refused by every device, D-104),
so it was not attempted here.

## 5. Decisions and why

- **Seal in the sync crate, carry the key in the store.** `State::load`
  takes a `&Store` in about twenty places; the key travels with the store
  (`Store::set_device_key`, `DeviceKey::{NotUsed, NotNow, Key}`) so no
  signature changed. The store knows nothing about cryptography (core has
  no crypto dependency); the sealing is `crates/sync/src/state.rs`, using
  `housewright_crypto::primitives::{seal, open, transcript}`. No new
  dependency; the key bytes are wiped on drop with volatile writes (core
  has no `zeroize` dependency, and adding one was not needed).
- **Values sealed as text, per key name.** Each secret's stored text is
  sealed whole, with the key name in the associated data. The format
  prefix `hwdk1:` tells sealed from plain; plain values are still read, so
  the web build, the bridge and the CLI are unchanged.
- **The hosting session and a pending sign-in are sealed too.**
  `crates/api/src/hosting.rs` was touched for this (its `kv`/`put_kv`
  helpers route the two keys through `get_secret`/`put_secret`): one
  small change outside the listed files, because the brief asked for any
  session token in sync state. Sealed and not openable now reads as
  "signed out" and changes nothing. "Stop syncing" keeps the session as
  before (it copies the stored, sealed form).
- **Settling happens when the key is handed over**, not lazily on load.
  `Api::set_device_key` → `SyncClient::settle_device_key`: migrate plain
  values, or detect a copy. `State::load` itself never deletes anything; a
  sealed value it cannot open is `KeyWaiting` (no key) or `MovedCopy`
  (wrong key) as an error.
- **"Not now" is the default on phones.** The shell opens the core with
  `NotNow` on Android and iOS; the platform then hands the key through the
  native-only command `native_device_key`. The WebView's `api` command
  cannot send it (it goes to `Api::call`, which has no such command), so a
  script in the page cannot hand in a wrong key and make the core drop the
  identity. A later "not now" never replaces a key given earlier.
- **Only a definite "none" makes a new key** (Kotlin `DeviceKey.kt`, Swift
  `DeviceKeyRule` in RemindersCore). Android checks `isUserUnlocked` first,
  so a launch before the first unlock (when the file is not readable) is
  "not now". An Android wrapped file whose Keystore key is gone can never
  be opened, so it is replaced (and the core then treats the database as a
  copy): otherwise a restored file-level copy, or a Keystore wiped by the
  system, would wait for ever. A Keystore error, or a wrapped file that
  does not open with an existing Keystore key, is "not now".
- **A copy keeps nothing of the old identity.** Everything in `sync_state`
  goes except what "stop syncing" keeps (the hosting servers' page floor
  and hosted flags), plus a small note `moved_copy` (time, server) for the
  notice. The note is shown only while sync is off and is removed by "OK"
  (`sync_dismiss_notices`) or "stop syncing".
- **Not an error state.** `sync_status` gains `key_waiting` and
  `moved_copy {text, server, at}`; the Sync screen shows them as states;
  Today shows the copy notice once with How/OK; Settings shows a one-line
  status.
- **Desktop key file:** made only when missing (`create_new`, 0600,
  `fsync`). An unreadable or wrong-length file is "not now" and left as it
  is. `housewright_api::device_key_file`.
- **Home Assistant bridge and CLI: no key file.** It would be trivial (one
  call to `device_key_file`), but it gives no protection: the key file
  would sit in the same folder and the same Home Assistant backups as the
  database. It would only add a way to lose the bridge's pairing (a backup
  tool or a person dropping the file). They keep the plain form.
- **Web build: unchanged** (no device-local key), as SECURITY.md already
  explains.
- **iOS data protection** is set in code on the data folder and the
  database files (`NativeCore.protectDataFolder`), not through the
  `com.apple.developer.default-data-protection` entitlement, because the
  entitlement needs the Data Protection capability in the provisioning
  profile (an owner/signing step). New files take the folder's class.
- **Android backup rules** (`gen/android/app/src/main/res/xml/
  data_extraction_rules.xml` for API 31+, `backup_rules.xml` for API 23 to
  30, both named in the manifest): exclude `no_backup/` (the wrapped key;
  already never backed up, written down), `app_webview/`, `cache/`,
  `code_cache/`, and the per-install launch token preferences
  (`housewright_launch.xml`, SH-9, made again on a new phone). The database
  and `files/blobs/` stay in, as before.

## 6. Q-57 (the owner's call): excluding the household's data from backups

Not changed. To keep the database and the photos out of backups and
transfers, add to `<cloud-backup>` and `<device-transfer>` in
`data_extraction_rules.xml`, and to `backup_rules.xml`:

```xml
<exclude domain="file" path="housewright.db" />  <!-- also -wal, -shm -->
<exclude domain="file" path="blobs/" />
```

(`path="housewright.db"` with Auto Backup's file matching also needs the
`-wal`/`-shm` lines in practice.) On iOS the equivalent is
`isExcludedFromBackup = true` on the `Application Support/<bundle id>`
folder, set in `NativeCore.protectDataFolder`.

## 7. What was checked, and what was not

Run here (all passed):
- `cargo test -p housewright-sync --test device_keys --test sync` (7 + 11),
  `cargo test -p housewright-sync --lib` (6),
  `cargo test -p housewright-api --test device_keys --test sync` (4 + 5),
  `cargo test -p housewright-core --test store` (9).
- The project's "fails with the protection off" check: with sealing
  switched off in `seal_value`, 5 of the 7 sync tests fail (the two that
  pass test "stop syncing" and the no-key bridge path, which do not depend
  on sealing); with only the write-ahead-log scrub removed from the
  migration, the migration test fails ("the old plain device secret is
  still in the file").
- `the_native_key_argument_is_strict` caught a real mismatch: Kotlin and
  Swift write standard base64 with padding, the crypto crate's helper
  reads URL-safe without; the API now reads standard base64.
- `cargo clippy -p housewright-sync -p housewright-api -p housewright-core
  -- -D warnings` (without `--all-targets`, to save disk; the new sync
  test file was also linted with `--test device_keys`), `cargo fmt --check`
  (both workspaces).
- The shell: `cargo clippy --offline --target x86_64-linux-android
  --all-targets -- -D warnings` with the NDK's clang, clean. Not
  `--locked`: the shell's `Cargo.lock` on the integration branch is already
  stale (it lacks `zeroize`, `rfc6979`, `digest`, `sha2` entries for the
  RustCrypto crates another stream updated), unrelated to this change; the
  lock file was left as it was. This checks `android.rs` and the mobile
  branch of `core.rs`; `ios.rs` and the desktop branch of `core.rs` were
  not compiled (the desktop key file helper itself is tested in the API
  tests).
- Interface: `npx vitest run` (150 passed, two new in `Sync.test.ts`),
  `npm run check` (only the three expected `web/pkg` errors).

Rust tests (new):
- `crates/sync/tests/device_keys.rs`:
  `the_secrets_are_sealed_in_the_file_and_sync_works`,
  `the_right_key_opens_the_state_after_a_restart`,
  `a_copy_on_another_phone_keeps_the_data_and_no_identity`,
  `no_key_right_now_leaves_everything_alone` (both `NotNow` and the
  bridge/CLI's `NotUsed`),
  `plain_state_from_an_earlier_build_is_sealed_and_the_plain_copy_is_gone`,
  `stop_syncing_still_wipes_the_sealed_keys`,
  `without_a_device_key_the_bridge_and_cli_keep_working_as_before`.
- `crates/api/tests/device_keys.rs`:
  `a_copy_from_another_phone_says_so_plainly_and_keeps_the_records`,
  `no_key_right_now_pauses_sync_and_the_key_brings_it_back`,
  `the_native_key_argument_is_strict`,
  `the_desktop_key_file_is_made_once_and_never_replaced`.

Interface tests (new, `app/src/screens/Sync.test.ts`): the copy notice
and its OK; the "paused" line.

Swift (`RemindersCore`, run by CI's `swift test`, not here):
`DeviceKeyRuleTests`.

**Not compiled, not run anywhere:**
- All Kotlin: `DeviceKey.kt` (new), `NativeCore.kt`, `RemindersPlugin.kt`.
- All Swift: `NativeCore.swift` (`DeviceKeyStore`, `protectDataFolder`),
  `RemindersPlugin.swift`, `RemindersCore/DeviceKeyRule.swift` and its
  test.
- The Android backup rule XML and the manifest attributes (checked only by
  reading; the build's resource linking validates them).
- Real Keystore, StrongBox and Keychain behaviour; a real restore from a
  Google or iCloud backup; a real phone-to-phone transfer; a launch before
  first unlock.
