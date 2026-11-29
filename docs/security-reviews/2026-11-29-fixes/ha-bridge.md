# Security review 2026-11-29: fixes to the Home Assistant bridge and add-on

Branch `sec/ha-bridge`, cut from main at 2083c66. Findings BR-1 to BR-7 of
the review (BR-5: the add-on part only). Files changed: `crates/bridge/**`
and `integrations/home-assistant/**` only. Nothing in `crates/server`,
`crates/api`, `crates/core` or `crates/sync` was changed.

Rust: every change has a test in `crates/bridge/tests/api.rs` (or, for the
panic text, `crates/bridge/src/http.rs`), and each test was seen to fail with
its fix switched off. Python: written and syntax-checked
(`python3 -m py_compile`) but **not run**: there is no Home Assistant test
environment on the machine where this was done. CI (pytest, ruff, mypy) is
the first real run.

## BR-1 (Medium): tokens printed to the add-on log

**Confirmed.** `run.sh` echoed the bridge token, and the server, left to make
its own registration token, printed it (`crates/server/src/main.rs:215`).

**What changed**

- `run.sh` no longer prints either token. It writes both, mode 0600, into a
  folder `housewright/` (mode 0700) inside Home Assistant's own config folder:
  `housewright/bridge-token` and `housewright/registration-token`. The log
  says where they are.
- The registration token is now made by `run.sh` (15 random bytes from
  `/dev/urandom`, Base32 in groups of four, the same shape the server makes:
  `XXXX-XXXX-XXXX-XXXX-XXXX-XXXX`) and kept in `/data/server/registration-token`
  as before; an existing file is reused, so households already set up keep
  their token. It is handed to the server alone in `HW_REGISTRATION_TOKEN`
  (not exported to the bridge). Given a token, the server takes its
  "token supplied" branch, which prints nothing.
- `config.yaml` maps `homeassistant_config:rw` so the add-on can write there.
- The config flow (and reauth) treat the token as optional: left empty, it
  reads `housewright/bridge-token` from Home Assistant's config folder (in an
  executor job); if that file is not there either, the form says so
  (`token_needed`). Typing a token works as before.
- README step 1 and 2 and the add-on option text no longer say "read it from
  the log".

**What a Home Assistant user notices**: the add-on log shows the address
only. Adding the integration: type the address, leave the token box empty.
To set up sync in the app, the registration token is read from
`housewright/registration-token` with File editor (or Samba, SSH...).

**Why not Supervisor discovery**: I could not show that Supervisor accepts a
discovery service name it does not know. Supervisor validated discovery
against a fixed list of services in the past, and I do not know with
confidence that a third-party name is accepted today; there are no
Supervisor sources or tests in this repository to check. The file needs no
Supervisor API at all.

**Verified**

- `sh -n run.sh`; the `share` function and the token line run locally under
  `sh` with `set -eu`: folder 0700, file 0600, written through a temporary
  file and renamed; the token comes out as six groups of four from the RFC 4648
  alphabet, the same alphabet as `housewright_crypto::encoding::base32`.
- From the server's source: with `HW_REGISTRATION_TOKEN` set it neither
  prints nor writes a token (`main.rs:206-224`), and it compares the typed
  token byte for byte (`handlers.rs:195`), so any consistent string works.

**Assumed, not verified (no Supervisor or Home Assistant OS here)**

- That Supervisor accepts `homeassistant_config:rw` in the short string form
  next to `ssl:ro`, and mounts Home Assistant's config folder at
  `/homeassistant` (the map type added in Supervisor 2023.11). If it is not
  mounted, `run.sh` notices that (`[ -d /homeassistant ]`) and the log points
  at the add-on's data folder instead, which on Home Assistant OS is not
  reachable without an SSH add-on: setup would then need the token typed from
  there.
- That the add-on and Home Assistant Core both run as root, so a root-owned
  0600 file written by one is readable by the other.
- That the Home Assistant Debian base image has `base32` (GNU coreutils 8.25
  and later; bookworm ships 9.1) and `head -c`.

**Design trade-offs**

- The add-on can now write to Home Assistant's config folder. It already
  holds the household's keys, so it is trusted with more than that, but it is
  a wider grant than before; a read-only mount cannot hold the token.
- The token files are readable by anything that can read Home Assistant's
  config folder (File editor, Samba, SSH add-ons, backups). Those can already
  read `secrets.yaml` and `.storage/`. What they no longer do is end up in
  logs, which are shown to every admin and pasted into bug reports.

