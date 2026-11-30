# Housewright for Home Assistant

Your home maintenance plan in Home Assistant (D-26, D-117):

- a **Maintenance** to-do list of tasks ready to do (checking one off marks
  it done) and a **Maintenance** calendar of due windows;
- a sensor per task (`ok`, `due_soon`, `due`, `overdue`, `snoozed`,
  `paused`, shown as "OK", "Due soon", "Due", "Past due", ...) with the due
  date, days until, thing, room and owner, a "Mark done" button per task,
  and a "Tasks ready to do" summary sensor with counts;
- services `housewright.complete`, `housewright.snooze`,
  `housewright.add_meter_reading` and `housewright.report_event`, which
  take a task or thing by id or exact name;
- **usage triggers**: link a sensor to a meter (HVAC runtime hours, washer
  cycles) or an entity to an event (a leak sensor, a low-battery sensor),
  in the integration's options or with the blueprints in `blueprints/`;
- **missing tools and supplies on a to-do list**: what your tasks coming
  due need and the household does not have (a 16x25x1 furnace filter,
  silicone lubricant) is added to Home Assistant's Shopping list, or a
  to-do list you choose in the options; tick it off there and Housewright
  records it as bought (see "Shopping list" below);
- **device import**: add Home Assistant devices that look like a washer, a
  smoke alarm, a water heater... as things, with their tasks as suggestions;
- an **add-on** (`addon/`) that runs the sync server and the bridge.

Tested with Home Assistant 2026.10.4 (the current test harness); the
minimum declared in `hacs.json` is 2026.10.0. It uses no Python packages
beyond Home Assistant itself.

## How it fits together

Sync is end-to-end encrypted, so Home Assistant cannot read your household
from the server. It goes through the **bridge** (`housewright-bridge`,
Rust, `crates/bridge`): a Housewright device without a screen that joins
your household like a phone does, keeps its own copy and keys, syncs, and
offers a small JSON API on `127.0.0.1:8788` protected by a token. This
integration is only glue that calls that API. All Housewright logic stays
in Rust. Read "What Home Assistant can see" in
[docs/SECURITY.md](../../docs/SECURITY.md) before connecting it: the bridge
holds the household's keys on the Home Assistant machine.

```
phone / browser  ──►  sync server  ◄──  housewright-bridge  ◄── this integration ── Home Assistant
 (Housewright app)    (ciphertext)       (a member device,       (HTTP + token,
                                          keys, SQLite)           127.0.0.1)
```

## Setting it up

You need sync turned on in the app (Settings, Sync and devices). The add-on
can be your sync server.

