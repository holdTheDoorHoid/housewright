// "Hide reminder details on the lock screen" (owner decision 2026-11-29):
// offered on phones, off by default, saved on this device, and the planned
// reminders are re-planned at once.
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor, cleanup } from '@testing-library/svelte';

const resync = vi.fn();
let help: string | null = 'Your phone still sounds or vibrates for a reminder, but shows it only after you unlock.';
vi.mock('../lib/reminders', () => ({
  reminders: () => ({
    describe: () => 'Reminders arrive as notifications.',
    permission: async () => 'granted',
    request: async () => 'granted',
    sync: async () => 0,
    test: async () => ({}),
    takePendingAction: async () => null,
    lockScreenHelp: () => help,
  }),
  resync: () => resync(),
}));

import Settings from './Settings.svelte';
import { useBackend } from '../lib/api';
import { FakeBackend } from '../lib/api/fake';
import { app } from '../lib/state.svelte';

/** Answers every command; the ones this test is about are recorded. */
function backend(hidden: boolean) {
  let state = hidden;
  const fake = new FakeBackend(
    new Proxy(
      {
        lock_screen_hidden: () => state,
        set_lock_screen_hidden: (a: { hidden: boolean }) => (state = a.hidden),
      } as Record<string, (a: any) => unknown>,
      { get: (t, k: string) => t[k] ?? (() => null) },
    ),
  );
  return fake;
}

describe('Settings: reminder details on the lock screen', () => {
  beforeEach(() => resync.mockClear());

  it('is off by default and switching it on saves and re-plans', async () => {
    const fake = backend(false);
    useBackend(fake);
    const { unmount } = render(Settings);
    const box = (await screen.findByLabelText('Hide reminder details on the lock screen')) as HTMLInputElement;
    await waitFor(() => expect(fake.calls.some((c) => c.cmd === 'lock_screen_hidden')).toBe(true));
    expect(box.checked).toBe(false);
    expect(screen.getByText(/shows it only after you unlock/)).toBeTruthy();
    await fireEvent.click(box);
    await waitFor(() => expect(resync).toHaveBeenCalled());
    expect(fake.calls.find((c) => c.cmd === 'set_lock_screen_hidden')!.args).toEqual({ hidden: true });
    expect(box.checked).toBe(true);
    unmount();
  });

  it('is not offered where reminders never reach a lock screen', async () => {
    help = null;
    useBackend(backend(false));
    render(Settings);
    await screen.findAllByRole('heading', { name: 'Reminders' });
    expect(screen.queryByLabelText('Hide reminder details on the lock screen')).toBeNull();
    help = 'x';
  });
});

describe('Settings: how thorough (D-325)', () => {
  it('shows the level and changing it says what changed', async () => {
    cleanup();
    const fake = new FakeBackend(
      new Proxy(
        {
          intensity: () => ({ level: 'standard', changed: 0, kept: 0 }),
          set_intensity: () => ({ level: 'relaxed', changed: 4, kept: 1 }),
        } as Record<string, (a: any) => unknown>,
        { get: (t, k: string) => t[k] ?? (() => null) },
      ),
    );
    useBackend(fake);
    const { unmount } = render(Settings);
    const group = await screen.findByTestId('intensity');
    const standard = screen.getByRole('radio', { name: /Standard/ }) as HTMLInputElement;
    await waitFor(() => expect(standard.checked).toBe(true));
    expect(group.textContent).toMatch(/Relaxed/);
    await fireEvent.click(screen.getByRole('radio', { name: /Relaxed/ }));
    await waitFor(() => expect(fake.calls.find((c) => c.cmd === 'set_intensity')!.args).toEqual({ level: 'relaxed' }));
    await waitFor(() => expect(app.toast?.text).toBe('Changed how often for 4 jobs. Kept 1 you set yourself.'));
    expect(screen.getByText(/Safety checks like smoke and CO alarms never change/)).toBeTruthy();
    unmount();
  });
});
