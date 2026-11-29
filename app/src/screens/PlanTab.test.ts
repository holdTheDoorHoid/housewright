import { describe, it, expect } from 'vitest';
import { render, screen, fireEvent, cleanup } from '@testing-library/svelte';
import PlanTab from './PlanTab.svelte';
import { useBackend } from '../lib/api';
import { FakeBackend } from '../lib/api/fake';
import { card } from '../lib/test-data';

describe('Plan: every task in one place', () => {
  it('lists switched-on tasks with how often and whose, and switches to the suggestions', async () => {
    cleanup();
    useBackend(
      new FakeBackend({
        starting_plan: () => ({
          switched_on: [
            { card: card({ id: 'a', title: 'Test the smoke alarm', schedule_text: 'every month', owner_name: 'Alex' }), why: null, source: null },
          ],
          things_recorded: 3,
          new_things: 0,
          suggested_count: 7,
          climate: null,
        }),
        all_suggested: () => [
          { item_id: 'i1', item_name: 'Gutters', category: null, tasks: [{ card: card({ id: 'g', title: 'Clean the gutters' }), why: null, source: null }] },
        ],
      }),
    );
    render(PlanTab);
    expect((await screen.findByTestId('plan-on')).textContent).toMatch(/Test the smoke alarm[\s\S]*every month · Alex/);
    await fireEvent.click(screen.getByRole('button', { name: 'Suggested (7)' }));
    expect(await screen.findByText('Clean the gutters')).toBeTruthy();
  });
});
