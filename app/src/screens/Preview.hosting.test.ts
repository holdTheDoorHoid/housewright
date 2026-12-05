// A preview build (D-366, Owner) hides every way into paid hosting, while
// syncing with your own server stays. The ordinary build is covered by
// Sync.test.ts, More.test.ts and the rest, which see PREVIEW = false.
import { describe, it, expect, afterEach, vi } from 'vitest';
vi.mock('../lib/preview', () => ({
  PREVIEW: true,
  REPORT_PROBLEM_URL: 'https://github.com/holdTheDoorHoid/housewright/issues',
}));
vi.mock('../lib/reminders', () => ({
  reminders: () => ({
    describe: () => 'Reminders arrive as notifications.',
    permission: async () => 'granted',
    request: async () => 'granted',
    sync: async () => 0,
    test: async () => ({}),
    takePendingAction: async () => null,
    lockScreenHelp: () => null,
  }),
  resync: () => {},
}));

import { render, screen, cleanup, waitFor } from '@testing-library/svelte';
import Sync from './Sync.svelte';
import More from './More.svelte';
import Settings from './Settings.svelte';
import { useBackend, type SyncStatus } from '../lib/api';
import { FakeBackend } from '../lib/api/fake';
import { app } from '../lib/state.svelte';

function status(over: Partial<SyncStatus> = {}): SyncStatus {
  return {
    available: true,
    enabled: false,
    server: null,
    role: null,
    last_sync: null,
    last_error: null,
    last_error_code: null,
    clock_warning: null,
    clock_ahead: false,
    removed: false,
    pending_changes: 0,
    recovery_confirmed: true,
    refused: 0,
    notices: [],
    warnings: [],
    key_waiting: false,
    moved_copy: null,
    ...over,
  };
}

/** Answers every command with null, and records them. */
function anything(over: Record<string, (a: any) => unknown> = {}) {
  return new FakeBackend(
    new Proxy(over, { get: (t, k: string) => t[k] ?? (() => null) }) as Record<string, (a: any) => unknown>,
  );
}

const hostingCalls = (f: FakeBackend) => f.calls.filter((c) => c.cmd.startsWith('hosting_') || c.cmd.startsWith('extras_'));
const PLACEHOLDER = 'hosting.housewright.example';

describe('preview build: no paid hosting', () => {
  afterEach(() => cleanup());
  app.status = {
    initialized: true,
    household_name: 'Home',
    units: 'imperial',
    me: { id: 'm1', name: 'Ana', role: 'owner', reminders: {} },
    property: null,
    properties: [],
    all_properties: false,
    currency: 'USD',
  } as never;

  it('Sync, off: offers your own server and this device only, never hosting', async () => {
    const fake = anything({ sync_status: () => status(), members: () => [] });
    useBackend(fake);
    render(Sync);
    expect(await screen.findByText(/Sync is off/)).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Turn on sync' })).toBeTruthy();
    expect(screen.getByText(/Two ways, both equally good/)).toBeTruthy();
    expect(screen.queryByTestId('hosting')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Send me a sign-in link' })).toBeNull();
    expect(document.body.textContent).not.toMatch(/Housewright hosting/);
    expect(document.body.innerHTML).not.toContain(PLACEHOLDER);
    expect(hostingCalls(fake)).toEqual([]);
  });

  it('Sync, on with your own server: no hosting card and no extras link', async () => {
    const fake = anything({
      sync_status: () => status({ enabled: true, server: 'https://sync.example.org', role: 'owner' }),
      sync_devices: () => [],
      members: () => [],
    });
    useBackend(fake);
    render(Sync);
    expect(await screen.findByText(/Sync is on/)).toBeTruthy();
    expect(screen.queryByTestId('hosting')).toBeNull();
    expect(document.querySelector('a[href="#/extras"]')).toBeNull();
    expect(hostingCalls(fake)).toEqual([]);
  });

  it('More has no "Hosting and extras"', async () => {
    useBackend(anything({ properties: () => [], share_links: () => [], inspections: () => [] }));
    render(More);
    await waitFor(() => expect(screen.getByText('Sync and devices')).toBeTruthy());
    expect(screen.queryByText('Hosting and extras')).toBeNull();
    expect(document.querySelector('a[href="#/extras"]')).toBeNull();
  });

  it('Settings has no extras link', async () => {
    useBackend(anything());
    render(Settings);
    await waitFor(() => expect(document.querySelector('a[href="#/sync"]')).toBeTruthy());
    expect(document.querySelector('a[href="#/extras"]')).toBeNull();
    expect(screen.queryByText(/Extras with Housewright hosting/)).toBeNull();
  });
});
