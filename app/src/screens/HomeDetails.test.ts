import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen, fireEvent, cleanup, within } from '@testing-library/svelte';
import HomeDetails from './HomeDetails.svelte';
import { useBackend } from '../lib/api';
import { FakeBackend } from '../lib/api/fake';
import { app } from '../lib/state.svelte';

const philly = {
  lookup: { zip: '19103', matched_zip: '19103', approximate: false, climate: { hemisphere: 'north' } },
  first_frost: 'Nov 6',
  last_frost: 'Apr 4',
  freezes: true,
};
const nyc = { ...philly, lookup: { ...philly.lookup, zip: '10001', matched_zip: '10001' }, first_frost: 'Nov 15' };

function details(over: Record<string, unknown> = {}) {
  return {
    property_id: 'p1',
    home_name: 'Home',
    zip: '10001',
    climate: nyc,
    my_name: 'Alex',
    household_name: "Alex's household",
    time_zone: 'America/New_York',
    household_time_zone: 'America/New_York',
    profile: { id: 'p1', home_type: 'house', heating: ['gas_furnace', 'heat_pump'], zip: { value: '10001', sensitivity: 'normal' }, people: { adults: 2, children: 1, pets: true } },
    can: { home: true, household: true, my_name: true },
    ...over,
  };
}

const status = { initialized: true, properties: [], me: { id: 'm', name: 'Alex', role: 'owner' } };

