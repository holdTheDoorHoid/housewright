// Settings › Reminders › Also send to… (D-341 to D-352): which device
// sends, the privacy warning, "no details", and that secrets are sent once
// and never shown again.
import { describe, it, expect, afterEach } from 'vitest';
import { render, screen, fireEvent, waitFor, cleanup } from '@testing-library/svelte';

import AlsoSendTo, { SERVICES } from './AlsoSendTo.svelte';
import { useBackend } from '../lib/api';
import { FakeBackend } from '../lib/api/fake';
import type { NotifyChannelOut, NotifyOverview } from '../lib/api';

const bridge = { id: 'ab'.repeat(16), name: 'Home Assistant', this_device: false };

function channel(over: Partial<NotifyChannelOut> = {}): NotifyChannelOut {
  return {
    id: 'c1',
    person: 'm1',
    person_name: 'Ana',
    service: 'telegram',
    service_name: 'Telegram',
    label: 'My Telegram',
    no_details: false,
    paused: false,
    sender: bridge.id,
    sender_name: 'Home Assistant',
    sender_known: true,
    this_device_sends: false,
    has_details: true,
    set_up_by: "Ana (Ana's phone)",
    test_waiting: false,
    ...over,
  };
}

function fake(overview: NotifyOverview) {
  let state = overview;
  return new FakeBackend({
    notify_channels: () => state,
    notify_save: (a: any) => {
      const c = channel({ id: 'c2', label: a.label, no_details: a.no_details, service: a.settings?.service ?? 'telegram' });
      state = { ...state, channels: [...state.channels, c] };
      return { channel: c, warnings: [] };
    },
    notify_test: () => {
      state = { ...state, channels: state.channels.map((c) => ({ ...c, test_waiting: true })) };
      return state.channels[0];
    },
    notify_remove: () => {
      state = { ...state, channels: [] };
      return null;
    },
  });
}

afterEach(() => cleanup());

