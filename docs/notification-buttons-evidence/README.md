# Notification buttons: emulator check (2026-11-29)

D-323. Android 15 emulator (`hw_api35`, x86_64), debug build of
`feat/notification-buttons`. Reminders were fired with the same broadcast
the reminder alarm sends (`AlarmReceiver`, root shell on the emulator only).

| Check | Result |
|---|---|
| A non-safety task's reminder | Buttons **Done · Saturday · Skip this time** (`flexible-buttons.png`) |
| Skip this time | logcat `moved from notification (skip)`; reminders re-planned (13 → 12); Today then shows the task moved to its next regular date |
| Saturday, with the app's process killed and the home screen in front | logcat `moved from notification (saturday)`; the home screen stayed in front (the app did not open); Today: "Look under every sink for leaks · Moved to Dec 5" (Sunday Nov 29 → the coming Saturday) |
| A life-safety task's reminder | Buttons **Done · Tomorrow · Reschedule…** (`life-safety-buttons.png`); no Skip |
| Tomorrow | logcat `moved from notification (tomorrow)`; Today: "Moved to Nov 30" |

Not run here: iOS (checked by CI's RemindersCore unit tests and the
Simulator smoke test).
