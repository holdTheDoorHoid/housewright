# App shell security fixes (branch `sec/app-shell`, from `sec/web-ui`)

Findings SH-2, SH-4 to SH-10, SH-13, SH-14, SH-16 of the native shell review
(main 2083c66). SH-1 and SH-3 belong to other streams; SH-11 and SH-12 are
release checks, listed at the end. Nothing here was run on a phone, an
emulator or the iOS Simulator. What was compiled and run is listed under
"What was checked" at the end.

## SH-2 and SH-5: only the shared folder is ever handed to another app

Confirmed: iOS `view_file`/`share_file` took any absolute path from the page;
Android's FileProvider listed the whole cache and the external storage root.

Changed:
- `save_for_viewer` (Rust) now returns the file's NAME, not its path. It
  takes the type too and gives an openable type its extension
  (`guards::shared_name`: ASCII letters, digits, `.`, `-`, `_`, never a
  leading dot, 120 characters at most; `receipt.html` handed over as
  `image/png` becomes `receipt.html.png`).
- `view_file` and `share_file` take `{ name, mime, title }`. Kotlin
  (`Guards.kt`, `SharedFiles`) and Swift (`RemindersCore`, `SharedFiles`)
  join the name onto their own `shared` folder, resolve links and refuse
  anything that is not a plain file directly inside it.
- Types: `share_file` takes pdf, jpeg, png, webp, csv, zip, text/plain or
  octet-stream, exactly as written; `view_file` only pdf, jpeg, png, webp,
  and only when the file name ends with that type's extension (Quick Look
  goes by the name, not the type, so this is what keeps a synced
  `page.html` claiming to be a PNG from being rendered as a web page).
- Android `file_paths.xml`: only `<cache-path name="shared" path="shared/"/>`.
- `app/src/lib/files.ts` passes `mime` to `save_for_viewer` and the name to
  the plugin.

Design decisions:
- The folder is computed natively, never taken from the page. Android:
  `cacheDir/shared` (Tauri's `app_cache_dir` on Android is `getCacheDir()`,
  checked in tauri 2.12.7's PathPlugin.kt). iOS: `Caches/<bundle id>/shared`,
  which is what Tauri's `app_cache_dir` gives (dirs' `cache_dir` is
  `$HOME/Library/Caches` on iOS, joined with the identifier
  `app.housewright`). If either ever moved, files would be refused
  ("That file cannot be opened."), not exposed.
- The extension is added in Rust, so the rule lives in Rust; the native
  side only refuses what Rust would never produce.

People will notice: nothing, except that a synced attachment whose name and
type disagree now opens with the type's extension added to its name.

## SH-4: shared files are cleared

Changed:
- Android: the folder is emptied when the plugin starts; on every return to
  the app, files written more than 2 minutes ago are deleted, and the folder
  is swept again 2 minutes later.
- iOS: emptied at start, on return to the foreground (unless Quick Look or
  the share sheet is still open), when Quick Look is dismissed and when the
  share sheet closes.
- Rust still empties the folder before writing a new file.

Design decision: Android has no "the viewer closed" signal, only "the app is
back", and some apps (Drive, Gmail) may still be reading the file just after
the person comes back. Deleting at once could break an upload, so there is a
2-minute grace (`SHARE_GRACE_MS`). iOS reports both closings, so it clears at
once.

## SH-6: the WebView stays on the app; links follow safeHref natively too

Confirmed: no navigation handler; native `open_link` let any http link out.

Changed:
- An inline Tauri plugin `navigation-guard` (`src/lib.rs`) with
  `guards::navigation_allowed`: `tauri://localhost` (Linux, macOS, iOS),
  `http://tauri.localhost` and `https://tauri.localhost` (Android, Windows;
  values from tauri 2.12.7 `manager/mod.rs`), with no port and no user name;
  `about:blank`; and the configured dev server only in debug builds
  (`cfg!(debug_assertions)`, compared by scheme, host and port). Everything
  else is refused and logged without the address.
- Kotlin `ExternalLinks.allowed` and Swift `Links.isAllowedExternal`: https
  (with a host), mailto, tel; plain http only to localhost, 127.0.0.1, ::1;
  never a user name or password. Kotlin parses with `java.net.URI`, which
  refuses anything RFC 3986 does not allow, before Android's lenient `Uri`.

