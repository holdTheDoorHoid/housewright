// Landlord basics (D-326 to D-330): a unit on every card, report and cost;
// the alert's link; tenant links until move-out; one contractor's jobs;
// the smoke and CO alarm log.
import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen, fireEvent, cleanup, waitFor } from '@testing-library/svelte';
import { useBackend } from '../lib/api';
import { FakeBackend } from '../lib/api/fake';
import { app, noticeHash } from '../lib/state.svelte';
import { placeText } from '../lib/format';
import { card } from '../lib/test-data';
import PlanTab from './PlanTab.svelte';
import Reports from './Reports.svelte';
import AlarmLog from './AlarmLog.svelte';
import Links from './Links.svelte';

const row = (over: Record<string, unknown>) => ({
  id: 'r1',
  kind: 'report',
  link_label: 'Tenants at 12 Oak Street',
  property_name: '12 Oak Street',
  unit_id: null,
  unit_name: null,
  received_at: '2026-11-29T12:00:00Z',
  area: 'Kitchen',
  urgency: 'soon',
  text: 'The tap drips',
  photos: 0,
  done: false,
  status: 'new',
  status_label: 'New',
  task_id: null,
  ...over,
});

describe('landlord basics', () => {
  beforeEach(() => {
    cleanup();
    app.status = { properties: [{ id: 'p1', name: '12 Oak Street', time_zone: 'America/New_York' }] } as never;
  });

  it('names the unit first wherever a task is shown', () => {
    expect(placeText({ unit_name: '2B', room_name: 'Kitchen', item_name: 'Smoke alarm' })).toBe('2B · Kitchen · Smoke alarm');
    expect(placeText({ room_name: 'Kitchen', item_name: null })).toBe('Kitchen');
  });

  it('opens a new report from its alert', () => {
    expect(noticeHash('report/abc')).toBe('#/report/abc');
    expect(noticeHash('reports')).toBe('#/reports');
  });

  it('filters the plan by unit, only when tasks are on units', async () => {
    useBackend(
      new FakeBackend({
        starting_plan: () => ({
          switched_on: [
            { card: card({ id: 'a', title: 'Test alarm 2B', unit_id: 'u2', unit_name: '2B' }), why: null, source: null },
            { card: card({ id: 'b', title: 'Test alarm 1A', unit_id: 'u1', unit_name: '1A' }), why: null, source: null },
            { card: card({ id: 'c', title: 'Bleed the boiler' }), why: null, source: null },
          ],
          things_recorded: 3,
          new_things: 0,
          suggested_count: 0,
          climate: null,
        }),
      }),
    );
    render(PlanTab);
    const list = await screen.findByTestId('plan-on');
    expect(list.textContent).toMatch(/2B · every 1 month/);
    const pick = screen.getByTestId('plan-unit') as HTMLSelectElement;
    await fireEvent.change(pick, { target: { value: 'u2' } });
    expect(list.textContent).toContain('Test alarm 2B');
    expect(list.textContent).not.toContain('Test alarm 1A');
    await fireEvent.change(pick, { target: { value: 'shared' } });
    expect(list.textContent).toContain('Bleed the boiler');
    expect(list.textContent).not.toContain('Test alarm 2B');
  });

  it('shows no unit filter on the plan for a house without units', async () => {
    useBackend(
      new FakeBackend({
        starting_plan: () => ({
          switched_on: [{ card: card({ id: 'a' }), why: null, source: null }],
          things_recorded: 1,
          new_things: 0,
          suggested_count: 0,
          climate: null,
        }),
      }),
    );
    render(PlanTab);
    await screen.findByTestId('plan-on');
    expect(screen.queryByTestId('plan-unit')).toBeNull();
  });

  it('names and filters reports by unit', async () => {
    useBackend(
      new FakeBackend({
        reports: () => [
          row({ id: 'r1', unit_id: 'u2', unit_name: '2B', text: 'Leak under the sink' }),
          row({ id: 'r2', unit_id: 'u1', unit_name: '1A', text: 'Door sticks' }),
        ],
        links_status: () => ({ last_error: null, refused: 0 }),
      }),
    );
    render(Reports);
    const list = await screen.findByTestId('reports');
    await waitFor(() => expect(screen.getAllByTestId('report-unit').length).toBe(2));
    await fireEvent.change(screen.getByTestId('reports-unit'), { target: { value: 'u1' } });
    expect(list.textContent).toContain('Door sticks');
    expect(list.textContent).not.toContain('Leak under the sink');
  });

  it('lists alarm tests per unit, and says plainly when there are none', async () => {
    const fake = new FakeBackend({
      alarm_log: (a: { unit_id?: string }) => ({
        property_id: 'p1',
        property_name: '12 Oak Street',
        unit_id: a.unit_id ?? null,
        unit_name: a.unit_id ? '2B' : null,
        units: [{ id: 'u2', name: '2B', room_ids: [] }],
        alarms: 2,
        lines: a.unit_id
          ? []
          : [
              {
                completion_id: 'c1',
                date: '2026-11-01',
                kind: 'smoke',
                kind_label: 'Smoke alarm',
                alarm: 'Smoke alarm',
                room: 'Hallway',
                unit_name: '2B',
                task: 'Test the smoke alarm',
                result: 'pass',
                who: 'Ana',
              },
            ],
        filename: 'alarm-log.csv',
      }),
    });
    useBackend(fake);
    render(AlarmLog);
    const table = await screen.findByTestId('alarm-log');
    expect(table.textContent).toMatch(/Smoke alarm, Hallway[\s\S]*2B[\s\S]*Test the smoke alarm[\s\S]*Passed[\s\S]*Ana/);
    await fireEvent.change(screen.getByTestId('alarm-unit'), { target: { value: 'u2' } });
    expect(await screen.findByTestId('alarm-empty')).toBeTruthy();
    expect(screen.getByTestId('alarm-where').textContent).toBe('12 Oak Street, 2B');
    expect(fake.calls.some((c) => c.cmd === 'alarm_log' && (c.args as { unit_id?: string }).unit_id === 'u2')).toBe(true);
  });

  it('makes a tenant link that lasts until move-out', async () => {
    const fake = new FakeBackend({
      share_links: () => [],
      links_status: () => ({ last_error: null, refused: 0 }),
      properties: () => [{ id: 'p1', name: '12 Oak Street', units: [], rooms: [], things: 0, has_profile: true }],
      link_options: () => ({ property_id: 'p1', title: '12 Oak Street', areas: ['Kitchen'], emergency: [], sync_ready: true, server: 'https://s' }),
      create_report_link: () => ({ id: 'l1', url: null, qr_svg: null }),
    });
    useBackend(fake);
    render(Links);
    await fireEvent.click(await screen.findByTestId('new-report-link'));
    const box = await screen.findByTestId('until-move-out');
    await fireEvent.click(box);
    expect(screen.queryByLabelText('Works for')).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Make the link' }));
    await waitFor(() => expect(fake.calls.some((c) => c.cmd === 'create_report_link')).toBe(true));
    const args = fake.calls.find((c) => c.cmd === 'create_report_link')!.args as { until_move_out?: boolean; days?: number };
    expect(args.until_move_out).toBe(true);
    expect(args.days).toBeUndefined();
  });
});
