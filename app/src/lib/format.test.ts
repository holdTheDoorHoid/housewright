import { describe, it, expect } from 'vitest';
import { dueText, daysBetween, shortDate, ageText } from './format';
import { card } from './test-data';

describe('format', () => {
  it('counts days across months', () => {
    expect(daysBetween('2026-11-27', '2026-12-02')).toBe(5);
    expect(daysBetween('2026-12-02', '2026-11-27')).toBe(-5);
  });
  it('words due dates calmly', () => {
    const t = '2026-11-27';
    expect(dueText(card({ due: '2026-11-27' }), t)).toBe('Due today');
    expect(dueText(card({ due: '2026-11-28' }), t)).toBe('Due tomorrow');
    expect(dueText(card({ due: '2026-12-02' }), t)).toBe('Due in 5 days');
    expect(dueText(card({ due: '2026-11-01', state: 'overdue' }), t)).toBe('Was due Nov 1');
    expect(dueText(card({ due: '2026-12-05', state: 'snoozed' }), t)).toBe('Moved to Dec 5');
    expect(shortDate('2027-01-03', t)).toBe('Jan 3, 2027');
  });
  it('never calls a task late while its window is still open', () => {
    const t = '2026-11-27';
    // A seasonal task switched on mid-season: due Sep 1, window open to Dec 15.
    expect(dueText(card({ due: '2026-09-01', state: 'due', overdue_after: '2026-12-15' }), t)).toBe(
      'Due now · any time before Dec 15',
    );
    expect(dueText(card({ due: '2026-11-20', state: 'due', overdue_after: null }), t)).toBe('Due now');
    expect(dueText(card({ due: '2026-09-01', state: 'overdue' }), t)).toBe('Was due Sep 1');
  });
  it('says how old a thing is in whole years', () => {
    expect(ageText('2017-05-12', '2026-11-27')).toBe('9 years old');
    expect(ageText('2017-12-01', '2026-11-27')).toBe('8 years old');
    expect(ageText('2025-11-27', '2026-11-27')).toBe('1 year old');
    expect(ageText('2026-06-01', '2026-11-27')).toBe('under a year old');
  });
});

import { everyText, longDate } from './format';
describe('D-371 wording', () => {
  it('"every 1 month" reads "every month"', () => {
    expect(everyText('every 1 month')).toBe('every month');
    expect(everyText('Every 1 year, in October')).toBe('Every year, in October');
    expect(everyText('every 3 months')).toBe('every 3 months');
    expect(everyText('every 12 months')).toBe('every 12 months');
  });
  it('the date above Today', () => {
    expect(longDate(new Date(2026, 11, 5))).toBe('Saturday, December 5');
  });
});
