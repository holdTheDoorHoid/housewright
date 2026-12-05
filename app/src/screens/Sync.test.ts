import { describe, it, expect, afterEach, vi } from 'vitest';
import { render, screen, fireEvent, cleanup } from '@testing-library/svelte';
import Sync from './Sync.svelte';
import { useBackend, type HostingStatus, type SyncStatus } from '../lib/api';
import { FakeBackend } from '../lib/api/fake';
import { app } from '../lib/state.svelte';

const hostingOff: HostingStatus = {
  available: true,
  hosted: false,
  server: null,
  signed_in: false,
  email: null,
  signin_pending: false,
  account: null,
  plan: null,
  banner: null,
  page_check: null,
  error: null,
};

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
    recovery_confirmed: false,
    refused: 0,
    notices: [],
    warnings: [],
    key_waiting: false,
    moved_copy: null,
    ...over,
  };
}

describe('Sync screen', () => {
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
  };

  it('is off by default and offers hosting, your own server and this device only, with no password', async () => {
    useBackend(
      new FakeBackend({
        sync_status: () => status(),
        hosting_status: () => hostingOff,
        hosting_info: () => { throw { code: 'offline', message: 'offline' }; },
      }),
    );
    render(Sync);
    expect(await screen.findByText(/Sync is off/)).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Turn on sync' })).toBeTruthy();
    expect(await screen.findByRole('button', { name: 'Send me a sign-in link' })).toBeTruthy();
    expect(screen.getByText(/This device only/)).toBeTruthy();
    expect(screen.queryByLabelText(/password/i)).toBeNull();
  });

  it('shows the recovery key once and needs a confirmation', async () => {
    const fake = new FakeBackend({
      sync_status: () => status(),
      sync_setup: () => ({ recovery_key: 'ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567-ABCD', status: status({ enabled: true }) }),
      sync_confirm_recovery: () => status({ enabled: true, recovery_confirmed: true }),
      sync_devices: () => [],
      sync_step: () => ({ done: true, report: {}, status: status({ enabled: true, recovery_confirmed: true }) }),
    });
    useBackend(fake);
    render(Sync);
    await fireEvent.input(await screen.findByLabelText('Server address'), { target: { value: 'https://hw.example.org' } });
    await fireEvent.submit(screen.getByRole('button', { name: 'Turn on sync' }).closest('form')!);
    expect(await screen.findByTestId('recovery-key')).toBeTruthy();
    expect(screen.getByText(/nobody can recover the data/)).toBeTruthy();
    const done = screen.getByRole('button', { name: 'Done' }) as HTMLButtonElement;
    expect(done.disabled).toBe(true);
    await fireEvent.click(screen.getByLabelText("I've written it down or printed it"));
    expect(done.disabled).toBe(false);
    await fireEvent.click(done);
    expect(await screen.findByText('Sync is on')).toBeTruthy();
    expect(screen.queryByTestId('recovery-key')).toBeNull();
  });

  it('says plainly when the clock is wrong or the device was removed', async () => {
    useBackend(
      new FakeBackend({
        sync_status: () =>
          status({ enabled: true, recovery_confirmed: true, clock_warning: "This device's clock looks wrong" }),
        sync_devices: () => [],
      }),
    );
    render(Sync);
    expect(await screen.findByText(/clock looks wrong/)).toBeTruthy();
    cleanup();
    useBackend(new FakeBackend({ sync_status: () => status({ enabled: true, removed: true }) }));
    render(Sync);
    expect(await screen.findByText(/was removed from the household/)).toBeTruthy();
  });

  it('shows device changes made elsewhere until dismissed', async () => {
    useBackend(
      new FakeBackend({
        sync_status: () =>
          status({
            enabled: true,
            recovery_confirmed: true,
            notices: [{ at: null, text: '“Tablet” was added to the household by the recovery key.' }],
          }),
        sync_devices: () => [],
        sync_dismiss_notices: () => status({ enabled: true, recovery_confirmed: true }),
      }),
    );
    render(Sync);
    expect(await screen.findByText(/was added to the household by the recovery key/)).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'OK' }));
    expect(screen.queryByTestId('notices')).toBeNull();
  });

  it('says once, plainly, that a copy from a backup or another phone must be added again (SH-1)', async () => {
    const text =
      "This phone's copy came from a backup or another phone. Your home's records are all here. To sync again, add this phone as a new device from a phone that is already syncing.";
    const fake = new FakeBackend({
      sync_status: () => status({ moved_copy: { text, server: 'https://hw.example.org', at: null } }),
      sync_dismiss_notices: () => status(),
      hosting_status: () => hostingOff,
      hosting_info: () => { throw { code: 'offline', message: 'offline' }; },
    });
    useBackend(fake);
    render(Sync);
    expect(await screen.findByText(text)).toBeTruthy();
    expect(screen.getByText(/Join a household on another device/)).toBeTruthy();
    expect(screen.getByText(/Sync is off/)).toBeTruthy();
    expect(screen.queryByRole('alert')).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'OK' }));
    expect(screen.queryByTestId('moved-copy')).toBeNull();
    expect(fake.calls.some((c) => c.cmd === 'sync_dismiss_notices')).toBe(true);
  });

  it('says sync is paused while the phone cannot open its key storage (SH-1)', async () => {
    useBackend(
      new FakeBackend({
        sync_status: () => status({ enabled: true, recovery_confirmed: true, key_waiting: true, server: 'https://hw.example.org' }),
        sync_devices: () => [],
      }),
    );
    render(Sync);
    expect(await screen.findByTestId('key-waiting')).toBeTruthy();
    expect(screen.getByText(/Everything here keeps working/)).toBeTruthy();
  });

  it("lets an owner say a device is not the bridge, with a plain warning, and mark it again (D-365)", async () => {
    const dev = (over: Record<string, unknown>) => ({
      id: 'd1',
      name: 'Home Assistant',
      member: 'm9',
      member_name: 'Home Assistant',
      role: 'member',
      this_device: false,
      added: null,
      last_seen: null,
      home_assistant: true,
      bridge: true,
      bridge_revoked: false,
      ...over,
    });
    let list = [dev({}), dev({ id: 'd2', name: 'Kitchen tablet', member: 'm2', member_name: 'Ben', home_assistant: false, bridge: false })];
    const fake = new FakeBackend({
      sync_status: () => status({ enabled: true, recovery_confirmed: true, role: 'owner' }),
      sync_devices: () => list,
      sync_set_bridge: (a: any) => {
        list = list.map((d) => (d.id === a.id ? { ...d, bridge: a.bridge, bridge_revoked: !a.bridge } : d));
        return list;
      },
    });
    useBackend(fake);
    const ask = vi.spyOn(window, 'confirm').mockReturnValue(true);
    render(Sync);
    expect(await screen.findByText('Home Assistant bridge')).toBeTruthy();
    // Only the marked bridge offers "Not our bridge"; an ordinary member's
    // device offers neither.
    expect(screen.getAllByRole('button', { name: 'Not our bridge' })).toHaveLength(1);
    expect(screen.queryByRole('button', { name: 'This is our bridge' })).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Not our bridge' }));
    expect(ask.mock.calls[0][0]).toMatch(/reminders already set up to be sent by it stop/);
    expect(ask.mock.calls[0][0]).toMatch(/change the tokens or links/);
    expect(fake.calls.find((c) => c.cmd === 'sync_set_bridge')?.args).toEqual({ id: 'd1', bridge: false });
    expect(await screen.findByRole('button', { name: 'This is our bridge' })).toBeTruthy();
    expect(screen.queryByText('Home Assistant bridge')).toBeNull();
    // Cancelled: nothing is sent.
    ask.mockReturnValue(false);
    const before = fake.calls.length;
    await fireEvent.click(screen.getByRole('button', { name: 'This is our bridge' }));
    expect(fake.calls.slice(before).some((c) => c.cmd === 'sync_set_bridge')).toBe(false);
    ask.mockReturnValue(true);
    await fireEvent.click(screen.getByRole('button', { name: 'This is our bridge' }));
    expect(await screen.findByText('Home Assistant bridge')).toBeTruthy();
    ask.mockRestore();
  });

  it('shows a member no bridge buttons', async () => {
    const saved = app.status;
    app.status = { ...saved!, me: { id: 'm2', name: 'Ben', role: 'member', reminders: {} } } as any;
    useBackend(
      new FakeBackend({
        sync_status: () => status({ enabled: true, recovery_confirmed: true, role: 'member' }),
        sync_devices: () => [
          { id: 'd1', name: 'Home Assistant', member: 'm9', member_name: 'Home Assistant', role: 'member', this_device: false, added: null, last_seen: null, home_assistant: true, bridge: true },
        ],
      }),
    );
    render(Sync);
    expect(await screen.findByText('Home Assistant bridge')).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Not our bridge' })).toBeNull();
    app.status = saved;
  });
});
