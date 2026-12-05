// When to sync (D-97). Sync is off until it is set up (D-11). Once on, the
// app syncs when it opens, when it comes back to the front, a few seconds
// after a change, and every two minutes while it is open. Nothing here
// ever asks the person anything: merging is automatic (D-12).

import { call, type Command, type SyncStatus } from './api';
import { refresh } from './state.svelte';
import { resync } from './reminders';

/** Commands that only read; anything else may have changed data. */
const READS = new Set<string>([
  'status', 'today', 'task', 'items', 'item', 'rooms', 'members', 'templates', 'history',
  'reminder_plan', 'export', 'climate_lookup', 'profile', 'starting_plan', 'all_suggested',
  'attachments', 'facts', 'costs', 'label_sheet', 'find_label', 'binder', 'notes', 'contractors',
  'snooze_options', 'mark_seen', 'reveal_field', 'reveal_fact', 'deep_questions',
]);

let enabled = false;
let timer: ReturnType<typeof setTimeout> | null = null;
let interval: ReturnType<typeof setInterval> | null = null;
const listeners = new Set<(s: SyncStatus) => void>();

export function onSyncStatus(f: (s: SyncStatus) => void): () => void {
  listeners.add(f);
  return () => listeners.delete(f);
}

function tell(s: SyncStatus) {
  enabled = s.enabled && !s.removed;
  for (const f of listeners) f(s);
}

/** Sync now, quietly: errors are shown on the Sync screen, never as pop-ups.
 * If a sync is already running, this waits for it and then syncs again, so
 * "Sync now" always reflects what is on the server at the moment of asking.
 * Never two at once: while one runs, every later ask shares the one sync
 * that follows it. */
let current: Promise<SyncStatus | null> | null = null;
let queued: Promise<SyncStatus | null> | null = null;
export function syncNow(): Promise<SyncStatus | null> {
  if (!current) return begin();
  const again = () => {
    queued = null;
    // Stopped meanwhile: nothing to follow up.
    return enabled ? begin() : Promise.resolve(null);
  };
  queued ??= current.then(again, again);
  return queued;
}

function begin(): Promise<SyncStatus | null> {
  const p = runSteps().finally(() => {
    if (current === p) current = null;
  });
  current = p;
  return p;
}

/** Bumped when sync is stopped or left on this device: a running sync
 * notices between two steps and ends quietly. */
let generation = 0;

/** A sync goes in short steps (review SY-1): each `sync_step` does a few
 * requests and stops at a clean point, so other commands (and "Stop
 * syncing") get in between. Bounds on the whole run, so a server that
 * always has more cannot keep one going; the next sync carries on. */
export const MAX_STEPS = 1000;
export const MAX_RUN_MS = 5 * 60_000;

/** Let other work (other commands, the screen) run between two steps. */
const pause = () => new Promise<void>((r) => setTimeout(r, 0));

/** The first sync of each app session re-plans reminders even when it
 * brought nothing, so the phone's background sync (D-316) is switched on
 * or off to match. */
let planned = false;

async function runSteps(): Promise<SyncStatus | null> {
  const mine = generation;
  const started = Date.now();
  let pulled = false;
  try {
    for (let step = 1; ; step++) {
      const r = await call('sync_step');
      if (mine !== generation) return null;
      // A tenant's report or a contractor's update brought in from a link
      // re-plans reminders too: its alert goes out at once (D-327).
      if (r.report.pulled_ops > 0 || r.report.files_down > 0 || (r.new_reports ?? 0) > 0) {
        pulled = true;
        refresh();
      }
      tell(r.status);
      if (r.done || step >= MAX_STEPS || Date.now() - started >= MAX_RUN_MS) {
        // Someone else's change (a task done or moved on another phone)
        // changes this phone's reminders too.
        if (pulled || !planned) {
          planned = true;
          resync();
        }
        return r.status;
      }
      await pause();
      if (mine !== generation) return null;
    }
  } catch {
    if (mine !== generation) return null;
    try {
      const s = await call('sync_status');
      tell(s);
      return s;
    } catch {
      return null;
    }
  }
}

/** Commands after which a running sync must end: sync was stopped, moved
 * to another server, or the hosting account (and with it sync) is gone. */
const LEAVES = new Set<string>(['sync_stop', 'sync_move_server', 'hosting_delete_account']);

/** Commands after which sync may have been switched on or off here: the
 * reminders are re-planned straight away, which also sets or cancels the
 * phone's background sync (D-316), instead of waiting for its next alarm. */
const SWITCHES = new Set<string>([
  ...LEAVES,
  'sync_setup',
  'sync_join_confirm',
  'sync_restore',
  'hosting_start',
  'hosting_cancel',
]);

/** After a change: sync a few seconds later (changes in a burst go together). */
export function changed(cmd: Command | string): void {
  if (LEAVES.has(cmd)) {
    generation++;
    if (cmd !== 'sync_move_server') enabled = false;
  }
  if (SWITCHES.has(cmd)) resync();
  if (!enabled || cmd.startsWith('sync_') || READS.has(cmd)) return;
  if (timer) clearTimeout(timer);
  timer = setTimeout(() => {
    timer = null;
    void syncNow();
  }, 3000);
}

/** Start the schedule (after the app has a household). */
export async function startSync(): Promise<void> {
  let s: SyncStatus;
  try {
    s = await call('sync_status');
  } catch {
    return;
  }
  tell(s);
  if (!s.enabled || s.removed) return;
  void syncNow();
  if (!interval) {
    interval = setInterval(() => {
      if (document.visibilityState === 'visible') void syncNow();
    }, 120_000);
    document.addEventListener('visibilitychange', () => {
      if (document.visibilityState === 'visible') void syncNow();
    });
  }
}

/** Sync was switched on or off on this device. */
export function syncSettingsChanged(s: SyncStatus): void {
  if (!s.enabled || s.removed) generation++;
  tell(s);
  if (s.enabled) void startSync();
}
