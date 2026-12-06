import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor, cleanup } from '@testing-library/svelte';
import Today from './Today.svelte';
import { useBackend } from '../lib/api';
import { FakeBackend } from '../lib/api/fake';
import { card, today } from '../lib/test-data';
import { app } from '../lib/state.svelte';

describe('Today', () => {
  beforeEach(() => {
    app.toast = null;
  });

  it('lists due tasks with a one-tap Done that asks nothing first (P1)', async () => {
    let done = false;
    const fake = new FakeBackend({
      today: () => (done ? today({ tasks: [] }) : today()),
      complete: () => {
        done = true;
        return { completion_id: 'c1', card: card({ state: 'scheduled' }) };
      },
      reminder_plan: () => [],
    });
    useBackend(fake);
    render(Today);
    const button = await screen.findByRole('button', { name: 'Done: Test the smoke alarm' });
    // One line of details; the thing is not repeated when the title names it.
    // "Due now" goes without saying on Today: kept for screen readers only.
    expect(screen.getByTestId('task-details').textContent).toBe('Hallway, Due now');
    expect(screen.getByTestId('task-details').querySelector('.visually-hidden')?.textContent).toBe(', Due now');
    expect(screen.getByTestId('task-details').textContent).not.toContain('Smoke alarm');
    await fireEvent.click(button);
    await waitFor(() => expect(fake.calls.some((c) => c.cmd === 'complete')).toBe(true));
    expect(fake.calls.find((c) => c.cmd === 'complete')!.args).toEqual({ id: 't1' });
    // Afterwards: a note is offered, never required, and Undo is there.
    await waitFor(() => expect(app.toast?.text).toBe('Done: Test the smoke alarm.'));
    expect(app.toast?.actions?.map((a) => a.label)).toEqual(['Add details', 'Undo']);
    await screen.findByText('Nothing needs doing right now.');
  });

  it('after a lapse shows welcome back with the top few, not an overdue count (P10)', async () => {
    const focus = [
      card({ id: 'a', title: 'Test the smoke alarm', state: 'overdue' }),
      card({ id: 'b', title: 'Test the sump pump', state: 'overdue' }),
    ];
    const fake = new FakeBackend({
      today: () =>
        today({
          tasks: focus,
          lapsed: true,
          welcome_back: { focus, others_overdue: 34 },
        }),
      mark_seen: () => null,
    });
    useBackend(fake);
    render(Today);
    expect(await screen.findByText('Welcome back')).toBeTruthy();
    expect(screen.getByText(/the 2 things/)).toBeTruthy();
    expect(document.body.textContent).not.toMatch(/34|overdue/i);
    await fireEvent.click(screen.getByRole('button', { name: 'Show my full list' }));
    await waitFor(() => expect(fake.calls.some((c) => c.cmd === 'mark_seen')).toBe(true));
    expect(await screen.findByRole('list', { name: 'Due now and soon' })).toBeTruthy();
  });

  it('with nothing switched on, points to adding a thing', async () => {
    useBackend(new FakeBackend({ today: () => today({ tasks: [], active_count: 0 }) }));
    render(Today);
    expect(await screen.findByText('No tasks are switched on yet.')).toBeTruthy();
    expect(screen.getByRole('link', { name: 'Add a thing' })).toBeTruthy();
  });
});

