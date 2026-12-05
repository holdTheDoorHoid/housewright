// "Get to know your home" (D-369): the small rules the screens share.
import type { DeepQuestions, DeepSection } from './api';

const LATER_KEY = 'hw-deep-later';
const SKIPPED_KEY = 'hw-deep-skipped';
/** "Not now" on the Today card hides it this long. */
export const LATER_DAYS = 30;

function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null; // private mode
  }
}

function write(key: string, value: string): void {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* private mode */
  }
}

/** Whether Today offers the questions: first run done, the person may
 * answer, fewer than half answered, and not put off in the last 30 days. */
export function cardDue(d: DeepQuestions | null, hasProfile: boolean, now = Date.now(), laterAt = laterSince()): boolean {
  if (!d || !hasProfile || !d.can_edit || d.total === 0) return false;
  if (d.answered * 2 >= d.total) return false;
  if (laterAt !== null && now - laterAt < LATER_DAYS * 86_400_000) return false;
  return true;
}

export function laterSince(): number | null {
  const v = Number(read(LATER_KEY));
  return Number.isFinite(v) && v > 0 ? v : null;
}

export function notNow(now = Date.now()): void {
  write(LATER_KEY, String(now));
}

/** Questions skipped on this device: not offered first again, still listed. */
export function skipped(): Set<string> {
  try {
    const v = JSON.parse(read(SKIPPED_KEY) ?? '[]');
    return new Set(Array.isArray(v) ? v.filter((x) => typeof x === 'string') : []);
  } catch {
    return new Set();
  }
}

export function markSkipped(key: string, on = true): void {
  const s = skipped();
  if (on) s.add(key);
  else s.delete(key);
  write(SKIPPED_KEY, JSON.stringify([...s]));
}

/** Where to start in a section: the first question neither answered nor
 * skipped; otherwise the first unanswered one; otherwise the start. */
export function startAt(s: DeepSection, skip: Set<string> = skipped()): number {
  const fresh = s.questions.findIndex((q) => !q.answered && !skip.has(q.key));
  if (fresh >= 0) return fresh;
  return 0;
}

export function progressText(answered: number, total: number): string {
  return `${answered} of ${total}`;
}