1. **Run the bridge.**
   - Home Assistant OS: install the Housewright add-on (see
     [docs/SELF-HOSTING.md](../../docs/SELF-HOSTING.md#home-assistant-add-on)).
     Its log shows the bridge's address. It never prints a token: it leaves
     the bridge's token in Home Assistant's config folder as
     `housewright/bridge-token` (readable only by Home Assistant and by
     add-ons you have given that folder, such as File editor), and the
     sync server's registration token next to it as
     `housewright/registration-token`.
   - Otherwise, on the machine running Home Assistant:
     ```sh
     cargo build --release --locked -p housewright-bridge
     ./target/release/housewright-bridge --data-dir ~/.local/share/housewright-bridge serve
     ./target/release/housewright-bridge --data-dir ~/.local/share/housewright-bridge token
     ```
2. **Install the integration**: copy `custom_components/housewright` into
   Home Assistant's `config/custom_components/` (HACS: see Q-12 in
   DECISIONS.md), restart Home Assistant, then Settings, Devices and
   services, Add integration, Housewright. Enter the bridge's address and
   token. With the add-on, leave the token empty: Home Assistant reads
   `housewright/bridge-token` itself.
3. **Pair**: Home Assistant asks for a code. In the app: Sync and devices,
   Add a device or person, **Home Assistant**. Type the code, compare the
   six-digit number on both, tick "The numbers match", then tap "They
   match" in the app and press Submit.

The bridge can also pair from a terminal:
`housewright-bridge join --server https://your.server --code ABCD-...`.

## Shopping list

Housewright works out what is missing (D-173, D-177): tools and supplies
needed by tasks due in the next few weeks (three by default; the window is
a setting in the app's Tools and supplies screen) that the household has
not recorded as having. The integration copies that list to a to-do
entity, `todo.shopping_list` unless you choose another under Options,
Settings (or switch it off there):

- each missing item is added once ("Furnace filter 16x25x1", "Washing
  machine supply hose ×2"); an item already on the list with the same
  text is used, not added again;
- ticking it off in Home Assistant marks it bought in Housewright: it
  becomes "have it" in the household's tools and supplies, and a task
  waiting for "the next hardware-store trip" comes back;
- buying it in the app ticks it off in Home Assistant;
- deleting it from the Home Assistant list keeps it off that list (it is
  still on the app's list) until it is bought and goes missing again.

Only what is missing leaves the bridge: no places, nothing from things
marked private, nothing "running low". The bridge's own routes are
`GET /api/v1/shopping` and `POST /api/v1/shopping/bought {"key": ...}`.
If the to-do entity does not exist (the Shopping list integration is not
set up), nothing is added and nothing fails.

## What Home Assistant sees

| Entity | State | Attributes |
|---|---|---|
| `sensor.<task title>`, one per switched-on task | `ok`, `due_soon`, `due`, `overdue`, `snoozed` or `paused` | `task_id`, `due`, `earliest`, `overdue_after`, `days_until`, `last_done`, `item`, `room`, `owner`, `priority`, `schedule`, `minutes` |
| `sensor.<household> tasks ready to do` | how many tasks are due or overdue | a count per state, `switched_on`, `next_task`, `next_due` |
| `button.<task title> mark done` | | press it to mark the task done |
| `todo.<household> maintenance` | the tasks as a to-do list | checking one off marks it done |
| `calendar.<household> maintenance` | each task's due window | |

### Events for automations

The integration fires two events on Home Assistant's event bus (D-317), so
an automation can notify a phone through the companion app, flash a light,
or anything else:

| Event | When | Data |
|---|---|---|
| `housewright_task_due` | a task becomes due or overdue (including one a sensor event has just switched on) | `task_id`, `title`, `state`, `due`, `last_done`, `owner_id`, `owner_name`, `item_name`, `room_name`, `minutes`, `priority` |
| `housewright_task_done` | a task is marked done, here, in the app or on any other device | the same |

Nothing fires for what was already so when Home Assistant starts. Events
arrive with the integration's next poll (every minute by default).

The blueprint **Housewright - tell me when one of my house jobs comes due**
(`blueprints/automation/housewright/notify_when_due.yaml`) sends one
notification per due task, optionally only for one person's jobs. With it,
switch on **Home Assistant sends my reminders** in the app's Settings, so
the app does not remind you as well.

## Events and meters

| What | How |
|---|---|
| A leak sensor under the water heater | Options, "Report an event when a sensor changes": the `binary_sensor`, the thing, event `leak`, state `on`. "Check the tank water heater after a leak alert" becomes due (it is switched on if it was only a suggestion). |
| A smoke alarm's low-battery entity | Same, event `battery_low`. |
| HVAC runtime hours, washer cycles | Options, "Send a sensor's number to a meter". Usage tasks ("every 40 loads") come due when the meter has gone up enough. At most one reading every 30 minutes is kept. |
| From an automation | `housewright.report_event` / `housewright.add_meter_reading`, or the blueprints in `blueprints/automation/housewright/`. |

Events are lowercase names (`leak`, `battery_low`, or your own); a task
follows an event when its schedule is `{ kind = "triggered", event = "leak" }`.
The bridge only records an event that a task on that thing (or its kind of
thing) follows; any other name is refused with a message saying so.

### Limits

Every reading and event Home Assistant stores is synced to every device in
the household and kept, so the bridge (not Home Assistant) caps how much it
accepts. A normal home never reaches these; an automation stuck in a loop
does:

| Limit | Value |
|---|---|
| Readings on one meter | at most one every 5 minutes, and 100 in any 24 hours (sensor links send at most one every 30 minutes) |
| Meters and alert counters on one thing | 16 |
| Changes from Home Assistant (marked done, snoozed, readings, events, bought) | 300 an hour |
| Devices added as things | 250 a day |

When one is reached the bridge answers HTTP 429 with a plain message (the
service call fails with that message), and the bridge's status shows a
warning for a day. The counts are kept in the bridge's database, so
restarting it does not reset them.

## Assist

The Maintenance to-do list works with Home Assistant's built-in list
sentences ("what is on my maintenance list", "check off ... on the
maintenance list"). No custom intents yet (D-125); not checked with a
voice pipeline.

## Reminders to other apps

The bridge is also the device that sends Housewright reminders to ntfy,
Gotify, Telegram, Discord, Slack, Matrix, Pushover or a JSON webhook, for
anyone who sets that up in the app (Settings › Reminders › Also send to…,
D-341 to D-349). It needs nothing from Home Assistant for this: the
settings arrive through sync, sealed so that only the bridge can read the
tokens, and the bridge checks every minute while it runs. Its log says only
how many messages did not go; the app shows why. The bridge can do this on
any always-on computer, with or without Home Assistant
(`housewright-bridge join`, then `housewright-bridge serve`).

## Development

See [docs/DEVELOPING.md](../../docs/DEVELOPING.md#home-assistant-integration).
In short, from this folder:

```sh
python3 -m venv .bootstrap && .bootstrap/bin/pip install uv
UV_PYTHON_INSTALL_DIR=$PWD/.uv-python .bootstrap/bin/uv python install 3.14
.bootstrap/bin/uv venv --python 3.14 .venv
.bootstrap/bin/uv pip install --python .venv/bin/python -r requirements-dev.txt
cargo build -p housewright-bridge -p housewright-server   # the tests start the real bridge
.venv/bin/ruff format --check . && .venv/bin/ruff check . && .venv/bin/mypy custom_components/housewright
.venv/bin/python -m pytest -q
```
