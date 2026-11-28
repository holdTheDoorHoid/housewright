# Phase 9b evidence

Screenshots written by `app/tests/phase9b.spec.ts` on the production web
build (the core as WebAssembly), 2026-11-28. The CPSC is never reached:
the browser's requests are intercepted and answered with the recorded
response in `crates/core/tests/fixtures/cpsc/`, and the sync server in the
last test downloads from a stand-in on 127.0.0.1.

- `recall-tiers.png`: one heater whose model a recall names (the strong
  card), one with a brand and no model (one quiet card with "Photograph
  the label" and "Type the model"), and one whose recorded model is not
  named (nothing).
- `recalls-from-the-sync-server.png`: a syncing household; the list came
  from its own server's recall feed and the browser asked the CPSC
  nothing.
- `master-inventory.png`: belongings and a furnace, totals, the Insure
  switches.
- `contractor-household.png`: the household score, each person's rating,
  dated notes, and the Google Maps, Yelp and BBB look-ups.
