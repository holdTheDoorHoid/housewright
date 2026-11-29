// Sync runs in short steps (review SY-1): other commands get in between,
// "Stop syncing" ends a running sync quietly, an error ends it, and two
// syncs never run at once. A fake backend whose `sync_step` answers only
// when the test lets it.
import { describe, it, expect, beforeEach, vi } from 'vitest';
import type { SyncStatus, SyncReport } from './api';
import type { Backend } from './api/backend';
import { FakeBackend } from './api/fake';
import { ApiFailure } from './api/backend';

function status(over: Partial<SyncStatus> = {}): SyncStatus {
  return {
    available: true,
    enabled: true,
    server: 'https://sync.example.org',
    role: 'owner',
    last_sync: null,
    last_error: null,
    last_error_code: null,
    clock_warning: null,
    clock_ahead: false,
    removed: false,
    pending_changes: 0,
    recovery_confirmed: true,
    refused: 0,
    notices: [],
    warnings: [],
    key_waiting: false,
    moved_copy: null,
    ...over,
  };
}

const report = (over: Partial<SyncReport> = {}): SyncReport => ({
  pushed_ops: 0,
  pulled_ops: 0,
  rejected_batches: 0,
  refused_future_ops: 0,
  files_up: 0,
  files_down: 0,
  ...over,
});

/** A backend whose steps wait for `release()`; it records the order of
 * every command it runs and how many steps run at the same time. */
function stepper(steps: number, opts: { failAt?: number } = {}) {
  const log: string[] = [];
  const waiting: (() => void)[] = [];
  let running = 0;
  let most = 0;
  let done = 0;
  let enabled = true;
  const fake = new FakeBackend({
    sync_status: () => status({ enabled }),
    sync_stop: () => {
      enabled = false;
      log.push('sync_stop');
      return status({ enabled: false });
    },
    today: () => {
      log.push('today');
      return {};
    },
    reminder_plan: () => [],
    sync_step: () => {
      running++;
      most = Math.max(most, running);
      return new Promise((resolve, reject) =>
        waiting.push(() => {
          running--;
          if (!enabled) return reject(new ApiFailure({ code: 'not_set_up', message: 'Sync is not set up.' }));
          done++;
          log.push(`step ${done}`);
          if (opts.failAt === done)
            return reject(new ApiFailure({ code: 'offline', message: 'No connection.' }));
          resolve({ done: done >= steps, report: report({ pulled_ops: 1 }), status: status() });
        }),
      );
    },
  });
  /** Let the step in flight answer, then let the loop move on. */
  const release = async () => {
    await vi.waitFor(() => expect(waiting.length).toBeGreaterThan(0));
    waiting.shift()!();
    await new Promise((r) => setTimeout(r, 5));
  };
  return { fake, log, release, most: () => most, steps: () => done, pending: () => waiting.length };
}

/** Fresh copies of the sync module and the api it uses (both keep state). */
let api: typeof import('./api');
async function freshSync(b: Backend) {
  vi.resetModules();
  api = await import('./api');
  api.useBackend(b);
  return await import('./sync');
}
const call = ((...a: Parameters<typeof api.call>) => api.call(...a)) as typeof api.call;

describe('sync in short steps', () => {
  beforeEach(() => vi.resetModules());

  it('loops over sync_step until done, letting other commands in between', async () => {
    const s = stepper(3);
    const sync = await freshSync(s.fake);
    const run = sync.syncNow();
    await s.release();
    // Another command while the sync is half way: it runs before step 2.
    const other = call('today');
    await other;
    await s.release();
    await s.release();
    const out = await run;
    expect(out?.enabled).toBe(true);
    expect(s.log).toEqual(['step 1', 'today', 'step 2', 'step 3']);
    expect(s.fake.calls.filter((c) => c.cmd === 'sync_now')).toEqual([]);
  });

  it("re-plans this phone's reminders once a sync brings someone else's changes", async () => {
    const s = stepper(2);
    const resync = vi.fn();
    vi.resetModules();
    vi.doMock('./reminders', () => ({ resync }));
    api = await import('./api');
    api.useBackend(s.fake);
    const sync = await import('./sync');
    const run = sync.syncNow();
    await s.release();
    await s.release();
    await run;
    expect(resync).toHaveBeenCalledTimes(1);
    vi.doUnmock('./reminders');
  });

  it('stopping sync re-plans reminders at once, so the background alarm goes too (D-316)', async () => {
    const resync = vi.fn();
    vi.resetModules();
    vi.doMock('./reminders', () => ({ resync }));
    const sync = await import('./sync');
    sync.changed('sync_stop');
    sync.changed('sync_setup');
    sync.changed('today');
    expect(resync).toHaveBeenCalledTimes(2);
    vi.doUnmock('./reminders');
  });

  it('"Stop syncing" between steps ends the sync quietly', async () => {
    const s = stepper(10);
    const sync = await freshSync(s.fake);
    api.onCommand(sync.changed);
    const run = sync.syncNow();
    await s.release();
    // The person presses Stop syncing while step 2 is in flight.
    await vi.waitFor(() => expect(s.pending()).toBe(1));
    const stopped = call('sync_stop');
    await s.release();
    await stopped;
    expect(await run).toBeNull();
    await new Promise((r) => setTimeout(r, 20));
    // No step is asked for after the stop, and nothing is left waiting.
    expect(s.log).toEqual(['step 1', 'sync_stop']);
    expect(s.fake.calls.filter((c) => c.cmd === 'sync_step').length).toBe(2);
    expect(s.fake.calls.at(-1)?.cmd).toBe('sync_stop');
    expect(s.pending()).toBe(0);
  });

  it('an error part way ends the loop and reports the status', async () => {
    const s = stepper(10, { failAt: 2 });
    const sync = await freshSync(s.fake);
    const seen: SyncStatus[] = [];
    sync.onSyncStatus((x) => seen.push(x));
    const run = sync.syncNow();
    await s.release();
    await s.release();
    const out = await run;
    expect(out?.enabled).toBe(true);
    expect(s.steps()).toBe(2);
    expect(s.pending()).toBe(0);
    expect(s.fake.calls.at(-1)?.cmd).toBe('sync_status');
    expect(seen.length).toBeGreaterThan(0);
  });

  it('never runs two syncs at once; later asks share one follow-up', async () => {
    const s = stepper(2);
    const sync = await freshSync(s.fake);
    const first = sync.syncNow();
    const second = sync.syncNow();
    const third = sync.syncNow();
    expect(second).toBe(third);
    for (let i = 0; i < 2; i++) await s.release();
    await first;
    // The one follow-up: a new sync (the fake has nothing more after one step).
    await s.release();
    await second;
    await new Promise((r) => setTimeout(r, 20));
    expect(s.most()).toBe(1);
    expect(s.steps()).toBe(3);
    expect(s.pending()).toBe(0);
  });

  it('a server that always has more cannot keep one sync going', async () => {
    let n = 0;
    const sync = await freshSync(
      new FakeBackend({
        sync_step: () => {
          n++;
          return { done: false, report: report(), status: status() };
        },
      }),
    );
    await sync.syncNow();
    expect(n).toBe(sync.MAX_STEPS);
  });
});
