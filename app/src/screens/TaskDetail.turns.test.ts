// Taking turns (D-350) on the task page.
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

describe('Task page: take turns (D-350)', () => {
  beforeEach(() => {
    cleanup();
    app.status = { me: { role: 'owner' } } as never;
  });

  it('saves the people in the order ticked, and says who is next', async () => {
    let turns: { id: string; name: string }[] = [];
    const fake = backend({
      task: () => detail({ turns, next_turn: turns.length ? 'Sam' : null }),
      members: () => [
        { id: 'm1', name: 'Alex', role: 'owner', is_person: true },
        { id: 'm2', name: 'Sam', role: 'member', is_person: true },
        { id: 'ha', name: 'Home Assistant', role: 'member', is_person: false },
      ],
      review: (a: { members: string[] }) => {
        turns = a.members.map((id) => ({ id, name: id === 'm1' ? 'Alex' : 'Sam' }));
        return card();
      },
    });
    useBackend(fake);
    render(TaskDetail, { id: 't1' });
    await fireEvent.click(await screen.findByTestId('turns-open'));
    const sheet = await screen.findByTestId('turns');
    await waitFor(() => expect(sheet.textContent).toMatch(/Sam/));
    expect(sheet.textContent).not.toMatch(/Home Assistant/);
    const save = screen.getByRole('button', { name: 'Save turns' }) as HTMLButtonElement;
    await fireEvent.click(screen.getByLabelText(/Sam/));
    expect(save.disabled).toBe(true);
    expect(screen.getByText('Choose at least one more person.')).toBeTruthy();
    await fireEvent.click(screen.getByLabelText(/Alex/));
    await fireEvent.click(save);
    await waitFor(() =>
      expect(fake.calls.find((c) => c.cmd === 'review')!.args).toEqual({ id: 't1', action: 'set_turns', members: ['m2', 'm1'] }),
    );
    await waitFor(() => expect(screen.getByText(/then Sam \(taking turns\)/)).toBeTruthy());
  });
});