describe('Also send to…', () => {
  it('says a bridge is needed when there is none, and offers nothing to add', async () => {
    useBackend(fake({ sync_on: true, senders: [], channels: [], lock_screen_hidden: false }));
    render(AlsoSendTo);
    expect(await screen.findByTestId('no-sender')).toBeTruthy();
    expect(screen.queryByText('Add an app')).toBeNull();
  });

  it('asks for sync first', async () => {
    useBackend(fake({ sync_on: false, senders: [], channels: [], lock_screen_hidden: false }));
    render(AlsoSendTo);
    expect(await screen.findByText(/Turn on sync first/)).toBeTruthy();
  });

  it('shows who sends, that it is not this phone, and the status', async () => {
    useBackend(
      fake({
        sync_on: true,
        senders: [bridge],
        channels: [channel({ status: { problem: 'Telegram refused the message: check the bot token.' } })],
        lock_screen_hidden: false,
      }),
    );
    render(AlsoSendTo);
    expect(await screen.findByText('My Telegram')).toBeTruthy();
    expect(screen.getByText(/Sent by Home Assistant, not by this device/)).toBeTruthy();
    expect(screen.getByText(/check the bot token/)).toBeTruthy();
    expect(screen.getByText(/Set up by Ana \(Ana’s phone\)|Set up by Ana \(Ana's phone\)/)).toBeTruthy();
  });

  it('adds a channel with a warning, help, and the details sent once', async () => {
    const f = fake({ sync_on: true, senders: [bridge], channels: [], lock_screen_hidden: false });
    useBackend(f);
    render(AlsoSendTo);
    await fireEvent.click(await screen.findByText('Add an app'));
    const pick = screen.getByLabelText('Send to') as HTMLSelectElement;
    await fireEvent.change(pick, { target: { value: 'telegram' } });
    // Help says where to find the token; the warning names who reads it.
    expect(screen.getByText(/@BotFather/)).toBeTruthy();
    expect(screen.getByTestId('privacy-warning').textContent).toMatch(/read by Telegram/);
    await fireEvent.input(screen.getByLabelText('Name it'), { target: { value: 'Phone' } });
    const token = screen.getByLabelText('Bot token') as HTMLInputElement;
    expect(token.type).toBe('password');
    await fireEvent.input(token, { target: { value: '123:abc' } });
    await fireEvent.input(screen.getByLabelText('Chat id'), { target: { value: '42' } });
    await fireEvent.click(screen.getByTestId('no-details'));
    await fireEvent.click(screen.getByText('Save'));
    await waitFor(() => expect(f.calls.some((c) => c.cmd === 'notify_save')).toBe(true));
    const args = f.calls.find((c) => c.cmd === 'notify_save')!.args as any;
    expect(args).toMatchObject({
      label: 'Phone',
      no_details: true,
      sender: bridge.id,
      settings: { service: 'telegram', bot_token: '123:abc', chat_id: '42' },
    });
    // The token is not shown anywhere afterwards.
    await screen.findByText('Phone');
    expect(document.body.innerHTML).not.toContain('123:abc');
  });

  it('starts with no details when this phone hides them on its lock screen', async () => {
    useBackend(fake({ sync_on: true, senders: [bridge], channels: [], lock_screen_hidden: true }));
    render(AlsoSendTo);
    await fireEvent.click(await screen.findByText('Add an app'));
    expect((screen.getByTestId('no-details') as HTMLInputElement).checked).toBe(true);
    expect(screen.getByText(/hides reminder details on its lock screen/)).toBeTruthy();
  });

  it('editing keeps the sealed details unless asked to enter them again', async () => {
    const f = fake({ sync_on: true, senders: [bridge], channels: [channel()], lock_screen_hidden: false });
    useBackend(f);
    render(AlsoSendTo);
    await fireEvent.click(await screen.findByText('Change'));
    expect(screen.queryByLabelText('Bot token')).toBeNull();
    await fireEvent.input(screen.getByLabelText('Name it'), { target: { value: 'Renamed' } });
    await fireEvent.click(screen.getByText('Save'));
    await waitFor(() => expect(f.calls.some((c) => c.cmd === 'notify_save')).toBe(true));
    const args = f.calls.find((c) => c.cmd === 'notify_save')!.args as any;
    expect(args.id).toBe('c1');
    expect(args.settings).toBeUndefined();
  });

  it('a test is asked for and shown as waiting', async () => {
    const f = fake({ sync_on: true, senders: [bridge], channels: [channel()], lock_screen_hidden: false });
    useBackend(f);
    render(AlsoSendTo);
    await fireEvent.click(await screen.findByText('Send a test'));
    expect(await screen.findByText(/Test asked for/)).toBeTruthy();
  });

  it('does not offer a bridge too old to send, and says why', async () => {
    const old = { id: 'cd'.repeat(16), name: 'Old bridge', this_device: false };
    useBackend(fake({ sync_on: true, senders: [], old_senders: [old], channels: [], lock_screen_hidden: false }));
    render(AlsoSendTo);
    const p = await screen.findByTestId('old-sender');
    expect(p.textContent).toMatch(/Old bridge cannot send/);
    expect(p.textContent).toMatch(/Update the Home Assistant bridge to send reminders to other apps\./);
    expect(screen.queryByText('Add an app')).toBeNull();
    expect(screen.queryByTestId('no-sender')).toBeNull();
  });

  it('names a bridge it does not offer beside one it does, and a channel it cannot send', async () => {
    const old = { id: 'cd'.repeat(16), name: 'Old bridge', this_device: false };
    useBackend(
      fake({
        sync_on: true,
        senders: [bridge],
        old_senders: [old],
        channels: [channel({ sender: old.id, sender_name: 'Old bridge' })],
        lock_screen_hidden: false,
      }),
    );
    render(AlsoSendTo);
    expect(await screen.findByText(/Old bridge cannot send these\. Update the Home Assistant bridge/)).toBeTruthy();
    await fireEvent.click(screen.getByText('Add an app'));
    expect(screen.getByTestId('old-sender-note').textContent).toMatch(/Not offered: Old bridge\./);
    const options = Array.from(document.querySelectorAll('option')).map((o) => o.textContent);
    expect(options).not.toContain('Old bridge');
  });

  it('shows a problem from the sender on a channel that is not paused', async () => {
    const words =
      "Treated as paused: it was last changed from a device that may not change this person's channel. Open it and save it again to resume.";
    useBackend(fake({ sync_on: true, senders: [bridge], channels: [channel({ status: { problem: words } })], lock_screen_hidden: false }));
    render(AlsoSendTo);
    const p = await screen.findByText(/Treated as paused/);
    expect(p.classList.contains('attention')).toBe(true);
  });

  it('says a channel is not sent when its sender is no longer the bridge (D-365)', async () => {
    useBackend(
      fake({
        sync_on: true,
        senders: [],
        channels: [channel({ sender_revoked: true, sender_name: 'Kitchen tablet' })],
        lock_screen_hidden: false,
      }),
    );
    render(AlsoSendTo);
    const p = await screen.findByText(/Kitchen tablet is no longer this household.s Home Assistant bridge/);
    expect(p.classList.contains('attention')).toBe(true);
    expect((screen.getByText('Send a test') as HTMLButtonElement).disabled).toBe(true);
  });

  it('every service has help and at least one field', () => {
    expect(SERVICES.map((s) => s.key)).toEqual(['ntfy', 'gotify', 'telegram', 'discord', 'slack', 'matrix', 'pushover', 'webhook']);
    for (const s of SERVICES) {
      expect(s.help.length).toBeGreaterThan(40);
      expect(s.fields.length).toBeGreaterThan(0);
    }
  });
});
