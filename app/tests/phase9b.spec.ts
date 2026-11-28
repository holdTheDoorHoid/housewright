import { test, expect, type Page } from '@playwright/test';
import { spawn, type ChildProcess } from 'node:child_process';
import { createServer, type Server } from 'node:http';
import { mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

// Phase 9b on the real web build: the owner's recall tiers (a recall that
// names a model, a brand-only quiet card, nothing for a known model that is
// not named), recalls through the sync server's feed (a local server
// downloading from a stand-in CPSC; the browser asks the CPSC nothing),
// the master inventory with belongings and the insurance flag, and the
// household's ratings, notes and look-up links for a contractor.

const RECALLS = readFileSync(new URL('../../crates/core/tests/fixtures/cpsc/recalls-2026-10.json', import.meta.url));
const BIN = process.env.HW_SERVER_BIN ?? new URL('../../target/debug/housewright-server', import.meta.url).pathname;
const EVIDENCE = '../docs/phase-9b-evidence';
mkdirSync(EVIDENCE, { recursive: true });

async function firstRun(page: Page) {
  await page.goto('/');
  await page.getByLabel('Your name').fill('Alex');
  await page.getByRole('button', { name: 'Next: the home questions', exact: true }).click();
  await expect(page.getByText('Question 1 of 10')).toBeVisible();
}

async function goHash(page: Page, hash: string) {
  await page.evaluate((h) => (location.hash = h), hash);
}

/** A belonging from the master inventory's quick form. */
async function belonging(page: Page, name: string, kind: string, o: { value?: string; make?: string; model?: string } = {}) {
  await goHash(page, '#/inventory');
  await page.getByTestId('add-belonging').click();
  const f = page.getByTestId('belonging-form');
  await f.getByLabel('What is it?').fill(name);
  await f.getByLabel('Kind').selectOption({ label: kind });
  if (o.value) await f.getByLabel(/Worth now/).fill(o.value);
  if (o.make || o.model) {
    // The extra fields stay open after the first belonging.
    const more = f.getByRole('button', { name: /Add price, receipt/ });
    if (await more.count()) await more.click();
    if (o.make) await f.getByLabel('Make').fill(o.make);
    if (o.model) await f.getByLabel('Model').fill(o.model);
  }
  await f.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.getByTestId('belonging-form')).toHaveCount(0);
}

/** Intercept the CPSC: answer every window with the recorded response. */
async function fakeCpsc(page: Page): Promise<string[]> {
  const asked: string[] = [];
  await page.route('https://www.saferproducts.gov/**', async (route) => {
    asked.push(route.request().url());
    await route.fulfill({
      status: 200,
      contentType: 'application/json',
      headers: { 'access-control-allow-origin': '*' },
      body: RECALLS,
    });
  });
  return asked;
}

