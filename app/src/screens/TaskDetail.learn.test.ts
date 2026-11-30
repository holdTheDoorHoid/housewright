// Learn the interval (D-340): "Was it due?" on the newest record, and the
// suggestion that two answers in a row produce.
import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor, cleanup } from '@testing-library/svelte';
import TaskDetail from './TaskDetail.svelte';
import { useBackend, type TaskDetail as TD, type WasDue, type CompletionInfo } from '../lib/api';
import { FakeBackend } from '../lib/api/fake';
import { app } from '../lib/state.svelte';
import { card } from '../lib/test-data';

function completion(id: string, was_due: WasDue | null = null): CompletionInfo {
  return {
    id,
    task_id: 't1',
    task_title: 'Change the filter',
    at: '2026-11-20T10:00:00Z',
    by_name: 'Alex',
    notes: [],
    voided: false,
    attachments: [],
    costs: [],
    cost_total: null,
    values: [],
    contractor_id: null,
    contractor_name: null,
    via_link: null,
    category: 'maintenance',
    was_due,
  };
}

function detail(over: Partial<TD> = {}): TD {
  return {
    card: card({ title: 'Change the filter', priority: 'efficiency', priority_label: 'efficiency' }),
    steps: [],
    why: null,
    source: null,
    source_link: null,
    interval: '3 months',
    paused: false,
    not_applicable: false,
    completions: [completion('c2'), completion('c1', 'could_wait')],
    completion_fields: [],
    needs: [],
    waiting_for_store: false,
    asks_was_due: true,
    interval_suggestion: null,
    ...over,
  } as TD;
}

function backend(handlers: Record<string, (a: any) => unknown>) {
  return new FakeBackend(new Proxy(handlers, { get: (t, k: string) => t[k] ?? (() => null) }));
}

describe('Task page: was it due? (D-340)', () => {
  beforeEach(() => {
    cleanup();
    app.status = { me: { role: 'owner' } } as never;
  });

  it('asks only on the newest record, and one tap saves the answer', async () => {
    const after = detail({
      completions: [completion('c2', 'could_wait'), completion('c1', 'could_wait')],
      interval_suggestion: { every: '4 months', now: '3 months', longer: true, answers: 2 },
    });
    const fake = backend({ task: () => detail(), was_due: () => after });
    useBackend(fake);
    render(TaskDetail, { id: 't1' });
    const asks = await screen.findAllByTestId('was-due');
    expect(asks).toHaveLength(1);
    expect(screen.getByText('Could have waited', { selector: '.small.muted' })).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Could have waited' }));
    await waitFor(() =>
      expect(fake.calls.find((c) => c.cmd === 'was_due')!.args).toEqual({ completion_id: 'c2', answer: 'could_wait' }),
    );
    const s = await screen.findByTestId('interval-suggestion');
    expect(s.textContent).toMatch(/Twice in a row you said it could have waited\. Every 4 months instead of every 3 months\?/);
    expect(screen.getByRole('button', { name: 'Could have waited' }).getAttribute('aria-pressed')).toBe('true');
  });

  it('change or keep goes to the owner, and never for safety checks', async () => {
    let decided = false;
    const fake = backend({
      task: () =>
        decided
          ? detail({ interval: '2 months' })
          : detail({ interval_suggestion: { every: '2 months', now: '3 months', longer: false, answers: 2 } }),
      decide_interval: () => {
        decided = true;
        return detail({ interval: '2 months' });
      },
    });
    useBackend(fake);
    render(TaskDetail, { id: 't1' });
    await fireEvent.click(await screen.findByRole('button', { name: 'Change to every 2 months' }));
    await waitFor(() =>
      expect(fake.calls.find((c) => c.cmd === 'decide_interval')!.args).toEqual({ task_id: 't1', accept: true }),
    );
    await waitFor(() => expect(app.toast?.text).toBe('Now every 2 months.'));
    expect(screen.queryByTestId('interval-suggestion')).toBeNull();

    cleanup();
    useBackend(backend({ task: () => detail({ asks_was_due: false }) }));
    render(TaskDetail, { id: 't1' });
    await screen.findByText('Change the filter');
    expect(screen.queryByTestId('was-due')).toBeNull();
  });
});
