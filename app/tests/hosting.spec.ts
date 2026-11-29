import { test, expect, type Page } from '@playwright/test';
import { spawn, type ChildProcess } from 'node:child_process';
import { createHmac } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync, writeFileSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

// Phase 11 on the real web build against a local hosted server whose
// providers are all fakes (nothing is sent or charged): sign up by the
// e-mailed link, start the trial, switch on extras after their disclosure
// screens, push with a stubbed browser subscription, AI label reading
// after the photo is shown, pay and cancel through signed test webhooks,
// the calm lapse banner, the encrypted download, and deleting the account.

const PHOTO = readFileSync(new URL('./fixtures/rating-plate-synthetic.jpg', import.meta.url));
const BIN = process.env.HW_SERVER_BIN ?? new URL('../../target/debug/housewright-server', import.meta.url).pathname;
const PORT = 19000 + Math.floor(Math.random() * 1000);
const URL_ = `http://127.0.0.1:${PORT}`;
const SECRET = 'e2e-webhook-secret-not-real';
const EMAIL = 'ana@example.org';
let dir = '';
let server: ChildProcess | null = null;

interface Sent {
  kind: string;
  to: string;
  subject: string;
  text: string;
  bytes: number;
  reference?: string;
}

function outbox(): Sent[] {
  const f = join(dir, 'outbox', 'outbox.jsonl');
  if (!existsSync(f)) return [];
  return readFileSync(f, 'utf8')
    .split('\n')
    .filter(Boolean)
    .map((l) => JSON.parse(l) as Sent);
}

