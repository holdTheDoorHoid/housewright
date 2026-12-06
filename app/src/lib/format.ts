import type { Card, DateStr } from './api';

/** Today's civil date in the device's zone, "2026-11-27". */
export function todayStr(now: Date = new Date()): DateStr {
  const y = now.getFullYear();
  const m = String(now.getMonth() + 1).padStart(2, '0');
  const d = String(now.getDate()).padStart(2, '0');
  return `${y}-${m}-${d}`;
}

/** Whole days from a to b (civil dates). */
export function daysBetween(a: DateStr, b: DateStr): number {
  const pa = Date.UTC(+a.slice(0, 4), +a.slice(5, 7) - 1, +a.slice(8, 10));
  const pb = Date.UTC(+b.slice(0, 4), +b.slice(5, 7) - 1, +b.slice(8, 10));
  return Math.round((pb - pa) / 86_400_000);
}

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

/** "Dec 5" (or "Dec 5, 2027" when not this year). */
export function shortDate(d: DateStr, today: DateStr = todayStr()): string {
  const s = `${MONTHS[+d.slice(5, 7) - 1]} ${+d.slice(8, 10)}`;
  return d.slice(0, 4) === today.slice(0, 4) ? s : `${s}, ${d.slice(0, 4)}`;
}

/** Calm, specific wording for when a task is due. Never a scary count (P10). */
export function dueText(c: Card, today: DateStr = todayStr()): string {
  if (c.state === 'paused') return 'Paused';
  if (c.state === 'not_applicable') return 'Not applicable';
  if (c.state === 'completed') return 'Done';
  if (!c.due) return everyText(c.schedule_text);
  const n = daysBetween(today, c.due);
  if (c.state === 'snoozed') return `Moved to ${shortDate(c.due, today)}`;
  if (n === 0) return 'Due today';
  if (n === 1) return 'Due tomorrow';
  if (n > 1 && n <= 14) return `Due in ${n} days`;
  if (n > 14) return `Due ${shortDate(c.due, today)}`;
  // Past the due date but still inside its window (a seasonal task switched
  // on mid-season): not late, and never "was due" for a date before the
  // person switched it on (P10).
  if (c.state !== 'overdue') {
    if (c.overdue_after && daysBetween(today, c.overdue_after) >= 0) {
      return `Due now · any time before ${shortDate(c.overdue_after, today)}`;
    }
    return 'Due now';
  }
  if (n === -1) return 'Was due yesterday';
  return `Was due ${shortDate(c.due, today)}`;
}

/** The "getting due" bar (D-351): how far this round has come, in calm
 * words. `null` where a bar would not say anything true (no due date, no
 * start, paused, moved, done) and for life-safety jobs, which always keep
 * their date (P9). */
export function dueBar(c: Card, today: DateStr = todayStr()): { fraction: number; words: string } | null {
  if (!c.due || !c.since || c.priority === 'life_safety') return null;
  if (!['scheduled', 'due_soon', 'due', 'overdue'].includes(c.state)) return null;
  const total = daysBetween(c.since, c.due);
  if (total <= 0) return null;
  const fraction = Math.min(1, Math.max(0, daysBetween(c.since, today) / total));
  const left = daysBetween(today, c.due);
  const words = left <= 0 ? 'Ready to do' : fraction >= 0.85 ? 'Nearly due' : fraction >= 0.5 ? 'Getting due' : 'Not yet';
  return { fraction, words };
}

/** "Hallway · Smoke alarm" */
export function placeText(c: {
  item_name: string | null;
  room_name: string | null;
  property_name?: string | null;
  unit_name?: string | null;
}): string {
  // The unit first: for a landlord it is the first thing to know (D-326).
  return [c.unit_name, c.room_name, c.item_name, c.property_name].filter(Boolean).join(' · ');
}

export function when(iso: string): string {
  const d = new Date(iso);
  return d.toLocaleString(undefined, {
    month: 'short',
    day: 'numeric',
    year: 'numeric',
    hour: 'numeric',
    minute: '2-digit',
  });
}

/** "Nov 2026", for when a source was last checked. */
export function monthYear(d: DateStr | null | undefined): string {
  if (!d || d.length < 7) return '';
  return `${MONTHS[+d.slice(5, 7) - 1]} ${d.slice(0, 4)}`;
}

/** "9 years old", "1 year old", "under a year old": whole years from a
 * date to today, as the handover binder prints it (D-319). */
export function ageText(from: DateStr, today: DateStr = todayStr()): string {
  let y = +today.slice(0, 4) - +from.slice(0, 4);
  if (today.slice(5) < from.slice(5)) y -= 1;
  if (y <= 0) return 'under a year old';
  return y === 1 ? '1 year old' : `${y} years old`;
}

const DAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
const MONTHS_LONG = [
  'January',
  'February',
  'March',
  'April',
  'May',
  'June',
  'July',
  'August',
  'September',
  'October',
  'November',
  'December',
];

/** "Saturday, December 5", for the line above Today. */
export function longDate(now: Date = new Date()): string {
  return `${DAYS[now.getDay()]}, ${MONTHS_LONG[now.getMonth()]} ${now.getDate()}`;
}

/** "every 1 month" reads as "every month"; "every 3 months" is kept. */
export function everyText(s: string): string {
  return s.replace(/\b(every|Every) 1 (day|week|month|year)s?\b/g, '$1 $2');
}

/**
 * A card's one line of details (D-371): where it is, its thing unless the
 * title already names it ("Test the CO alarm" needs no "CO alarm"), then
 * any extra words, joined with " · ".
 */
export function detailsText(
  c: { title: string; item_name: string | null; room_name: string | null; property_name?: string | null; unit_name?: string | null },
  ...extra: (string | null | undefined)[]
): string {
  const title = c.title.toLowerCase();
  const item = c.item_name?.trim() ?? '';
  const named = item !== '' && title.includes(item.toLowerCase().replace(/s$/, ''));
  return [c.unit_name, c.room_name, named ? null : item || null, c.property_name, ...extra].filter(Boolean).join(' · ');
}
