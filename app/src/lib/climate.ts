// What a ZIP code's climate means for seasonal jobs, in plain words. Shared by
// the home questions, the starting plan and Home details (D-368).

import type { ClimateInfo } from './api';

/** While typing a ZIP code: "Average first frost around …". */
export function climateText(c: ClimateInfo): string {
  if (!c.first_frost) return 'Frost is rare here, so there is no frost date to plan around.';
  const base = `Average first frost around ${c.first_frost}, last frost around ${c.last_frost}.`;
  return c.freezes ? base : `${base} Hard freezes are not normal here, so pipes rarely need winterising.`;
}

/** Once saved: "Seasonal jobs follow 19103: first frost around …". */
export function climateLine(c: ClimateInfo | null): string | null {
  if (!c) return null;
  if (!c.first_frost) return `Frost is rare at ${c.lookup.zip}, so frost jobs are left out.`;
  const base = `Seasonal jobs follow ${c.lookup.zip}: first frost around ${c.first_frost}, last frost around ${c.last_frost}.`;
  return c.freezes ? base : `${base} Hard freezes are not normal there, so pipe winterising is left out.`;
}

/** Whether `z` looks like a US ZIP code (five digits, optionally ZIP+4). */
export function zipLooksRight(z: string): boolean {
  return /^\d{5}(-\d{4})?$/.test(z.trim());
}

export const ZIP_SHAPE_NOTE = 'A ZIP code is five digits.';
export const ZIP_UNKNOWN_NOTE = 'We do not have climate data for that ZIP code. Seasonal jobs will use general dates.';