**Left undone**

- `docs/SELF-HOSTING.md` (the add-on table, lines 82-85) still says the log
  prints both tokens, and D-105 says the server prints its token. Shared docs:
  not edited here; they need the new wording.
- The server, run on its own (outside the add-on), still prints the
  registration token it makes (`crates/server/src/main.rs:215`). That is the
  server stream's file; the add-on no longer depends on it.

## BR-2 (Medium): unbounded permanent writes

**Confirmed.** Readings were only limited when the caller sent `throttle`,
every new event name created a permanent meter, and imports had a per-call
cap only. Every stored change syncs to every device and is kept.

**What changed** (all in `crates/bridge/src/lib.rs`; the Python side is
unchanged, as the limits must not depend on it)

| Limit | Number | Why this number |
|---|---|---|
| Floor between readings on one meter | 5 minutes | No appliance finishes a cycle (wash, filter hour, furnace run) faster. Sensor links already send at most one every 30 minutes (`THROTTLE`), so they never meet it. |
| Readings (and events) per meter in any 24 hours | 100 | A meter reporting hourly stores 24; throttled pushes at most 48. 100 is twice the most a working link can send. Counted from the stored readings themselves, so it survives restarts with no extra state. |
| Meters and alert counters per thing | 16 | The library's kinds of things have one or two meters and one or two alerts. |
| Event names | only those a task on the thing, or its kind of thing (template), follows | An event no task follows does nothing but add a meter that syncs forever. The template counts too, so an event still works after its suggested task was deleted. |
| Changes per clock hour (marked done, snoozed, readings and events stored, bought) | 300 | A busy home: ten meters at two an hour is 20, plus a handful of automations and people ticking things off. 300 (five a minute, sustained for an hour) is far above that and far below what a loop sends. |
| Devices imported per UTC day | 250 | A large Home Assistant install matches well under 100 devices to a kind of thing; 250 covers importing all of them twice in one day. Kept separate from the hourly budget so a first import does not use up the hour. |

- The hourly and daily budgets are counted in fixed windows (the clock hour,
  the UTC day) in the bridge's own `meta` table, which is local and not
  synced, so a restart does not reset them. A fixed window allows up to twice
  the budget across a window boundary; that is accepted for simplicity.
- A refusal from a budget or the per-meter daily cap is HTTP 429 with code
  `too_many` and a plain message; the time and message are remembered, and
  `status.warnings` shows "Some changes from Home Assistant were refused
  (time): message" for 24 hours.
- The 5-minute floor also answers 429 but does not raise a status warning: a
  person pressing "add one" twice is not a fault worth a day-long warning.
  Throttled pushes keep their old answer (`stored: false`, `too soon`).
- An unknown event name and the meter cap answer 400 (`invalid`), not 429:
  they are permanent until someone adds a task in the app, so "try later" is
  wrong.
- An event repeated within the 10-minute dedupe window still answers as
  before and costs nothing.
- A partly-over-budget import adds what fits and lists the rest as skipped
  ("... add it tomorrow"); when nothing is left the whole call is 429.

**What a Home Assistant user notices**: nothing in normal use. An automation
reporting an event name no task follows now fails with a message saying so
(before, it was recorded with "No task on ... is set to follow"); the
event-link option still offers custom names, which now need a task in the
app first. A runaway automation gets refusals in the Home Assistant log and
a warning on the bridge's status.

**Tests**: `readings_have_a_floor_and_a_daily_cap` (1000 pushes; no 24-hour
span holds more than 100), `events_must_be_ones_a_task_follows` (100 made-up
names: all refused, no meter made), `an_event_its_kind_follows_counts_even_without_the_task`,
`meters_per_thing_are_capped`, `an_hourly_budget_for_all_changes`,
`budgets_survive_a_restart` (file database, reopened),
`a_daily_budget_for_imported_devices`. `events_trigger_tasks` now expects the
refusal, and `pairing.rs` moves its clock past the floor between its two
readings.

## BR-3 (Low): a sensitive thing revealed through device matching

**Confirmed.** `existing()` searched every item, so `devices/match` returned
a sensitive thing's id and `devices/import` said "already recorded".

**Changed**: only ordinary things count. A device named exactly like a
sensitive thing is now added as a new, ordinary thing: the price of not
revealing the sensitive one. Test: `device_matching_does_not_reveal_a_sensitive_thing`.

