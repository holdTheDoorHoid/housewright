import { describe, it, expect, afterEach } from 'vitest';
import { render, screen, fireEvent, cleanup, within } from '@testing-library/svelte';
import Extras from './Extras.svelte';
import Hosting from './Hosting.svelte';
import { useBackend, type Disclosure, type ExtrasStatus, type HostingStatus } from '../lib/api';
import { FakeBackend } from '../lib/api/fake';

const disclosures: Disclosure[] = [
  {
    extra: 'email_reminders',
    title: 'E-mail reminders',
    summary: 'Reminders by e-mail.',
    shared: ['The e-mail address you add.', 'For each upcoming reminder of yours: the time it is due.'],
    not_shared: ['Anything else in your records.'],
    processors: ['Postmark, which sends the e-mails.'],
    off: 'Turning this off deletes every address.',
    allowance: null,
  },
  {
    extra: 'ai_labels',
    title: 'AI label reading',
    summary: 'One photo.',
    shared: ['Only the one photo you choose.'],
    not_shared: ['Nothing else.'],
    processors: ['Anthropic.'],
    off: 'Nothing is stored.',
    allowance: 'Plans include 30 a month.',
  },
];

function extras(over: Partial<ExtrasStatus> = {}): ExtrasStatus {
  return {
    hosted: true,
    owner: true,
    on: [],
    disclosure_version: 1,
    disclosures,
    destinations: [],
    usage: null,
    state: 'active',
    paid: true,
    push_key: null,
    ...over,
  };
}

describe('Extras', () => {
  afterEach(() => cleanup());

  it('shows exactly what is shared before switching on, and nothing is sent until then', async () => {
    const fake = new FakeBackend({
      extras_status: () => extras(),
      extras_set: () => extras({ on: ['email_reminders'] }),
    });
    useBackend(fake);
    render(Extras);
    const card = await screen.findByTestId('extra-email_reminders');
    await fireEvent.click(within(card).getByRole('button', { name: /What it shares/ }));
    const d = screen.getByTestId('disclosure');
    expect(within(d).getByText('The e-mail address you add.')).toBeTruthy();
    expect(within(d).getByText('Anything else in your records.')).toBeTruthy();
    expect(within(d).getByText(/Postmark/)).toBeTruthy();
    expect(fake.calls.some((c) => c.cmd === 'extras_set')).toBe(false);
    // "Not now" is as easy as "Switch on".
    await fireEvent.click(within(d).getByRole('button', { name: 'Not now' }));
    expect(fake.calls.some((c) => c.cmd === 'extras_set')).toBe(false);
    await fireEvent.click(within(screen.getByTestId('extra-email_reminders')).getByRole('button', { name: /What it shares/ }));
    await fireEvent.click(screen.getByRole('button', { name: 'Switch on' }));
    const set = fake.calls.find((c) => c.cmd === 'extras_set');
    expect(set?.args).toEqual({ extra: 'email_reminders', on: true, disclosure: 1 });
    // On: addresses default to no titles.
    await fireEvent.click(await screen.findByRole('button', { name: 'Add an address' }));
    expect((screen.getByLabelText(/Include task titles/) as HTMLInputElement).checked).toBe(false);
  });

  it('says extras need hosting when the household is not hosted', async () => {
    useBackend(new FakeBackend({ extras_status: () => extras({ hosted: false }) }));
    render(Extras);
    expect(await screen.findByText(/Extras come with Housewright hosting/)).toBeTruthy();
  });

  it('texts and AI label reading wait for a paid plan', async () => {
    useBackend(new FakeBackend({ extras_status: () => extras({ state: 'trial', paid: false }) }));
    render(Extras);
    const ai = await screen.findByTestId('extra-ai_labels');
    expect(within(ai).getByTestId('paid-only')).toBeTruthy();
    expect(within(ai).queryByRole('button', { name: /What it shares/ })).toBeNull();
    // E-mail is offered in the trial.
    expect(within(screen.getByTestId('extra-email_reminders')).getByRole('button', { name: /What it shares/ })).toBeTruthy();
  });

  it('members cannot switch extras on', async () => {
    useBackend(new FakeBackend({ extras_status: () => extras({ owner: false }) }));
    render(Extras);
    expect((await screen.findAllByText(/An owner of the household can switch this on/)).length).toBe(2);
  });
});