test('recall tiers: a named model notifies, a brand-only thing gets a quiet card, a known model gets nothing', async ({ page }) => {
  test.setTimeout(240_000);
  const errors: string[] = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('dialog', (d) => d.accept());
  const asked = await fakeCpsc(page);
  await firstRun(page);
  await belonging(page, 'Space heater', 'Small appliances', { make: 'Dreo', model: 'DR-HSH015' });
  await belonging(page, 'Bedroom space heater', 'Small appliances', { make: 'Dreo' });
  await belonging(page, 'Garage space heater', 'Small appliances', { make: 'DREO', model: 'DR-HSP004' });

  await goHash(page, '#/recalls');
  await page.getByTestId('recalls-on').click();
  // One strong match (the named model)...
  await expect(page.getByTestId('recall-match')).toHaveCount(1, { timeout: 120_000 });
  const m = page.getByTestId('recall-match');
  await expect(m).toContainText('This recall names your model');
  await expect(m).toContainText('Space heater');
  await expect(m).not.toContainText('Garage');
  // ...one quiet card for the thing with no model, with the model prompt...
  const q = page.getByTestId('recall-quiet');
  await expect(q).toHaveCount(1);
  await expect(q).toContainText('Bedroom space heater');
  await expect(q.getByRole('link', { name: 'Photograph the label' })).toBeVisible();
  await expect(q.getByRole('link', { name: 'Type the model' })).toBeVisible();
  // ...and nothing at all for the heater whose model is recorded and not named.
  await expect(page.getByText('Garage space heater')).toHaveCount(0);
  await expect(page.getByTestId('recall-status')).toContainText('downloads the list from the CPSC about once a day');
  // Only dates were asked for.
  expect(asked.length).toBeGreaterThanOrEqual(10);
  for (const u of asked) {
    expect([...new URL(u).searchParams.keys()]).toEqual(['format', 'RecallDateStart', 'RecallDateEnd']);
    expect(u).not.toMatch(/DR-HSH015|DR-HSP004|Dreo|heater/i);
  }
  await expect(page.locator('.toast')).toHaveCount(0, { timeout: 15_000 });
  await page.screenshot({ path: `${EVIDENCE}/recall-tiers.png`, fullPage: true });

  // Today: the strong card; the quiet one is on the Recalls screen.
  await page.getByRole('link', { name: 'Today' }).click();
  await expect(page.getByTestId('recall-card')).toBeVisible();

  // The quiet card's "Type the model" opens the thing's edit form; with the
  // exact model the card goes and, when it is not named, nothing replaces it.
  await goHash(page, '#/recalls');
  await page.getByTestId('recall-quiet').getByRole('link', { name: 'Type the model' }).click();
  await expect(page.getByTestId('thing-edit')).toBeVisible();
  await page.getByTestId('thing-edit').getByLabel('Model', { exact: true }).fill('DR-HSP999');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.getByTestId('add-model')).toHaveCount(0);
  await goHash(page, '#/recalls');
  await expect(page.getByTestId('recall-match')).toHaveCount(1);
  await expect(page.getByTestId('recall-quiet')).toHaveCount(0);

  // "Photograph the label" opens the label reader on the thing.
  await belonging(page, 'Office heater', 'Small appliances', { make: 'Dreo' });
  await goHash(page, '#/recalls');
  await page.getByTestId('recall-quiet').getByRole('link', { name: 'Photograph the label' }).click();
  await expect(page.getByTestId('thing-edit')).toBeVisible();
  await expect(page.getByText(/photo of the label|Choose a photo|Take a photo/i).first()).toBeVisible();
  expect(errors).toEqual([]);
});

test('master inventory: belongings, the insurance flag and the export that follows it', async ({ page }) => {
  test.setTimeout(240_000);
  const errors: string[] = [];
  page.on('pageerror', (e) => errors.push(e.message));
  await firstRun(page);
  await belonging(page, 'Engagement ring', 'Jewellery and watches', { value: '4200' });
  await belonging(page, 'Road bike', 'Bikes and sports gear');
  // A system with no value: in the master inventory, not insured by default.
  await goHash(page, '#/add');
  await page.getByLabel('What is it?').fill('furnace');
  await page.getByRole('button', { name: /^Furnace \d+ tasks/ }).click();
  await page.getByRole('button', { name: 'Add', exact: true }).click();
  await page.getByRole('button', { name: 'Not now' }).click();
  await expect(page.getByRole('button', { name: 'Edit details' })).toBeVisible();
  await expect(page.getByTestId('thing-insured')).toContainText('Not in the insurance inventory');

  await goHash(page, '#/inventory');
  const rows = page.getByTestId('inventory-row');
  await expect(rows).toHaveCount(3);
  await expect(page.getByTestId('inventory-totals')).toContainText('2 in the insurance inventory');
  await expect(page.getByTestId('inventory-totals')).toContainText('$4,200.00');
  const furnace = rows.filter({ hasText: 'Furnace' });
  await expect(furnace.getByRole('checkbox')).not.toBeChecked();
  await furnace.getByRole('checkbox').check();
  await expect(page.getByTestId('inventory-totals')).toContainText('3 in the insurance inventory');
  // Filters: belongings only.
  await page.getByLabel('Kind').selectOption({ label: 'Belongings' });
  await expect(rows).toHaveCount(2);
  await page.getByLabel('Kind').selectOption({ label: 'All kinds' });
  await page.getByLabel('Value').selectOption('over');
  await expect(rows).toHaveCount(1);
  await page.getByLabel('Value').selectOption({ label: 'Any value' });
  // The bike out again.
  await rows.filter({ hasText: 'Road bike' }).getByRole('checkbox').uncheck();
  await expect(page.getByTestId('inventory-totals')).toContainText('2 in the insurance inventory');
  await expect(page.locator('.toast')).toHaveCount(0, { timeout: 15_000 });
  await page.screenshot({ path: `${EVIDENCE}/master-inventory.png`, fullPage: true });

  await goHash(page, '#/insurance');
  await expect(page.getByTestId('inventory-summary')).toContainText('2 things');
  expect(errors).toEqual([]);
});

