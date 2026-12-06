// One plain line under "Today" (D-371): the season where the home is, and
// the next frost landmark when the home has frost dates (P4: seasonal
// landmarks). From the climate the home questions already looked up; with
// no ZIP code there is no line, since we would not know the hemisphere.
// Words only, never a warning.

import type { ClimateInfo } from './api';

export interface SeasonLine {
  text: string;
  /** The same in fewer words, for the larger text sizes: one line. */
  short: string;
  /** A binder icon: snowflake, sprout, sun or leaf. */
  icon: string;
}

const SEASONS = ['winter', 'spring', 'summer', 'fall'] as const;
const ICON: Record<(typeof SEASONS)[number], string> = {
  winter: 'snowflake',
  spring: 'sprout',
  summer: 'sun',
  fall: 'leaf',
};
const PART = ['Early', 'Mid', 'Late'];

/** Day of the year, 1 to 365 (February 29 counts as March 1's day). */
function dayOfYear(d: Date): number {
  const start = Date.UTC(d.getFullYear(), 0, 1);
  const n = Math.floor((Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()) - start) / 86_400_000) + 1;
  const leap = new Date(d.getFullYear(), 1, 29).getMonth() === 1;
  return leap && n > 59 ? n - 1 : n;
}

/** Whether `day` lies in the frost season, from first frost to last. */
function inFrostSeason(day: number, first: number, last: number): boolean {
  return first <= last ? day >= first && day <= last : day >= first || day <= last;
}

/** Days from `day` forward to `target`, through the new year. */
function daysUntil(day: number, target: number): number {
  return (target - day + 365) % 365;
}

/**
 * "Early winter · frost likely until around Apr 5". Meteorological seasons
 * (three whole months each), turned round for the southern hemisphere.
 */
export function seasonLine(now: Date, climate: ClimateInfo | null): SeasonLine {
  const south = climate?.lookup.climate.hemisphere === 'south';
  // December, January, February are winter in the north.
  const m = (now.getMonth() + 1) % 12; // Dec = 0, Jan = 1, …
  const season = SEASONS[(Math.floor(m / 3) + (south ? 2 : 0)) % 4];
  const label = `${PART[m % 3]} ${season}`;
  const first = climate?.lookup.climate.first_frost_doy;
  const last = climate?.lookup.climate.last_frost_doy;
  if (!climate || first == null || last == null || !climate.first_frost || !climate.last_frost) {
    return { text: label, short: label, icon: ICON[season] };
  }
  const day = dayOfYear(now);
  if (inFrostSeason(day, first, last)) {
    return {
      text: `${label} · frost likely until around ${climate.last_frost}`,
      short: `${label} · frost to ${climate.last_frost}`,
      icon: 'snowflake',
    };
  }
  // The six weeks before the first frost: the time for frost jobs.
  if (daysUntil(day, first) <= 42) {
    return { text: `${label} · first frost around ${climate.first_frost}`, short: `${label} · frost ${climate.first_frost}`, icon: 'snowflake' };
  }
  return { text: label, short: label, icon: ICON[season] };
}
