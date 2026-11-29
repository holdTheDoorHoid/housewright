import { describe, it, expect } from 'vitest';
import { render, screen, fireEvent, cleanup } from '@testing-library/svelte';
import Search from './Search.svelte';
import { useBackend } from '../lib/api';
import { FakeBackend } from '../lib/api/fake';

describe('Search (D-320)', () => {
  it('groups what it finds and links each result to its page', async () => {
    cleanup();
    const fake = new FakeBackend({
      search: () => [
        { kind: 'thing', id: 'i1', title: 'Furnace', detail: 'Carrier 59SC5A060E17', open: 'thing/i1' },
        { kind: 'job', id: 'c1', title: 'Replace the filter', detail: 'Done Nov 27, 2026: part FPR-1900', open: 'task/t1' },
      ],
    });
    useBackend(fake);
    render(Search);
    await fireEvent.input(screen.getByLabelText('Search for'), { target: { value: 'carrier' } });
    const things = await screen.findByTestId('search-thing');
    expect(things.querySelector('a')?.getAttribute('href')).toBe('#/thing/i1');
    expect(screen.getByTestId('search-job').textContent).toMatch(/FPR-1900/);
    expect(fake.calls.find((c) => c.cmd === 'search')?.args).toEqual({ q: 'carrier' });
  });
});
