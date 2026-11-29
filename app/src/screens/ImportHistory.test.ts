import { describe, it, expect } from 'vitest';
import { render, screen, fireEvent, waitFor, cleanup } from '@testing-library/svelte';
import ImportHistory from './ImportHistory.svelte';
import { useBackend } from '../lib/api';
import { FakeBackend } from '../lib/api/fake';
import { app } from '../lib/state.svelte';

const preview = {
  rows: [
    { line: 2, date: '2026-03-14', date_text: '3/14/2026', what: 'replace furnace filter', thing: 'Furnace', cost_minor: 1250, notes: [], outcome: { kind: 'completion', task: 't1', task_title: 'Replace the furnace filter' } },
    { line: 3, date: '2009-06-01', date_text: '2009-06', what: 'Replaced the pressure tank', thing: 'Well pump', cost_minor: 64000, notes: ['Vendor: Joe'], outcome: { kind: 'note_on_thing', item: 'i2', thing_name: 'Well pump' } },
    { line: 4, date: null, date_text: 'someday', what: 'Cleaned gutters', thing: null, cost_minor: null, notes: [], outcome: { kind: 'skipped', reason: 'the date could not be read' } },
  ],
  completions: 1,
  notes: 1,
  already: 0,
  skipped: 1,
  extra_columns: ['Vendor'],
};

describe('Bring in old records (D-318)', () => {
  it('shows what each row will become, then brings in only after a yes', async () => {
    cleanup();
    const fake = new FakeBackend({
      history_import_preview: () => preview,
      history_import: () => ({ completions: 1, notes: 1, already: 0, skipped: 1 }),
      reminder_plan: () => [],
    });
    useBackend(fake);
    render(ImportHistory);
    await fireEvent.input(screen.getByLabelText('Rows'), { target: { value: 'Date,What\n3/14/2026,filter' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Look at it first' }));
    expect((await screen.findByTestId('import-summary')).textContent).toMatch(/1 done, 1 note, 1 left out/);
    expect(screen.getByText('Done: “Replace the furnace filter”')).toBeTruthy();
    expect(screen.getByText('A dated note on Well pump')).toBeTruthy();
    expect(screen.getByText(/Left out: the date could not be read/)).toBeTruthy();
    expect(fake.calls.some((c) => c.cmd === 'history_import')).toBe(false);
    await fireEvent.click(screen.getByTestId('import-go'));
    await waitFor(() => expect(app.toast?.text).toBe('Brought in: 1 job recorded as done and 1 dated note.'));
  });
});