describe('Home details (D-368)', () => {
  beforeEach(() => {
    cleanup();
    app.status = status as never;
  });

  it('lists the ZIP code first, then the names and time zone, with current values', async () => {
    useBackend(new FakeBackend({ home_details: () => details() }));
    render(HomeDetails);
    const zip = await screen.findByTestId('hd-row-zip');
    expect(within(zip).getByText('10001')).toBeTruthy();
    expect(screen.getByTestId('frost-line').textContent).toContain('Seasonal jobs follow 10001: first frost around Nov 15');
    const labels = [...document.querySelectorAll('.label')].map((l) => l.textContent);
    expect(labels.slice(0, 5)).toEqual(['ZIP code', 'This home’s name', 'Your name', 'Household name', 'Time zone']);
    expect(screen.getByText("Alex's household")).toBeTruthy();
    expect(screen.getByText('America / New York')).toBeTruthy();
    // The answers, summarised, without the ZIP code again.
    expect(screen.getByText('A house')).toBeTruthy();
    expect(screen.getByText('Gas furnace, heat pump')).toBeTruthy();
    expect(screen.getByText('2 adults, 1 child, pets')).toBeTruthy();
    expect(screen.queryByTestId('hd-row-q-zip')).toBeNull();
    expect(screen.getAllByText('Not answered').length).toBeGreaterThan(0);
    expect(screen.getByText(/never removes anything you already have/)).toBeTruthy();
  });

  it('changes the ZIP code and says what seasonal jobs now follow', async () => {
    const fake = new FakeBackend({
      home_details: () => details(),
      climate_lookup: () => philly,
      set_zip: () => details({ zip: '19103', climate: philly }),
      status: () => status,
    });
    useBackend(fake);
    render(HomeDetails);
    const row = await screen.findByTestId('hd-row-zip');
    await fireEvent.click(within(row).getByRole('button', { name: 'Change' }));
    const input = within(row).getByLabelText('ZIP code') as HTMLInputElement;
    expect(input.value).toBe('10001');
    await fireEvent.input(input, { target: { value: '19103' } });
    await fireEvent.click(within(row).getByRole('button', { name: 'Save' }));
    const said = await within(row).findByRole('status');
    expect(said.textContent).toContain('Seasonal jobs follow 19103: first frost around Nov 6');
    expect(fake.calls.find((c) => c.cmd === 'set_zip')!.args).toEqual({ zip: '19103' });
  });

  it('refuses a ZIP code that is not five digits without calling the core', async () => {
    const fake = new FakeBackend({ home_details: () => details(), climate_lookup: () => null });
    useBackend(fake);
    render(HomeDetails);
    const row = await screen.findByTestId('hd-row-zip');
    await fireEvent.click(within(row).getByRole('button', { name: 'Change' }));
    await fireEvent.input(within(row).getByLabelText('ZIP code'), { target: { value: '191' } });
    await fireEvent.click(within(row).getByRole('button', { name: 'Save' }));
    expect((await within(row).findByRole('alert')).textContent).toContain('five digits');
    expect(fake.calls.some((c) => c.cmd === 'set_zip')).toBe(false);
  });

  it('clears the ZIP code', async () => {
    const fake = new FakeBackend({
      home_details: () => details(),
      set_zip: () => details({ zip: null, climate: null }),
      status: () => status,
    });
    useBackend(fake);
    render(HomeDetails);
    const row = await screen.findByTestId('hd-row-zip');
    await fireEvent.click(within(row).getByRole('button', { name: 'Change' }));
    await fireEvent.click(within(row).getByRole('button', { name: 'Clear the ZIP code' }));
    expect((await within(row).findByRole('status')).textContent).toContain('general dates');
    expect(fake.calls.find((c) => c.cmd === 'set_zip')!.args).toEqual({ zip: '' });
  });

  it('renames the home through save_property and changes the time zone', async () => {
    const fake = new FakeBackend({
      home_details: () => details(),
      save_property: () => ({}),
      set_time_zone: (a: { time_zone: string }) => details({ time_zone: a.time_zone }),
      status: () => status,
    });
    useBackend(fake);
    render(HomeDetails);
    await screen.findByTestId('hd-row-zip');
    const change = screen.getAllByRole('button', { name: 'Change' });
    await fireEvent.click(change[1]);
    await fireEvent.input(screen.getByLabelText('This home’s name'), { target: { value: '12 Elm Street' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await screen.findByRole('status');
    expect(fake.calls.find((c) => c.cmd === 'save_property')!.args).toEqual({ id: 'p1', name: '12 Elm Street' });

    await fireEvent.click(screen.getAllByRole('button', { name: 'Change' })[4]);
    const select = screen.getByLabelText('Time zone') as HTMLSelectElement;
    expect(select.value).toBe('America/New_York');
    expect(screen.getByText(/Due dates and reminder times follow this time zone/)).toBeTruthy();
    await fireEvent.change(select, { target: { value: 'America/Chicago' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await screen.findByText('America / Chicago');
    expect(fake.calls.find((c) => c.cmd === 'set_time_zone')!.args).toEqual({ time_zone: 'America/Chicago' });
  });

  it('changes one answer and sends the whole profile through onboard', async () => {
    const fake = new FakeBackend({
      home_details: () => details(),
      onboard: () => ({ switched_on: [], things_recorded: 7, new_things: 1, suggested_count: 3, climate: null }),
      status: () => status,
    });
    useBackend(fake);
    render(HomeDetails);
    const row = await screen.findByTestId('hd-row-q-water_heater');
    await fireEvent.click(within(row).getByRole('button', { name: 'Change' }));
    await fireEvent.click(within(row).getByRole('button', { name: 'A gas tank' }));
    await fireEvent.click(within(row).getByRole('button', { name: 'Save' }));
    expect((await within(row).findByRole('status')).textContent).toContain('1 new thing was added');
    const sent = (fake.calls.find((c) => c.cmd === 'onboard')!.args as { profile: Record<string, unknown> }).profile;
    expect(sent.water_heater).toBe('tank_gas');
    expect(sent.home_type).toBe('house');
    expect(sent.zip).toBe('10001');
  });

  it('shows what a member may not change, with the reason and no Change button', async () => {
    useBackend(new FakeBackend({ home_details: () => details({ can: { home: true, household: false, my_name: true } }) }));
    render(HomeDetails);
    await screen.findByTestId('hd-row-zip');
    expect(screen.getAllByText('Only an owner can change this').length).toBe(2);
    // ZIP, home name, own name and the nine answers.
    expect(screen.getAllByRole('button', { name: 'Change' }).length).toBe(3 + 9);
  });

  it('never says IANA', async () => {
    useBackend(new FakeBackend({ home_details: () => details() }));
    render(HomeDetails);
    await screen.findByTestId('hd-row-zip');
    await fireEvent.click(screen.getAllByRole('button', { name: 'Change' })[4]);
    expect(document.body.textContent).not.toMatch(/IANA/);
  });
});
