import { describe, it, expect, afterEach } from 'vitest';
import { render, screen, cleanup } from '@testing-library/svelte';
import TaskRow from './TaskRow.svelte';
import { card } from '../lib/test-data';
import { todayStr } from '../lib/format';

describe('TaskRow (D-371)', () => {
  afterEach(cleanup);

  it('has a Done button and a bordered Later button, each with its word', () => {
    render(TaskRow, { card: card({ category: 'safety' }) });
    const done = screen.getByRole('button', { name: 'Done: Test the smoke alarm' });
    expect(done.textContent?.trim()).toBe('Done');
    expect(done.classList.contains('primary')).toBe(true);
    const later = screen.getByRole('link', { name: 'Later: Test the smoke alarm' });
    expect(later.textContent?.trim()).toBe('Later');
    expect(later.getAttribute('href')).toBe('#/task/t1/reschedule');
    // Later is a real bordered button, not a filled one: one filled per card.
    expect(later.classList.contains('button')).toBe(true);
    expect(later.classList.contains('primary')).toBe(false);
    const row = screen.getByTestId('task-row');
    expect(row.querySelectorAll('.primary')).toHaveLength(1);
    // The icons beside the words are decorative.
    expect(done.querySelector('[data-icon="check"]')?.getAttribute('aria-hidden')).toBe('true');
    expect(later.querySelector('[data-icon="clock"]')?.getAttribute('aria-hidden')).toBe('true');
  });

  it("shows its thing's section: the icon chip and the name above the title", () => {
    render(TaskRow, { card: card({ category: 'plumbing', title: 'Flush the water heater' }) });
    const row = screen.getByTestId('task-row');
    expect(row.classList.contains('sec-water')).toBe(true);
    expect(screen.getByTestId('task-section').textContent).toBe('Water');
    expect(row.querySelector('.chip [data-icon="droplet"]')).toBeTruthy();
  });

  it('a task with no thing is Other, in slate', () => {
    render(TaskRow, { card: card({ category: null, item_id: null, item_name: null }) });
    expect(screen.getByTestId('task-row').classList.contains('sec-slate')).toBe(true);
    expect(screen.getByTestId('task-section').textContent).toBe('Other');
  });

  it('coming up: no buttons', () => {
    render(TaskRow, { card: card(), showDone: false });
    expect(screen.queryByRole('button')).toBeNull();
    expect(screen.queryByRole('link', { name: /^Later/ })).toBeNull();
  });

  it('on Today, "Due today" is left to screen readers; other wording stays', () => {
    const t = todayStr();
    render(TaskRow, { card: card({ due: t, state: 'due', priority: 'efficiency' }), quietDue: true });
    const details = screen.getByTestId('task-details');
    expect(details.querySelector('.visually-hidden')?.textContent).toBe(', Due today');
    expect(details.querySelector('.due')).toBeNull();
    cleanup();
    const later = new Date();
    later.setDate(later.getDate() + 3);
    render(TaskRow, { card: card({ due: todayStr(later), state: 'due_soon', priority: 'efficiency' }), quietDue: true });
    expect(screen.getByTestId('task-details').querySelector('.due')?.textContent).toContain('Due in 3 days');
  });

  it('one line of details, without repeating the thing the title names', () => {
    render(TaskRow, { card: card({ title: 'Test the CO alarm', item_name: 'CO alarm', room_name: 'Hallway' }) });
    expect(screen.getByTestId('task-details').textContent).not.toContain('CO alarm');
    cleanup();
    render(TaskRow, { card: card({ title: 'Flush it', item_name: 'Water heater', room_name: 'Basement' }) });
    expect(screen.getByTestId('task-details').textContent).toMatch(/^Basement · Water heater · /);
  });
});
