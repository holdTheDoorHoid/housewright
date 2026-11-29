# The security branch on an Android emulator

2026-11-29, after CI went green on pull request 17. A debug build of the
`security-hardening` branch (commit `35218a1`), installed **over** an older
build on the Android 15 emulator (`hw_api35`, x86_64), driven through
`~/Android/emu-adb`. The older build had a real test household on it: 14
things, 33 tasks, photos, and sync set up with its keys stored in plain form.
So this was an upgrade, not a fresh start.

This is an emulator, not a phone: no StrongBox, no real backup or transfer,
no second device. What it shows is that the app starts and the new
protections do what they say on Android itself.

## What was done and seen

| Check | Result | Evidence |
|---|---|---|
| The app starts after the upgrade, with the narrower set of commands the page may call and the page kept on the app's own address | Starts on Today with all the old records | `01-upgraded-start.png` |
| The old plain sync keys are sealed on first start (SH-1) | `device_secret` and `chain` in the database begin `hwdk1:`; the old plain secret is no longer anywhere in the database file; the wrapped device key (60 bytes) is in `no_backup/`; the emulator has no StrongBox and the ordinary key store was used | Database read with `run-as` before and after |
| The key still opens them after the app is stopped and started again | Sync and devices shows the household, this device and its owner; sync was tried (the old server is gone) and said so in plain words | Screen read after restart |
| The built app's manifest | Both backup rule files present; `taskAffinity=""`; the file provider offers only `cache/shared/`; only the boot receiver is open to other apps | `aapt2 dump` of the APK |
| A file handed to another app goes by name from the one shared folder (SH-2, SH-5) | "Print the emergency page" opened the PDF in the phone's viewer through `content://app.housewright.fileprovider/...`; the file was in `cache/shared/` | `05-emergency-page-in-viewer.png` |
| The shared folder is cleared (SH-4) | Empty again after returning to the app a few minutes later | `ls cache/shared` |
| Another app cannot send the app to a task (SH-9) | Two made-up launch requests, one with no token and one with a wrong one: the log says "launch extras without the app's token ignored" and the screen did not change | Log |
| The real notification's buttons still work | "Reschedule" on the reminder opened that task's reschedule screen | Log line "notification action reschedule", screen |
| A made-up broadcast to the boot receiver (SH-9) | Ignored: no rescheduling | Log |
| The lock-screen setting (D-296), off | The reminder is posted as before, with its title and text and Done and Reschedule | `dumpsys notification`: `vis=0` |
| The lock-screen setting, on | The reminder is posted as "secret" with a plain public version ("Housewright", "A reminder is due. Open Housewright to see it."). With a PIN set and the emulator locked, the lock screen shows no Housewright reminder at all; unlocked, the shade shows it in full with both buttons | `02-...png`, `03-locked-phone-shows-no-reminder.png`, `04-unlocked-shows-reminder-in-full.png` |
| Library updates with no signing key in the app (TL-1) | "Check now" says: "Library updates are not available in this version of the app yet. The library that came with the app is in use." | Screen |
| Stop syncing | Sync is off, the records stay | Screen |
| Turning sync on against the hardened server, without the registration token | "This sync server needs its registration token to start a household. Type it in the Registration token box..." | `06-registration-token-message.png` |
| Turning sync on with the token | The household is created on a local server built from the same branch; three batches and three files arrive; the server's running storage total is filled in (11.3 MB) | The server's database |
| The recovery-key screen cannot be captured (SH-8) | The plugin's `secureScreen` is called, the window has the `SECURE` flag, and a screenshot taken then is entirely black; after leaving the screen the flag is gone and screenshots work again | `07-recovery-key-screen-screenshot-is-black.png` |
| A copy that arrives on a phone with a different key (SH-1) | Simulated by removing the wrapped key file, so the phone makes a new one. On the next start: all records are there, the phone has no sync identity, and Today says once: "This phone's copy came from a backup or another phone. Your home's records are all here. To sync again, add this phone as a new device from a phone that is already syncing." | `08-restored-copy-note.png` |

## What this did not cover

- A real phone, StrongBox, a real Google backup and restore, a real
  phone-to-phone transfer, a start before the first unlock.
- A second device: pairing, the safety number, removing a device.
- The touch filter against overlays (`filterTouchesWhenObscured`), and the
  page being steered to another site (the guard is in place; nothing tried to
  steer it).
- The share sheet (only the viewer path was used), and calendar files.
- A release build: this was a debug build, which Android marks debuggable and
  which may use plain http to a development server.
- iOS: the Simulator smoke test in CI is the only run there.

## One thing noticed that is not a security matter

On the Sync screen, the message after a refused "Turn on sync" appears at the
top of the page. On a phone the form and its button are a screen and a half
further down, so the button simply goes back to "Turn on sync" and the person
has to scroll up to learn why. The words are right; they are in the wrong
place.
