# Phase 12 on the Android emulator

2026-11-28, Android 15 emulator (`hw_api35`), x86_64 debug APK installed
over the existing test household, driven through the WebView's devtools
(`app/tests/emu-landlord.mjs`) with a local `housewright-server` at
`http://10.0.2.2:18787` (debug builds allow plain HTTP to it).

- `today-switcher.png`: after adding "40 Elm Avenue", the property switcher
  ("All properties") on Today.
- `portfolio.png`: the portfolio on a phone: "1 open report, 5 tasks to do"
  for the first property, "Nothing needs you right now" for the second.
- `reports.png`, `report.png`: a tenant report sent from outside the phone
  (`app/tests/emu-tenant.mjs`, the page's own cryptography in Node, with a
  photo) arrived through `links_check` (`new_reports: 1`), decrypted and
  shown with its re-encoded photo; opening it said "Seen" back.

One screenshot was retaken because the emulator's System UI showed an
"isn't responding" dialog (the emulator, not the app). Making a task from
the report and the tenant seeing the reply were checked in Rust and
Playwright, not again on the emulator.
