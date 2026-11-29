// Housewright hosting in the app (Phase 11). The service's address is one
// build setting shared with the Rust core (HW_HOSTING_URL or
// VITE_HOSTING_URL, checked in vite.config.ts and crates/api/build.rs;
// docs/GO-LIVE.md); until the owner has a domain it is a placeholder, and
// Settings, Sync lets a tester type another (a local test server).
declare const __HOSTING_URL__: string;
export const DEFAULT_HOSTING: string = typeof __HOSTING_URL__ === 'string' ? __HOSTING_URL__ : 'https://hosting.housewright.example';

/** "3.2 GB", "450 MB". */
export function storageText(n: number): string {
  const gb = n / (1024 * 1024 * 1024);
  if (gb >= 1) return `${gb >= 10 ? Math.round(gb) : gb.toFixed(1)} GB`;
  const mb = n / (1024 * 1024);
  if (mb >= 1) return `${Math.round(mb)} MB`;
  return `${Math.max(0, Math.round(n / 1024))} KB`;
}

/** "14 January 2027" from milliseconds. */
export function dayText(ms: number | null | undefined): string {
  if (!ms) return '';
  // UTC, like the server's e-mails and the app's banner, so every date agrees.
  return new Date(ms).toLocaleDateString(undefined, { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' });
}

export const PLAN_WORDS: Record<string, string> = {
  none: 'Not started',
  trial: 'Free trial',
  active: 'Paid plan',
  past_due: 'Paid plan (payment being retried)',
  read_only: 'Paused (read-only)',
  deleted: 'Ended',
};
