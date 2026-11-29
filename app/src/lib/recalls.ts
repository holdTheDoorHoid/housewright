// Product recall checks (D-141, D-153, D-154, D-158). Nothing about the home is
// sent anywhere: a household that syncs reads its sync server's recall feed
// (the request carries a position in the feed, nothing else); otherwise, or
// when that feed is off or stale, this device downloads the public CPSC
// list by date range. Matching happens in the core, on this device.
import { readLimitedText, MAX_RECALL_PAGE } from './limited';
import { call, type Recalls } from './api';
import { refresh } from './state.svelte';
import { resync } from './reminders';

const sleep = (ms: number) => new Promise((res) => setTimeout(res, ms));

/** Check now (`force`) or when due: the feed first, then the CPSC directly
 * when this device needs to. `progress` is told what is happening. */
export async function checkRecalls(force: boolean, progress?: (text: string) => void): Promise<Recalls> {
  let r = await call('recall_check', { force });
  const direct = force ? r.source.direct_reason !== null : r.source.direct_due;
  if (direct && r.next.length > 0) {
    const plan = r.next;
    for (let i = 0; i < plan.length; i++) {
      const w = plan[i];
      progress?.(plan.length > 1 ? `Downloading ${i + 1} of ${plan.length}…` : 'Downloading…');
      // The request carries two dates and nothing else: no identifiers,
      // no cookies, no referrer.
      const res = await fetch(w.url, {
        credentials: 'omit',
        referrerPolicy: 'no-referrer',
        cache: 'no-store',
        headers: { Accept: 'application/json' },
      });
      if (!res.ok) throw new Error(`The recall service answered ${res.status}. Try again later.`);
      await call('recall_import', { json: await readLimitedText(res, MAX_RECALL_PAGE), start: w.start, end: w.end });
      if (i < plan.length - 1) await sleep(r.pause_ms);
    }
    r = await call('recalls');
  }
  return r;
}

let timer: ReturnType<typeof setInterval> | null = null;

/** While the app is open and recall checks are on: check when due, quietly,
 * and again every hour. New strong matches are placed as one notification
 * each by the reminder plan, so re-plan afterwards. */
export async function autoCheckRecalls(): Promise<void> {
  const once = async () => {
    try {
      if (!(await call('recalls_enabled'))) return;
      const before = await call('today');
      const r = await checkRecalls(false);
      if (r.matches.length !== before.recall_matches || r.quiet.length !== before.recall_quiet) {
        refresh();
      }
      resync();
    } catch {
      // Offline, or the service is down: the next check tries again.
    }
  };
  await once();
  if (!timer && typeof setInterval !== 'undefined') timer = setInterval(once, 60 * 60 * 1000);
}