test('a contractor: everyone rates, household notes, and look-up links that open outside', async ({ page }) => {
  test.setTimeout(120_000);
  const errors: string[] = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('dialog', (d) => d.accept());
  await firstRun(page);
  await goHash(page, '#/contractors');
  await page.getByRole('button', { name: 'Add a contractor' }).click();
  const form = page.getByTestId('contractor-form');
  await form.getByLabel('Name', { exact: true }).fill('Ana Ruiz');
  await form.getByLabel('Company (optional)').fill('Ruiz & Sons Plumbing');
  await form.getByLabel('Where they work').fill('Philadelphia');
  await form.getByLabel('Your rating').selectOption('4');
  await form.getByLabel('Would you hire them again?').selectOption('yes');
  await form.getByLabel('A note for your household (optional)').fill('Fixed the leak in an hour');
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(page.getByRole('heading', { name: 'Ana Ruiz', level: 1 })).toBeVisible();
  await expect(page.getByTestId('household-score')).toContainText('4.0 of 5');
  await expect(page.getByTestId('household-score')).toContainText('1 rating');
  await expect(page.getByTestId('household-note')).toContainText('Fixed the leak in an hour');
  await expect(page.getByTestId('household-note')).toContainText('Alex');
  // Change my rating on the page; add another note.
  await page.getByTestId('private').getByLabel('Your rating').selectOption('2');
  await expect(page.getByTestId('household-score')).toContainText('2.0 of 5');
  await page.getByLabel('Add a note for your household').fill('Second visit ran late');
  await page.getByRole('button', { name: 'Add note' }).click();
  await expect(page.getByTestId('household-note')).toHaveCount(2);

  // Look-up links: opened outside the app, nothing fetched by the app.
  const opened: string[] = [];
  await page.context().route(/google\.com|yelp\.com|bbb\.org/, async (route) => {
    opened.push(route.request().url());
    await route.fulfill({ status: 200, contentType: 'text/html', body: '<p>search</p>' });
  });
  const popup = page.waitForEvent('popup');
  await page.getByTestId('look-up-google_maps').click();
  const p = await popup;
  expect(p.url()).toBe('https://www.google.com/maps/search/?api=1&query=Ruiz+%26+Sons+Plumbing+Philadelphia');
  await p.close();
  await expect(page.getByTestId('look-up-yelp')).toBeVisible();
  await expect(page.getByTestId('look-up-bbb')).toBeVisible();
  expect(opened.every((u) => !u.includes('Fixed the leak'))).toBe(true);
  await expect(page.locator('.toast')).toHaveCount(0, { timeout: 15_000 });
  await page.screenshot({ path: `${EVIDENCE}/contractor-household.png`, fullPage: true });

  // The owner's switch for limited members, off by default.
  await goHash(page, '#/contractors');
  await expect(page.getByTestId('limited-see-opinions')).not.toBeChecked();
  expect(errors).toEqual([]);
});

