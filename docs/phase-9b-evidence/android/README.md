# Phase 9b on the Android emulator (2026-11-28)

x86_64 debug APK built from this branch (`cargo tauri android build --debug
--target x86_64 --apk`, which also compiles the Tauri crate and the
reminders plugin's Kotlin), installed with `install -r` over the data the
emulator (`hw_api35`, Android 15) already had from earlier phases. That
data already held the live CPSC list downloaded during the Phase 9 check
(3,156 recalls, including recall 27054, DREO DR-HSH015 space heaters), so
"Check now" fetched nothing new from the CPSC.

Driven by `app/tests/emu-9b.mjs` over the WebView's DevTools socket
(forwarded with `~/Android/emu-adb forward`): two belongings were added
("Space heater", Dreo DR-HSH015; "Bedroom space heater", Dreo, no model)
and quiet hours set from 09:00 to five minutes ahead, so the one
notification would be placed at the end of quiet hours today.

- `01-recalls-strong-and-quiet.png`, `02-quiet-card.png`: the strong match
  for the named model, and one quiet card for the heater with no model,
  with "Photograph the label", "Type the model" and "None of these are
  mine". (A "System UI isn't responding" dialog from the emulator's
  software GPU appeared once and was dismissed with Wait.)
- `03-recall-notification.png`, `notifications.txt`: at 15:07 (the end of
  quiet hours) exactly one recall notification arrived, "Recall: your
  Space heater", with the recall's title, hazard, what to do and "Tap for
  the official notice". None for the bedroom heater (the other Housewright
  notifications are ordinary task reminders from the earlier data that
  were also waiting for the end of quiet hours).
- After it was shown, the reminder plan holds no recall notification any
  more (checked through the core: 0), so it is not repeated.
- `dumpsys alarm` showed the daily inexact `RECALLS` alarm
  (`repeatInterval=86400000`) set while recall checks are on. It was not
  left to fire (it was due an hour later); its receiver was not exercised.
- `04-notification-opens-recalls.png`: tapping the notification showed the
  Recalls screen, but the app was already on that screen, so this does not
  prove the navigation from another screen.

Not checked on the emulator: the sync server's feed (checked in Rust and
in Playwright), the background `recall_check_background` run.