async function waitFor<T>(f: () => T | undefined, what: string): Promise<T> {
  for (let i = 0; i < 100; i++) {
    const v = f();
    if (v !== undefined) return v;
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error(`timed out waiting for ${what}`);
}

async function webhook(event: object) {
  const body = JSON.stringify(event);
  const ts = Math.floor(Date.now() / 1000);
  const h1 = createHmac('sha256', SECRET).update(`${ts}:${body}`).digest('hex');
  const r = await fetch(`${URL_}/v1/billing/webhook`, {
    method: 'POST',
    headers: { 'content-type': 'application/json', 'paddle-signature': `ts=${ts};h1=${h1}` },
    body,
  });
  expect(r.status).toBe(200);
}

function subscription(id: string, txn: string | null, status: string, occurred: string) {
  return {
    event_id: id,
    event_type: 'subscription.updated',
    occurred_at: occurred,
    data: {
      id: 'sub_e2e',
      status,
      customer_id: 'ctm_e2e',
      transaction_id: txn,
      billing_cycle: { interval: 'month', frequency: 1 },
      items: [{ price: { id: 'pri_e2e_month' }, quantity: 1 }],
    },
  };
}

test.beforeAll(async () => {
  dir = mkdtempSync(join(tmpdir(), 'hw-e2e-hosting-'));
  writeFileSync(join(dir, 'whsec'), SECRET);
  writeFileSync(
    join(dir, 'hosted.toml'),
    `public_url = "${URL_}"
[providers]
billing = "fake"
email = "fake"
sms = "fake"
labels = "fake"
push = "fake"
outbox = "${join(dir, 'outbox')}"
[paddle]
webhook_secret_file = "${join(dir, 'whsec')}"
price_month = "pri_e2e_month"
price_year = "pri_e2e_year"
price_block_month = "pri_e2e_bm"
price_block_year = "pri_e2e_by"
price_texts = "pri_e2e_texts"
price_labels = "pri_e2e_labels"
`,
  );
  server = spawn(
    BIN,
    [
      '--listen',
      `127.0.0.1:${PORT}`,
      '--data-dir',
      join(dir, 'data'),
      '--no-recall-feed',
      '--hosted',
      join(dir, 'hosted.toml'),
      // Browsers may start a sign-in only from the app's own origins
      // (review HO-7); the web build under test is served from here.
      '--app-origin',
      'http://localhost:4173',
    ],
    { stdio: ['ignore', 'ignore', 'pipe'] },
  );
  for (let i = 0; i < 100; i++) {
    try {
      const r = await fetch(`${URL_}/v1/health`);
      if (r.ok) return;
    } catch {
      /* not up yet */
    }
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error('server did not start');
});

test.afterAll(async () => {
  if (server) {
    const s = server;
    await new Promise<void>((done) => {
      s.on('exit', () => done());
      s.kill('SIGTERM');
    });
  }
  rmSync(dir, { recursive: true, force: true });
});

async function goHash(page: Page, hash: string) {
  await page.evaluate((h) => (location.hash = h), hash);
}

test('hosting: sign up, trial, extras, AI labels, pay, cancel, lapse, download, delete', async ({ browser }) => {
  test.setTimeout(420_000);
  const ctx = await browser.newContext({ permissions: ['notifications'] });
  // A stand-in browser push subscription (headless Chrome has no push
  // service); the keys are RFC 8291's example, a valid P-256 point.
  await ctx.addInitScript(() => {
    const b64 = (s: string) => Uint8Array.from(atob(s.replace(/-/g, '+').replace(/_/g, '/')), (c) => c.charCodeAt(0)).buffer;
    const sub = {
      endpoint: 'https://fcm.googleapis.com/fcm/send/e2e-test',
      getKey: (n: string) =>
        n === 'p256dh'
          ? b64('BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4=')
          : b64('BTBZMqHH6r4Tts7J_aSIgg=='),
      unsubscribe: async () => true,
    };
    if ('PushManager' in window) {
      PushManager.prototype.subscribe = async () => sub as unknown as PushSubscription;
      PushManager.prototype.getSubscription = async () => null;
    }
  });
  const page = await ctx.newPage();
  const errors: string[] = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('dialog', (d) => d.accept());

  await page.goto('/');
  await page.getByLabel('Your name').fill('Ana');
  await page.getByRole('button', { name: 'Next: the home questions', exact: true }).click();
  await expect(page.getByText('Question 1 of 10')).toBeVisible();

  // Sync offers three equal ways; hosting asks only for an e-mail address.
  await goHash(page, '#/sync');
  const card = page.getByTestId('hosting');
  await expect(card.getByRole('button', { name: 'Send me a sign-in link' })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Your own server' })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'This device only' })).toBeVisible();
  await card.getByText('Hosting address').click();
  await card.getByLabel('Address', { exact: true }).fill(URL_);
  await card.getByLabel('Your e-mail address').fill(EMAIL);
  await card.getByRole('button', { name: 'Send me a sign-in link' }).click();
  const shown = (await page.getByTestId('match-number').textContent())!.trim();
  expect(shown).toMatch(/^\d{4}$/);
  await page.screenshot({ path: 'test-results/hosting-check-email.png', fullPage: true });

  // The e-mailed link opens a page that shows the same number and asks.
  const mail = await waitFor(() => outbox().find((m) => m.kind === 'email' && m.to === EMAIL), 'the sign-in e-mail');
  const link = /(http:\/\/\S+\/a\/#t=\S+)/.exec(mail.text)![1];
  // Review M4: the number is never in the e-mail; the page asks for it.
  expect(mail.text).not.toContain(` ${shown} `);
  const mailPage = await ctx.newPage();
  await mailPage.goto(link);
  await mailPage.getByLabel('Number shown in the app').fill(shown);
  await mailPage.screenshot({ path: 'test-results/hosting-signin-page.png', fullPage: true });
  await mailPage.getByRole('button', { name: 'Sign me in' }).click();
  await expect(mailPage.getByText(/Signed in\. Go back/)).toBeVisible();
  await mailPage.close();

  // Signed in: start the trial; the recovery key is shown once, as for sync.
  await expect(card.getByText(`Signed in as ${EMAIL}`)).toBeVisible({ timeout: 15_000 });
  await card.getByRole('button', { name: 'Start the free trial' }).click();
  await expect(page.getByTestId('recovery-key')).toBeVisible({ timeout: 30_000 });
  await page.getByLabel("I've written it down or printed it").check();
  await page.getByRole('button', { name: 'Done' }).click();
  await expect(page.getByText('Sync is on')).toBeVisible();
  await expect(page.getByTestId('plan-state')).toContainText('Free trial until');
  await expect(page.getByTestId('plan-state')).toContainText('Nothing is charged');
  // The tenant page check ran during the first sync (D-216), through the
  // browser, across origins.
  await expect(page.getByTestId('page-check')).toContainText('matches the published release');
  await page.screenshot({ path: 'test-results/hosting-trial.png', fullPage: true });

  // Extras: e-mail reminders, after the disclosure screen.
  await page.getByRole('link', { name: /Extras: reminders by e-mail/ }).click();
  const emailCard = page.getByTestId('extra-email_reminders');
  await emailCard.getByRole('button', { name: /What it shares/ }).click();
  const d = page.getByTestId('disclosure');
  await expect(d.getByText(/The e-mail address you add/)).toBeVisible();
  await expect(d.getByText(/only if you tick/)).toBeVisible();
  await page.screenshot({ path: 'test-results/hosting-disclosure.png', fullPage: true });
  await d.getByRole('button', { name: 'Switch on' }).click();
  await emailCard.getByRole('button', { name: 'Add an address' }).click();
  await emailCard.getByLabel('E-mail address', { exact: true }).fill(EMAIL);
  await expect(emailCard.getByLabel(/Include task titles/)).not.toBeChecked();
  await emailCard.getByRole('button', { name: 'Send a code' }).click();
  const codeMail = await waitFor(() => outbox().find((m) => m.kind === 'email' && m.subject.includes('reminder code')), 'the code');
  await emailCard.getByLabel('The code we just sent there').fill(codeMail.subject.replace(/\D/g, ''));
  await emailCard.getByRole('button', { name: 'Confirm' }).click();
  await expect(emailCard.getByText(/a…@example\.org, without titles/)).toBeVisible();

  // Push, contentless by default.
  const pushCard = page.getByTestId('extra-push_reminders');
  await pushCard.getByRole('button', { name: /What it shares/ }).click();
  await page.getByTestId('disclosure').getByRole('button', { name: 'Switch on' }).click();
  await expect(pushCard.getByLabel(/You have something due/)).toBeChecked();
  await pushCard.getByRole('button', { name: 'Use push in this browser' }).click();
  await expect(pushCard.getByText(/this browser, without titles/)).toBeVisible();

  // Texts and AI label reading wait for a paid plan (review H2).
  await expect(page.getByTestId('extra-ai_labels').getByTestId('paid-only')).toBeVisible();
  await expect(page.getByTestId('extra-text_reminders').getByTestId('paid-only')).toBeVisible();

  // Paying: the checkout opens the payment page; the test webhook says paid.
  await goHash(page, '#/sync');
  const popup = ctx.waitForEvent('page');
  await card.getByRole('button', { name: '$5 a month' }).click();
  await (await popup).close();
  const checkout = await waitFor(() => outbox().find((m) => m.kind === 'billing' && m.subject === 'checkout'), 'the checkout');
  // The event names the server's own checkout reference (review M2).
  await webhook(subscription('evt_e2e_1', checkout.reference!, 'active', new Date().toISOString()));
  await goHash(page, '#/settings');
  await goHash(page, '#/sync');
  await expect(page.getByTestId('plan-state')).toContainText('Paid plan');

  // AI label reading: switched on, then offered beside the device's reader.
  await goHash(page, '#/extras');
  const aiCard = page.getByTestId('extra-ai_labels');
  await aiCard.getByRole('button', { name: /What it shares/ }).click();
  await expect(page.getByTestId('disclosure').getByText(/Only the one photo you choose/)).toBeVisible();
  await page.getByTestId('disclosure').getByRole('button', { name: 'Switch on' }).click();
  await expect(aiCard.getByText('On', { exact: true })).toBeVisible();
  await page.screenshot({ path: 'test-results/hosting-extras.png', fullPage: true });

  await goHash(page, '#/add');
  await page.getByRole('button', { name: 'Start from a photo of its label' }).click();
  await page.getByLabel('Photograph the label').setInputFiles({ name: 'plate.jpg', mimeType: 'image/jpeg', buffer: PHOTO });
  const reader = page.getByTestId('label-reader');
  await expect(reader.getByText('Check what was read.')).toBeVisible({ timeout: 180_000 });
  await reader.getByRole('button', { name: 'Read it with AI instead' }).click();
  const confirmAi = page.getByTestId('ai-confirm');
  await expect(confirmAi.getByRole('img')).toBeVisible();
  await expect(confirmAi.getByText(/This one photo will be sent/)).toBeVisible();
  const before = outbox().filter((m) => m.kind === 'labels').length;
  expect(before).toBe(0);
  await page.screenshot({ path: 'test-results/hosting-ai-confirm.png', fullPage: true });
  await confirmAi.getByRole('button', { name: 'Send this photo' }).click();
  await expect(reader.getByTestId('ai-read')).toContainText('Check every character');
  await expect(reader.getByLabel('Model')).toHaveValue('WH-40E');
  const sent = outbox().filter((m) => m.kind === 'labels');
  expect(sent.length).toBe(1);
  expect(sent[0].bytes).toBe(PHOTO.length);

  await goHash(page, '#/sync');

  // Cancelling: one tap, one confirmation.
  await card.getByRole('button', { name: 'Cancel plan' }).click();
  await card.getByRole('button', { name: 'Cancel my plan' }).click();
  await waitFor(() => outbox().find((m) => m.kind === 'billing' && m.subject === 'cancel'), 'the cancellation');

  // The payment service ends it: hosting pauses, calmly.
  await webhook(subscription('evt_e2e_2', null, 'canceled', new Date(Date.now() + 1000).toISOString()));
  await goHash(page, '#/settings');
  await goHash(page, '#/sync');
  await expect(page.getByTestId('hosting-banner')).toContainText('Everything is still on this device');
  await expect(page.getByTestId('plan-state')).toContainText('Paused');
  await page.screenshot({ path: 'test-results/hosting-paused.png', fullPage: true });
  await goHash(page, '#/today');
  await expect(page.getByTestId('hosting-banner')).toContainText('Housewright hosting is paused');
  await page.getByTestId('hosting-banner').getByRole('button', { name: 'OK' }).click();
  await expect(page.getByTestId('hosting-banner')).toHaveCount(0);
  const lapse = outbox().find((m) => m.kind === 'email' && m.subject.includes('paused'));
  expect(lapse?.text).toContain('Nothing is lost');

  // Download everything: the encrypted copy opens as a one-time address.
  await goHash(page, '#/sync');
  const dl = ctx.waitForEvent('response', (r) => r.url().includes('/v1/archive/'));
  await card.getByRole('button', { name: "The server's encrypted copy" }).click();
  const archive = await dl;
  expect(archive.status()).toBe(200);
  expect(archive.headers()['content-type']).toBe('application/x-tar');
  for (const p of ctx.pages()) if (p !== page) await p.close().catch(() => {});

  // Deleting the account: the address typed again; the device keeps it all.
  await card.getByRole('button', { name: /Delete my hosting account/ }).click();
  await card.getByLabel(`Type ${EMAIL} to confirm`).fill(EMAIL);
  await card.getByRole('button', { name: 'Delete it' }).click();
  await expect(page.getByText(/Sync is off/)).toBeVisible({ timeout: 15_000 });
  const health = await (await fetch(`${URL_}/v1/health`)).json();
  expect(health.hosting.seller).toBe('{{SELLER_NAME}}');
  await goHash(page, '#/things');
  await expect(page.getByRole('heading', { level: 1 })).toBeVisible();

  expect(errors).toEqual([]);
});