## BR-4 (Low): token and folder permissions

**Confirmed.**

**Changed** (`crates/bridge/src/http.rs`, `main.rs`, `lib.rs`): the data
folder is created with `DirBuilder` mode 0700 (and an existing one tightened),
by `stored_token` and `Bridge::open` alike; the token file is created with
`create_new` and mode 0600, so it never exists with the umask's mode. An
existing token file others can read gets a warning on stderr (which says to
delete it and restart to make a new token) and is tightened. `serve --token`
warns that the value shows in the process list (not when it came from
`HW_BRIDGE_TOKEN`).

**Found on the way**: `stored_token` made 32 random bytes and Base32-encoded
them, but `housewright_crypto::encoding::base32` `debug_assert`s a whole
number of 5-bit letters, so a **debug** bridge panicked the first time it
had to make its own token (release builds were fine; the Python tests always
pass `HW_BRIDGE_TOKEN`, which is why nobody saw it). The token is now 30
random bytes (240 bits, 48 letters). Existing tokens keep working.

Test: `data_folder_and_token_are_private_from_the_start`.

## BR-5 (Low, add-on part): X-Forwarded-For trusted with the port published

**Confirmed.** `run.sh` added `--behind-proxy` whenever `ssl` was off, while
`config.yaml` publishes port 8787.

**Changed**: a new add-on option `behind_proxy` (default off; "A proxy is in
front of the sync server") decides alone. Someone who does use a proxy and
leaves the option off: the server sees every phone as the proxy's address, so
its limits on repeated attempts are shared by the whole household; nothing is
opened up. The server's own handling of the flag (`--trusted-proxy`) is the
server stream's.

Test (Python, not run): `test_addon_config` checks the default,
`test_addon_files_and_flags` checks `--behind-proxy` appears once and only
under the option (the check was run by hand against the old and new
`run.sh`: old fails, new passes).

## BR-6 (Low): completions back-dated without limit

**Confirmed**; `parse_at` was dead code.

**Changed**: `at` more than 7 days back is refused ("That time is more than a
week ago. Record older work in the Housewright app."); the future is still
refused; `parse_at` removed. 7 days covers a sensor that was offline over a
long weekend. Test: `completion_time_is_at_most_a_week_back` (30 days and 7
days plus an hour refused, tomorrow refused, two days accepted).

## BR-7 (Info)

**Confirmed**: `axum::serve` sets no hyper timer, so hyper's default 30-second
header timeout never applied, and connections were unlimited; a panicking
handler's message went into the 500 body; diagnostics copied
`status.warnings` and `sync.last_error`.

**Changed**

- `http::serve`: the bridge serves HTTP/1.1 itself with `hyper` and
  `hyper-util` (already in the dependency tree through axum, so nothing new
  is downloaded; they are now listed in the bridge's Cargo.toml): at most 64
  connections at once (more wait in the listen queue), and a connection whose
  request head takes over 30 seconds, or that sits idle that long, is closed.
  Home Assistant's HTTP client (aiohttp, by its default) closes idle
  connections after 15 seconds, so it
  never meets this. On shutdown it stops accepting and gives requests in
  progress up to 5 seconds.
- A failed request logs what happened and answers "Something went wrong
  inside the bridge. Its log has the details."
- Diagnostics redact `warnings` and `last_error`.

Tests: `slow_or_many_connections_cannot_starve_the_bridge`,
`http::tests::a_panic_message_never_reaches_the_answer`; Python (not run):
`test_diagnostics_are_redacted` now checks both keys.

## Python changes written but not run

- `custom_components/housewright/config_flow.py`: token optional in the user
  and reauth steps; `_read_token_file`, `_token`.
- `custom_components/housewright/const.py`: `ADDON_TOKEN_FILE`.
- `custom_components/housewright/diagnostics.py`: `warnings`, `last_error`
  redacted.
- `custom_components/housewright/strings.json` and `translations/en.json`:
  new wording, `token_needed` error.
- `tests/test_integration.py`: `test_config_flow_reads_the_add_on_token`,
  `test_config_flow_without_a_token`, `addon_token_file` fixture,
  assertions added to `test_diagnostics_are_redacted`.
- `tests/test_files.py`: `behind_proxy` default, `--behind-proxy` only under
  the option, no `echo` of a token, the registration token handed to the
  server, the `homeassistant_config:rw` map.

The add-on itself (`run.sh`, `config.yaml`) has not been built into an image
or run under Supervisor.