describe('Hosting', () => {
  afterEach(() => cleanup());
  const paid: HostingStatus = {
    available: true,
    hosted: true,
    server: 'https://hosting.example',
    signed_in: true,
    email: 'ana@example.org',
    signin_pending: false,
    account: null,
    plan: {
      state: 'active',
      period: 'month',
      used_bytes: 1024 * 1024 * 300,
      quota_bytes: 25 * 1024 * 1024 * 1024,
      blocks: 0,
      usage: {
        month: '2027-01',
        texts_used: 0,
        texts_cap: 50,
        texts_topup_left: 0,
        labels_used: 0,
        labels_cap: 30,
        labels_topup_left: 0,
        texts_fell_back: false,
        resets_ms: 0,
      },
      extras: [],
    },
    banner: null,
    page_check: null,
    error: null,
  };

  it('cancelling is one tap and one confirmation, with no questions', async () => {
    const fake = new FakeBackend({
      hosting_status: () => paid,
      hosting_info: () => { throw { code: 'offline', message: 'offline' }; },
      hosting_cancel: () => ({ ...paid, plan: { ...paid.plan!, ends_ms: Date.UTC(2027, 1, 15) } }),
    });
    useBackend(fake);
    render(Hosting, { isOwner: true, syncOn: true, deviceName: 'x', onkey: () => {} });
    expect(await screen.findByText(/300 MB of 25 GB/)).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Cancel plan' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Cancel my plan' }));
    expect(fake.calls.filter((c) => c.cmd === 'hosting_cancel').length).toBe(1);
    expect(await screen.findByText(/cancelled/)).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Keep my plan' })).toBeTruthy();
  });

  it('a lapse is explained calmly with what to do', async () => {
    const banner =
      'Housewright hosting is paused, so syncing has stopped. Everything is still on this device and keeps working.';
    useBackend(
      new FakeBackend({
        hosting_status: () => ({ ...paid, banner, plan: { ...paid.plan!, state: 'read_only', delete_at_ms: Date.UTC(2027, 2, 1) } }),
        hosting_info: () => { throw { code: 'offline', message: 'offline' }; },
      }),
    );
    render(Hosting, { isOwner: true, syncOn: true, deviceName: 'x', onkey: () => {} });
    expect((await screen.findByTestId('hosting-banner')).textContent).toContain('Everything is still on this device');
    expect(screen.getByRole('button', { name: /readable backup/ })).toBeTruthy();
    expect(screen.getByRole('button', { name: /encrypted copy/ })).toBeTruthy();
  });
});

describe('Tenant page rollback', () => {
  afterEach(() => cleanup());
  it('pauses links calmly and offers to trust the server again, after a confirmation', async () => {
    const check = { matches: false, how: 'older_than_seen', served_digest: 'a', app_digest: 'a', differing: [], release: 0, rolled_back: true, served_release: 1, seen_release: 4 };
    const fake = new FakeBackend({
      hosting_status: () => ({
        available: true, hosted: true, server: 'https://hosting.example', signed_in: false, email: null,
        signin_pending: false, account: null, plan: null, banner: null, page_check: check, error: null,
      }),
      hosting_info: () => { throw { code: 'offline', message: 'offline' }; },
      hosting_page_trust_again: () => ({ ...check, matches: true, how: 'same_as_app', rolled_back: false, release: 1 }),
    });
    useBackend(fake);
    const ok = window.confirm;
    let asked = '';
    window.confirm = (m?: string) => {
      asked = m ?? '';
      return true;
    };
    render(Hosting, { isOwner: true, syncOn: true, deviceName: 'x', onkey: () => {} });
    const note = await screen.findByTestId('page-rolled-back');
    expect(note.textContent).toContain('links you already gave out keep working');
    expect(screen.getByTestId('page-releases').textContent).toContain('release 1');
    expect(screen.getByTestId('page-releases').textContent).toContain('release 4');
    await fireEvent.click(within(note).getByRole('button', { name: "Trust this server's page again" }));
    expect(await screen.findByTestId('page-check')).toBeTruthy();
    expect(fake.calls.filter((c) => c.cmd === 'hosting_page_trust_again').length).toBe(1);
    expect(asked).toContain('release 1');
    expect(asked).toContain('release 4');
    expect(asked).toContain('Housewright support will never ask you to do this');
    window.confirm = ok;
  });
});