describe('Today suggestion card', () => {
  it('shows one suggestion with Add, Not for us and Later', async () => {
    const s = {
      key: 'ask:hose-bibs',
      action: { kind: 'add_thing' as const, template: 'hose-bibs', name: 'Outdoor hose taps' },
      title: 'Do you have outdoor taps?',
      body: 'If so, winterise them before the first frost.',
      why: 'Water left in the pipe can freeze.',
      source: 'common plumber guidance',
      add_label: 'Yes, add it',
      priority: 'property_loss' as const,
      seasonal: true,
    };
    let answered = false;
    const fake = new FakeBackend({
      today: () => today({ suggestion: answered ? null : s }),
      answer_suggestion: () => {
        answered = true;
        return { switched_on: [card({ title: 'Winterise the outdoor hose taps' })] };
      },
    });
    useBackend(fake);
    render(Today);
    expect(await screen.findByText('Do you have outdoor taps?')).toBeTruthy();
    expect(screen.getAllByTestId('suggestion')).toHaveLength(1);
    expect(screen.getByRole('button', { name: 'Not for us' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Later' })).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Yes, add it' }));
    await waitFor(() => expect(fake.calls.find((c) => c.cmd === 'answer_suggestion')!.args).toEqual({ key: 'ask:hose-bibs', answer: 'added' }));
    await waitFor(() => expect(app.toast?.text).toContain('Winterise the outdoor hose taps'));
  });

  it('before the home questions, offers them', async () => {
    useBackend(new FakeBackend({ today: () => today({ tasks: [], active_count: 0, has_profile: false }) }));
    render(Today);
    expect(await screen.findByRole('link', { name: 'Answer the home questions' })).toBeTruthy();
  });

  it('a strong recall gets the card; brand-only matches get only a quiet line (D-153)', async () => {
    useBackend(new FakeBackend({ today: () => today({ recall_matches: 0, recall_quiet: 2 }) }));
    const { unmount } = render(Today);
    const quiet = await screen.findByTestId('recall-quiet-card');
    expect(quiet.textContent).toMatch(/2 things have a brand with recalls but no\s+model number/);
    expect(screen.queryByTestId('recall-card')).toBeNull();
    unmount();
    useBackend(new FakeBackend({ today: () => today({ recall_matches: 1, recall_quiet: 2 }) }));
    render(Today);
    expect((await screen.findByTestId('recall-card')).textContent).toMatch(/names the model/);
    // The strong card takes the place; the quiet line waits on the Recalls screen.
    expect(screen.queryByTestId('recall-quiet-card')).toBeNull();
  });

  it('"Do one now" shows one task, its steps one at a time, and lets you pass', async () => {
    cleanup();
    const tasks = [
      card({ id: 'a', title: 'Test the smoke alarm', minutes: 5 }),
      card({ id: 'b', title: 'Test the sump pump', minutes: 10 }),
    ];
    useBackend(
      new FakeBackend({
        today: () => today({ tasks }),
        task: (a: { id: string }) => ({
          card: tasks.find((t) => t.id === a.id)!,
          steps: ['Press and hold the test button.', 'Listen for the beep.'],
          why: null, source: null, source_link: null, interval: '1 month', paused: false,
          not_applicable: false, completions: [], completion_fields: [], needs: [], waiting_for_store: false,
        }),
      }),
    );
    render(Today);
    // Its own row, named for what it does (D-371).
    expect((await screen.findByTestId('do-one-now')).textContent?.trim()).toBe('Walk me through one job');
    await fireEvent.click(await screen.findByTestId('do-one-now'));
    expect(await screen.findByText('Just this one')).toBeTruthy();
    expect(screen.queryByRole('list', { name: 'Due now and soon' })).toBeNull();
    expect(screen.getByRole('heading', { name: 'Test the smoke alarm' })).toBeTruthy();
    await fireEvent.click(await screen.findByRole('button', { name: 'Start: step 1 of 2' }));
    expect(screen.getByTestId('focus-step').textContent).toBe('Press and hold the test button.');
    await fireEvent.click(screen.getByRole('button', { name: 'Next step' }));
    expect(screen.getByTestId('focus-step').textContent).toBe('Listen for the beep.');
    await fireEvent.click(screen.getByRole('button', { name: 'Not this one' }));
    expect(await screen.findByRole('heading', { name: 'Test the sump pump' })).toBeTruthy();
  });

  it('brings a warranty ending soon and things to buy to Today, and offers Later under Done', async () => {
    cleanup();
    useBackend(
      new FakeBackend({
        today: () => today(),
        warranties: () => ({
          today: '2026-11-27',
          ending_soon: [{ item_id: 'wh', name: 'Water heater', room_name: 'Basement', ends: '2026-12-27', months: 72, state: 'ending_soon', days_left: 30, provider: null, transferable: false, register_url: null, has_reference: false }],
          active: [], ended: [], without: 0,
        }),
        shopping_list: () => ({ task_property: {}, days: 21, groups: [], to_buy: 2, waiting: [] }),
      }),
    );
    render(Today);
    expect((await screen.findByTestId('warranty-card')).textContent).toMatch(/Water heater: warranty ends in 30 days/);
    expect((await screen.findByTestId('shopping-card')).textContent).toMatch(/2 things to buy/);
    expect(screen.getByRole('link', { name: 'Later: Test the smoke alarm' }).getAttribute('href')).toBe('#/task/t1/reschedule');
  });

  it('says whose job each task is once two people share the home, and narrows to Mine (P8)', async () => {
    cleanup();
    try {
      localStorage.removeItem('hw-today-mine');
    } catch {
      /* no storage */
    }
    const people = [
      { id: 'm1', name: 'Alex', role: 'owner', reminders: {}, is_person: true },
      { id: 'm2', name: 'Sam', role: 'member', reminders: {}, is_person: true },
      { id: 'ha', name: 'Home Assistant', role: 'member', reminders: {}, is_person: false },
    ];
    app.status = { me: { id: 'm1', name: 'Alex' } } as never;
    const fake = new FakeBackend({
      today: () =>
        today({
          tasks: [
            card({ id: 'a', title: 'Test the smoke alarm', owner_id: 'm1', owner_name: 'Alex' }),
            card({ id: 'b', title: 'Clean the gutters', owner_id: 'm2', owner_name: 'Sam' }),
          ],
        }),
      members: () => people,
    });
    useBackend(fake);
    render(Today);
    await waitFor(() => expect(screen.getAllByTestId('task-owner').map((e) => e.textContent)).toEqual(['· You', '· Sam']));
    await fireEvent.click(screen.getByRole('button', { name: 'Mine' }));
    expect(screen.queryByText('Clean the gutters')).toBeNull();
    expect(screen.getByText('Test the smoke alarm')).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Everyone' }));
    expect(screen.getByText('Clean the gutters')).toBeTruthy();
    app.status = null;
  });

  it('shows no names when one person lives alone (the Home Assistant bridge is not a person)', async () => {
    cleanup();
    const fake = new FakeBackend({
      today: () => today(),
      members: () => [
        { id: 'm1', name: 'Alex', role: 'owner', reminders: {}, is_person: true },
        { id: 'ha', name: 'Home Assistant', role: 'member', reminders: {}, is_person: false },
      ],
    });
    useBackend(fake);
    render(Today);
    await screen.findByText('Test the smoke alarm');
    expect(screen.queryByTestId('task-owner')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Mine' })).toBeNull();
  });

  it('says quietly when tasks could not be shown, and only then', async () => {
    useBackend(new FakeBackend({ today: () => today() }));
    const { unmount } = render(Today);
    await screen.findAllByRole('button', { name: 'Done: Test the smoke alarm' });
    expect(screen.queryByTestId('skipped-tasks')).toBeNull();
    unmount();
    useBackend(new FakeBackend({ today: () => today({ skipped_tasks: 1 }) }));
    render(Today);
    const line = await screen.findByTestId('skipped-tasks');
    expect(line.textContent).toMatch(/1 task could not be shown because part of\s+its record could not be read/);
  });
});

describe('Today: Get to know your home card (D-369)', () => {
  const deep = (answered: number) => ({
    property_name: 'Home',
    can_edit: true,
    answered,
    total: 60,
    sections: [],
    rooms: [],
    things: [],
  });
  beforeEach(() => {
    cleanup();
    try {
      localStorage.removeItem('hw-deep-later');
    } catch {
      /* no storage */
    }
  });

  it('offers it after first run with Start and Not now; Not now hides it', async () => {
    useBackend(new FakeBackend({ today: () => today(), deep_questions: () => deep(3) }));
    render(Today);
    const c = await screen.findByTestId('deep-card');
    expect(c.textContent).toContain('3 of 60 answered');
    expect(screen.getByRole('link', { name: 'Start' }).getAttribute('href')).toBe('#/deep');
    await fireEvent.click(screen.getByRole('button', { name: 'Not now' }));
    expect(screen.queryByTestId('deep-card')).toBeNull();
    expect(Number(localStorage.getItem('hw-deep-later'))).toBeGreaterThan(0);
  });

  it('stays away once half is answered', async () => {
    useBackend(new FakeBackend({ today: () => today(), deep_questions: () => deep(30) }));
    render(Today);
    await screen.findByText('Today');
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByTestId('deep-card')).toBeNull();
  });
});
