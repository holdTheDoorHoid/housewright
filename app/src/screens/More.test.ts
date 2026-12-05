import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen, fireEvent, cleanup, waitFor } from '@testing-library/svelte';
import More from './More.svelte';
import { useBackend } from '../lib/api';
import { FakeBackend } from '../lib/api/fake';
import { app } from '../lib/state.svelte';

const one = { id: 'p1', name: 'Home', time_zone: 'America/New_York' };
const full = (units: number) => [{ ...one, address: null, units: Array.from({ length: units }, (_, i) => ({ id: `u${i}` })), rooms: [], things: 0, has_profile: true }];

describe('More: start small with features (P3)', () => {
  beforeEach(() => {
    cleanup();
    try {
      localStorage.removeItem('hw-show-rentals');
    } catch {
      /* no storage */
    }
    app.status = { properties: [one] } as never;
  });

  it('keeps tenant tools out of the way for one home with no units, one tap away', async () => {
    useBackend(new FakeBackend({ properties: () => full(0), share_links: () => [], inspections: () => [] }));
    render(More);
    expect(await screen.findByTestId('show-rentals')).toBeTruthy();
    expect(screen.queryByText('Problem reports')).toBeNull();
    await fireEvent.click(screen.getByTestId('show-rentals'));
    expect(screen.getByText('Problem reports')).toBeTruthy();
  });

  it('shows them once there is a unit to rent out', async () => {
    useBackend(new FakeBackend({ properties: () => full(2), share_links: () => [], inspections: () => [] }));
    render(More);
    await waitFor(() => expect(screen.getByText('Problem reports')).toBeTruthy());
    expect(screen.queryByTestId('show-rentals')).toBeNull();
  });

  it('offers hosting and extras in an ordinary build (hidden in a preview, D-366)', async () => {
    useBackend(new FakeBackend({ properties: () => full(0), share_links: () => [], inspections: () => [] }));
    render(More);
    expect(await screen.findByText('Hosting and extras')).toBeTruthy();
  });

  it('puts Home details first among the settings, for the ZIP code and names (D-368)', async () => {
    useBackend(new FakeBackend({ properties: () => full(0), share_links: () => [], inspections: () => [] }));
    render(More);
    const list = screen.getByRole('list', { name: 'Settings' });
    const first = list.querySelector('a')!;
    expect(first.getAttribute('href')).toBe('#/home-details');
    expect(first.textContent).toContain('Home details');
    expect(first.textContent).toContain('ZIP code, names, time zone');
  });

  it('offers Get to know your home beside Home details (D-369)', async () => {
    useBackend(new FakeBackend({ properties: () => full(0), share_links: () => [], inspections: () => [] }));
    render(More);
    const list = screen.getByRole('list', { name: 'Settings' });
    const links = [...list.querySelectorAll('a')];
    expect(links[1].getAttribute('href')).toBe('#/deep');
    expect(links[1].textContent).toContain('Get to know your home');
    expect(links[1].textContent).toContain('Fills in your binder');
  });
});