// -- recalls through the sync server's feed --------------------------------

const PORT = 19000 + Math.floor(Math.random() * 500);
const CPORT = PORT + 600;
const TOKEN = 'E2E-TOKEN-9B';
let dataDir = '';
let server: ChildProcess | null = null;
let cpsc: Server | null = null;
const cpscAsked: string[] = [];

test.describe('with a sync server', () => {
  test.beforeAll(async () => {
    // A stand-in CPSC for the server (the browser's own CPSC requests are
    // intercepted separately, and must not happen at all).
    cpsc = createServer((req, res) => {
      cpscAsked.push(req.url ?? '');
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(RECALLS);
    });
    await new Promise<void>((done) => cpsc!.listen(CPORT, '127.0.0.1', () => done()));
    dataDir = mkdtempSync(join(tmpdir(), 'hw-e2e-feed-'));
    server = spawn(
      BIN,
      [
        '--listen', `127.0.0.1:${PORT}`,
        '--data-dir', dataDir,
        '--registration-token', TOKEN,
        '--recall-source', `http://127.0.0.1:${CPORT}/RestWebServices/Recall`,
        '--recall-pause-ms', '0',
      ],
      { stdio: ['ignore', 'ignore', 'pipe'] },
    );
    for (let i = 0; i < 100; i++) {
      try {
        if ((await fetch(`http://127.0.0.1:${PORT}/v1/health`)).ok && cpscAsked.length >= 10) return;
      } catch {
        /* not up yet */
      }
      await new Promise((r) => setTimeout(r, 100));
    }
    throw new Error('server did not start or did not download');
  });

  test.afterAll(async () => {
    if (server) {
      const s = server;
      server = null;
      await new Promise<void>((done) => {
        s.on('exit', () => done());
        s.kill('SIGTERM');
      });
    }
    await new Promise<void>((done) => (cpsc ? cpsc.close(() => done()) : done()));
    rmSync(dataDir, { recursive: true, force: true });
  });

  test('a syncing household gets recalls from its server, and the browser asks the CPSC nothing', async ({ page }) => {
    test.setTimeout(180_000);
    const errors: string[] = [];
    page.on('pageerror', (e) => errors.push(e.message));
    const direct = await fakeCpsc(page);
    const feed: string[] = [];
    page.context().on('request', (r) => {
      if (r.url().includes('/v1/recalls')) feed.push(r.url());
    });
    await firstRun(page);
    await belonging(page, 'Space heater', 'Small appliances', { make: 'Dreo', model: 'DR-HSH015' });
    await goHash(page, '#/sync');
    await page.getByLabel('Server address').fill(`http://127.0.0.1:${PORT}`);
    await page.getByLabel('Name for this device').fill("Alex's browser");
    await page.getByLabel(/Registration token/).fill(TOKEN);
    await page.getByRole('button', { name: 'Turn on sync' }).click();
    await page.getByLabel("I've written it down or printed it").check();
    await page.getByRole('button', { name: 'Done' }).click();
    await expect(page.getByText('Sync is on')).toBeVisible();

    await goHash(page, '#/recalls');
    await page.getByTestId('recalls-on').click();
    await expect(page.getByTestId('recall-match')).toHaveCount(1, { timeout: 60_000 });
    await expect(page.getByTestId('recall-status')).toContainText('through your sync server');
    // The browser never asked the CPSC; the server did, for everyone.
    expect(direct).toEqual([]);
    expect(cpscAsked.every((u) => !/Dreo|DR-HSH015|heater/i.test(u))).toBe(true);
    // Any feed request the browser made carried the cursor only.
    for (const u of feed) {
      expect([...new URL(u).searchParams.keys()]).toEqual(['since']);
    }
    await expect(page.locator('.toast')).toHaveCount(0, { timeout: 15_000 });
    await page.screenshot({ path: `${EVIDENCE}/recalls-from-the-sync-server.png`, fullPage: true });
    expect(errors).toEqual([]);
  });
});
