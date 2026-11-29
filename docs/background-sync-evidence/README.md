# Background sync on Android: emulator check (2026-11-29)

D-316, PR #34. Android 15 emulator (`hw_api35`, x86_64), debug build of
`feat/android-background-sync`, a local `housewright-server` (debug,
registration token) reached through `adb reverse tcp:8787`, and the Home
Assistant bridge (`housewright-bridge join` / `serve`) as the second device.

| Check | How | Result |
|---|---|---|
| 1. Alarm while sync is on | `dumpsys alarm` | `RTC` (not wake-up) `app.housewright.reminders.SYNC`, `repeatInterval=3600000`, window +45 min |
| 2. A change from another device arrives with the app closed | `am kill app.housewright` (pid empty); the bridge marks "Check every bedroom window opens for escape" done for Alex and syncs; the SYNC broadcast is delivered (root shell, emulator only) | logcat: `background sync: 1 step(s)`; History in the app afterwards: "Alex marked 'Check every bedroom window opens for escape' done on 2026-11-29, via Home Assistant" |
| 3. The phone's reminders follow it | `dumpsys alarm` before and after | 5 `FIRE` alarms, then `scheduled 4 reminders (replaced 5)` and 4 `FIRE` alarms |
| 4. Alarm goes when sync stops | Stop syncing in the app, `dumpsys alarm` | First try: the alarm stayed until its next run (stopping did not re-plan). Fixed in this branch: stopping or starting sync re-plans at once. After the fix: sync on, 1 SYNC alarm, `hourly background sync scheduled`; sync stopped, 0, `background sync cancelled` |

Also seen: with the server unreachable (port forward dropped), the receiver
logged `background sync stopped after 0 step(s): Can't reach the sync
server right now...` and still re-planned reminders.
