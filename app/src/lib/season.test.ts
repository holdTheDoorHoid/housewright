import { describe, it, expect } from 'vitest';
import { seasonLine } from './season';
import type { ClimateInfo } from './api';

// Philadelphia (19103): first frost around Nov 5 (day 309), last around
// Apr 4 (day 94).
const philly: ClimateInfo = {
  lookup: {
    zip: '19103',
    matched_zip: '19103',
    approximate: false,
    climate: { hemisphere: 'north', first_frost_doy: 309, last_frost_doy: 94, hard_freeze: true },
  },
  first_frost: 'Nov 5',
  last_frost: 'Apr 4',
  freezes: true,
};
const d = (s: string) => new Date(`${s}T12:00:00`);

describe('the season line (D-371)', () => {
  it('names the season and the frost landmark', () => {
    expect(seasonLine(d('2026-12-05'), philly)).toMatchObject({ text: 'Early winter · frost likely until around Apr 4', icon: 'snowflake' });
    expect(seasonLine(d('2026-10-10'), philly)).toMatchObject({ text: 'Mid fall · first frost around Nov 5', icon: 'snowflake' });
    expect(seasonLine(d('2026-07-20'), philly)).toMatchObject({ text: 'Mid summer', icon: 'sun' });
    expect(seasonLine(d('2026-05-02'), philly)).toMatchObject({ text: 'Late spring', icon: 'sprout' });
    expect(seasonLine(d('2026-02-20'), philly).text).toBe('Late winter · frost likely until around Apr 4');
  });

  it('with no frost dates, just the season', () => {
    const warm = { ...philly, first_frost: null, last_frost: null, lookup: { ...philly.lookup, climate: { hemisphere: 'north' as const } } };
    expect(seasonLine(d('2026-09-15'), warm)).toMatchObject({ text: 'Early fall', icon: 'leaf' });
  });

  it('turns the seasons round in the southern hemisphere', () => {
    const south = { ...philly, first_frost: null, last_frost: null, lookup: { ...philly.lookup, climate: { hemisphere: 'south' as const } } };
    expect(seasonLine(d('2026-12-05'), south)).toMatchObject({ text: 'Early summer', icon: 'sun' });
    expect(seasonLine(d('2026-07-05'), south).text).toBe('Mid winter');
  });
});

describe('the short season line', () => {
  it('says the same in fewer words', () => {
    expect(seasonLine(d('2026-12-05'), philly).short).toBe('Early winter · frost to Apr 4');
    expect(seasonLine(d('2026-10-10'), philly).short).toBe('Mid fall · frost Nov 5');
    expect(seasonLine(d('2026-07-20'), philly).short).toBe('Mid summer');
  });
});
