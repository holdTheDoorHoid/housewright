import { describe, it, expect, beforeEach } from 'vitest';
import { cardDue, LATER_DAYS, markSkipped, skipped, startAt } from './deep';
import type { DeepQuestions, DeepSection } from './api';

const DAY = 86_400_000;
const d = (answered: number, total: number, can_edit = true) =>
  ({ answered, total, can_edit, sections: [], rooms: [], things: [], property_name: 'Home' }) as DeepQuestions;

describe('Get to know your home: the Today card (D-369)', () => {
  it('shows only after first run, for people who may answer, until about half is answered', () => {
    expect(cardDue(d(0, 60), true, 0, null)).toBe(true);
    expect(cardDue(d(0, 60), false, 0, null)).toBe(false);
    expect(cardDue(d(0, 60, false), true, 0, null)).toBe(false);
    expect(cardDue(d(29, 60), true, 0, null)).toBe(true);
    expect(cardDue(d(30, 60), true, 0, null)).toBe(false);
    expect(cardDue(null, true, 0, null)).toBe(false);
  });

  it('"Not now" hides it for 30 days, then it comes back', () => {
    const later = 1_000 * DAY;
    expect(cardDue(d(0, 60), true, later + 29 * DAY, later)).toBe(false);
    expect(cardDue(d(0, 60), true, later + LATER_DAYS * DAY, later)).toBe(true);
  });
});

describe('skipped questions', () => {
  beforeEach(() => {
    try {
      localStorage.removeItem('hw-deep-skipped');
    } catch {
      /* no storage */
    }
  });

  const q = (key: string, answered: boolean) => ({ key, answered }) as DeepSection['questions'][number];
  const s = { questions: [q('a', true), q('b', false), q('c', false)] } as DeepSection;

  it('starts at the first question neither answered nor skipped', () => {
    expect(startAt(s, new Set())).toBe(1);
    expect(startAt(s, new Set(['b']))).toBe(2);
    expect(startAt(s, new Set(['b', 'c']))).toBe(0);
  });

  it('remembers skips on this device and forgets them once answered', () => {
    markSkipped('b');
    expect(skipped().has('b')).toBe(true);
    markSkipped('b', false);
    expect(skipped().has('b')).toBe(false);
  });
});
