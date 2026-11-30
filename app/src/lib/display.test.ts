import { describe, it, expect, beforeEach } from 'vitest';
import { loadDisplay, saveDisplay, applyDisplay } from './display';
import { dueBar } from './format';
import { card } from './test-data';

describe('text size, contrast and date style (D-324, D-351)', () => {
  beforeEach(() => {
    localStorage.clear();
    applyDisplay({ text: 'standard', contrast: false, dates: 'dates' });
  });
  it('starts standard and remembers a choice on this device', () => {
    expect(loadDisplay()).toEqual({ text: 'standard', contrast: false, dates: 'dates' });
    saveDisplay({ text: 'largest', contrast: true, dates: 'bar' });
    expect(document.documentElement.dataset.text).toBe('largest');
    expect(document.documentElement.dataset.contrast).toBe('high');
    expect(document.documentElement.dataset.dates).toBe('bar');
    expect(loadDisplay()).toEqual({ text: 'largest', contrast: true, dates: 'bar' });
    saveDisplay({ text: 'standard', contrast: false, dates: 'dates' });
    expect(document.documentElement.dataset.dates).toBeUndefined();
  });
  it('ignores anything it does not know', () => {
    localStorage.setItem('hw-display', '{"text":"huge","contrast":"yes","dates":"dials"}');
    expect(loadDisplay()).toEqual({ text: 'standard', contrast: false, dates: 'dates' });
    localStorage.setItem('hw-display', 'not json');
    expect(loadDisplay()).toEqual({ text: 'standard', contrast: false, dates: 'dates' });
  });
});

describe('the getting-due bar (D-351)', () => {
  const filter = (over = {}) =>
    card({ priority: 'efficiency', state: 'scheduled', since: '2026-09-01', due: '2026-12-01', ...over });
  it('fills from the start of the round with calm words', () => {
    expect(dueBar(filter(), '2026-09-15')).toMatchObject({ words: 'Not yet' });
    expect(dueBar(filter(), '2026-10-20')).toMatchObject({ words: 'Getting due' });
    expect(dueBar(filter(), '2026-11-25')).toMatchObject({ words: 'Nearly due' });
    expect(dueBar(filter({ state: 'due' }), '2026-12-01')).toMatchObject({ fraction: 1, words: 'Ready to do' });
    expect(dueBar(filter({ state: 'overdue' }), '2027-01-10')).toMatchObject({ fraction: 1, words: 'Ready to do' });
    expect(dueBar(filter(), '2026-10-16')!.fraction).toBeCloseTo(0.5, 1);
  });
  it('keeps the date where a bar would mislead', () => {
    expect(dueBar(filter({ priority: 'life_safety' }), '2026-10-20')).toBeNull();
    expect(dueBar(filter({ since: null }), '2026-10-20')).toBeNull();
    expect(dueBar(filter({ state: 'snoozed' }), '2026-10-20')).toBeNull();
    expect(dueBar(filter({ state: 'paused' }), '2026-10-20')).toBeNull();
  });
});