People will notice: nothing. The interface already sent only such links.

## SH-7 (resolver part): the manual downloader only reaches public addresses

Changed (`src/guards.rs`, `src/lib.rs`): `ManualFetch` now uses a ureq agent
built with `Agent::with_parts` and a resolver `PublicOnly`:
- a link whose host is written as an IP address is refused;
- the name is looked up and only public addresses are kept; if none is left
  the download is refused ("that link points to a private or local network
  address, and manuals are only saved from public websites");
- refused: 0/8, 10/8, 127/8, 100.64/10 (carrier NAT), 169.254/16, 172.16/12,
  192.168/16, 192.0.0/24, documentation and benchmarking ranges, multicast
  and 240/4 and up; IPv6 ::, ::1, fc00::/7, fe80::/10, multicast, anything
  outside 2000::/3, Teredo, 2001:db8::/32. IPv6 forms that carry an IPv4
  address (mapped, NAT64 64:ff9b::/96, 6to4) are judged by that address.
- `.proxy(None)` on this agent, so the check sees the manufacturer's own
  address, not a proxy's.

Design decisions: ureq connects to exactly the addresses the resolver
returns, so a DNS answer that changes between check and connect (rebinding)
cannot get round it. NAT64 is judged by the embedded address because
IPv6-only mobile networks give every IPv4-only site such an address. A
desktop user behind an HTTP proxy can no longer save manuals through it.
The bundle-check part of SH-7 (crates/core) is another stream's.

## SH-8: secret screens are kept out of screenshots and the app switcher

Changed: plugin command `secure_screen { on }`.
- Android: `FLAG_SECURE` set or cleared on the activity window (blocks
  screenshots, screen recording, and shows a blank recents thumbnail).
- iOS: while on, a plain cover view is put over the window when the app
  resigns active and removed when it is active again, so the app-switcher
  snapshot shows the cover. iOS offers no way to block a screenshot.
- `app/src/lib/secure-screen.ts`: `holdSecureScreen()` counts holders and
  switches the protection off when the last one lets go; calls go out in
  order. Used in a Svelte `$effect` (so leaving the screen always releases)
  by: Sync (while the recovery key or a pairing code/QR is shown),
  JoinHousehold (the whole screen: a pairing code or recovery key is typed
  there), Thing, ThingEdit and Home (once a sensitive value is revealed;
  Thing and Home release when the values are hidden again).

People will notice: a screenshot on those screens is refused (Android) and
the app switcher shows a blank card for Housewright while one is open.

## SH-9: exported entry points

Changed:
- `BootReceiver` returns at once unless the action is one of the four in the
  manifest (all four are protected broadcasts only the system can send).
- `LaunchToken`: 32 random bytes made once per install, kept in the app's
  private preferences. `AlarmReceiver.launch()` adds it to the intents its
  notifications open; `RemindersPlugin.capture` honours `housewright_action`
  and `housewright_task` only when the token matches (constant-time
  compare), and removes all three extras either way.

People will notice: a notification posted by the previous version of the app
(before updating) opens the app on its home screen instead of the task. New
ones work as before. Sticker links (`housewright://item/<id>`) are public
by design and unchanged.

## SH-10: task hijacking and tapjacking

Changed: `android:taskAffinity=""` on MainActivity
(`gen/android/.../AndroidManifest.xml`); the plugin's `load(webView)` sets
`filterTouchesWhenObscured = true` on the WebView, so touches are dropped
while another app draws over it. People will notice: with a screen-dimming
or chat-head overlay on top, taps on Housewright do nothing until it is
moved away.

## SH-14: commands scoped

Done, because the set the interface needs can be shown: the only
`@tauri-apps/api` import in `app/src` is `invoke` from
`@tauri-apps/api/core` (files.ts, links.ts, library.ts, reminders.ts,
secure-screen.ts, api/tauri.ts); `checkPermissions`/`requestPermissions`
call the reminders plugin's own commands; nothing listens to Tauri events,
uses windows, paths, menus or drag regions, or calls `print()`. Tauri's own
injected scripts (tauri 2.12.7) call only `plugin:webview|print` (macOS/iOS
`window.print`, unused), the devtools toggle (debug), zoom hotkeys (off) and
window dragging (no drag regions).

Changed: `build.rs` declares an app manifest with the five app commands;
`capabilities/default.json` grants `allow-api`, `allow-api-upload`,
`allow-api-download`, `allow-save-for-viewer`, `allow-save-manual`,
`core:webview:allow-internal-toggle-devtools` (debug convenience only) and
`reminders:default`; `core:default` is gone. Tauri's build script checks
every identifier when the app is built. Risk: if something in Tauri itself
needs a core permission at run time that this reading missed, the symptom
is an error in the console naming the missing permission; adding it back is
one line. `freezePrototype` was not turned on (not asked; it can break
libraries, and needs a test run).

## SH-16: desktop database

Changed (`src/core.rs`, desktop Unix only): the database folder is set to
0700 and the database file is created (or tightened) as 0600 before SQLite
opens it; SQLite gives its -wal and -shm files the database's mode. Android
and iOS are untouched (their sandboxes already do this).
Not done: a single-instance guard. Two desktop windows of Housewright would
each open the same database; the core's one-`Store`-per-process rule does
not hold across processes. That needs `tauri-plugin-single-instance` (a new
dependency), so it is left as a question: desktop is not a shipped target
today.

## SH-13: a question for the owner (nothing changed)

Today a reminder shows its full text on the lock screen ("Change the furnace
filter", "Car registration renews Friday"). Anyone who picks up the phone
sees it without unlocking. Many people like that: it is the point of a
reminder. The alternative is to show only "Housewright: a reminder is due"
on the lock screen and the full text after unlocking (Android: private
visibility with a plain public version; iPhone: a hidden-preview
placeholder). Phones already let each person hide all notification content
on the lock screen in their own settings.

Question: should Housewright hide reminder text on the lock screen by
default, offer it as a setting, or leave it to the phone's own settings
(as now)?

## Release checklist (SH-11, SH-12; for whoever builds the store releases)

- Android: release `signingConfig` in `gen/android/app/build.gradle.kts`
  from a keystore kept outside the repository.
- iOS: `gen/apple/ExportOptions.plist` method `app-store` (today
  `debugging`); declare `ITSAppUsesNonExemptEncryption` (the app uses
  standard HTTPS/TLS and its own sync encryption; the export answer is the
  owner's); fill `PrivacyInfo.xcprivacy`.
- On the built release APK/AAB: `apkanalyzer manifest print` shows no
  `android:debuggable`, `allowBackup` as decided under SH-1, `taskAffinity=""`;
  `chrome://inspect` does not list the WebView.
- On the release iOS build: Safari's Develop menu does not list the
  WebView (`isInspectable` off).
- Smoke test both: open a binder PDF, share a backup, open a contractor's
  website, take a screenshot on the recovery-key screen (Android: refused).

## What was checked, and what was not

- Rust: `src/guards.rs` compiled and its 7 unit tests run, with clippy
  `-D warnings`, in a scratch crate that includes the file by path (a stand-in
  `tauri` crate supplying `Url`), because the desktop shell cannot be built
  on this machine (no WebKitGTK/GTK development libraries). The whole shell
  crate (with the reminders plugin's Rust and both build scripts, so the
  capability file was validated against the new app manifest) passed
  `cargo clippy --locked --target x86_64-linux-android --all-targets -- -D
  warnings` with no warnings; nothing was linked or run for Android. `core.rs`'s permission test
  (`the_desktop_database_is_the_users_alone`) only runs in a desktop build:
  not run.
- Kotlin: the plugin (all files) compiled locally against tauri 2.12.7's
  Android library sources, android-36 and the androidx jars from the Gradle
  cache, with Kotlin 2.3.21 (not Gradle, not the project's own Kotlin
  version). `GuardsTest` compiled and its 6 tests ran against a tiny local
  stand-in for JUnit (JUnit 4 is not in the offline cache). The Gradle
  `testImplementation("junit:junit:4.13.2")` line is unexercised; CI does not
  run Android unit tests.
- Swift: not compiled (no Swift toolchain here). CI's `swift test` runs the
  new RemindersCore tests; the plugin changes compile in CI's iOS build, and
  the Simulator smoke test opens a binder in Quick Look through the new
  `view_file`.
- Interface: vitest (new `secure-screen.test.ts`) and `svelte-check`.
- Nothing was run on a device, emulator or Simulator.
