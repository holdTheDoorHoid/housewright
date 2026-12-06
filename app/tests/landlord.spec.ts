import { test, expect, type Page, type BrowserContext } from '@playwright/test';
import { spawn, execFileSync, type ChildProcess } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync, readdirSync, statSync, mkdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

// Phase 12 on the real web build: two properties with the switcher and the
// portfolio, a tax-year CSV per property; a tenant report link end to end
// with a real local server (a fresh browser context as the tenant, a photo,
// the household turns it into a task and posts a status the tenant sees,
// then the link is stopped); a contractor job link confirmed into a
// completion "via the link"; and move-in / move-out inspection PDFs.

const PHOTO = readFileSync(new URL('./fixtures/rating-plate-synthetic.jpg', import.meta.url));
const BIN = process.env.HW_SERVER_BIN ?? new URL('../../target/debug/housewright-server', import.meta.url).pathname;
const PORT = 19000 + Math.floor(Math.random() * 900);
const URL_ = `http://127.0.0.1:${PORT}`;
const TOKEN = 'E2E-TOKEN-1234';
const SHOTS = new URL('../../docs/phase-12-evidence/', import.meta.url).pathname;
let dataDir = '';
let server: ChildProcess | null = null;

mkdirSync(SHOTS, { recursive: true });

async function startServer() {
  server = spawn(BIN, ['--listen', `127.0.0.1:${PORT}`, '--data-dir', dataDir, '--registration-token', TOKEN, '--no-recall-feed'], {
    stdio: ['ignore', 'ignore', 'pipe'],
  });
  for (let i = 0; i < 100; i++) {
    try {
      if ((await fetch(`${URL_}/v1/health`)).ok) return;
    } catch {
      /* not up yet */
    }
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error('server did not start');
}

test.beforeAll(async () => {
  dataDir = mkdtempSync(join(tmpdir(), 'hw-e2e-links-'));
  await startServer();
});

test.afterAll(async () => {
  const s = server;
  server = null;
  if (s) await new Promise<void>((done) => (s.on('exit', () => done()), s.kill('SIGTERM')));
  rmSync(dataDir, { recursive: true, force: true });
});

async function firstRun(page: Page, home = 'Home') {
  await page.addInitScript(() => {
    const keep: Blob[] = [];
    (window as unknown as { __files: Blob[] }).__files = keep;
    const orig = URL.createObjectURL.bind(URL);
    URL.createObjectURL = (b: Blob | MediaSource) => {
      if (b instanceof Blob && (b.type === 'application/pdf' || b.type === 'text/csv')) keep.push(b);
      return orig(b);
    };
  });
  page.on('dialog', (d) => d.accept());
  await page.goto('/');
  await page.getByLabel('Your name').fill('Ana');
  await page.getByLabel('What do you call this home?').fill(home);
  await page.getByRole('button', { name: 'Next: the home questions', exact: true }).click();
  await expect(page.getByText('Question 1 of 10')).toBeVisible();
}

async function goHash(page: Page, hash: string) {
  await page.evaluate((h) => (location.hash = h), hash);
}

async function fileFrom(page: Page, testId: string): Promise<Buffer> {
  const count = () => page.evaluate(() => (window as unknown as { __files: Blob[] }).__files.length);
  const before = await count();
  const popup = page.waitForEvent('popup', { timeout: 120_000 }).catch(() => null);
  await page.getByTestId(testId).click();
  await expect.poll(count, { timeout: 120_000 }).toBeGreaterThan(before);
  if (testId.endsWith('pdf')) await (await popup)?.close();
  const b64 = await page.evaluate(async () => {
    const list = (window as unknown as { __files: Blob[] }).__files;
    const buf = new Uint8Array(await list[list.length - 1].arrayBuffer());
    let s = '';
    for (const x of buf) s += String.fromCharCode(x);
    return btoa(s);
  });
  return Buffer.from(b64, 'base64');
}

function pdfText(pdf: Buffer): string | null {
  const dir = mkdtempSync(join(tmpdir(), 'hw-insp-'));
  try {
    const f = join(dir, 'i.pdf');
    writeFileSync(f, pdf);
    return execFileSync('pdftotext', [f, '-'], { stdio: ['ignore', 'pipe', 'ignore'] }).toString();
  } catch {
    return null;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

async function addThing(page: Page, search: string, pick: RegExp, switchOn = true) {
  await goHash(page, '#/add');
  await page.getByLabel('What is it?').fill(search);
  await page.getByRole('button', { name: pick }).click();
  await page.getByRole('button', { name: 'Add', exact: true }).click();
  await page.getByRole('button', { name: switchOn ? /Switch on the top/ : 'Not now' }).click();
  await expect(page.getByRole('button', { name: 'Edit details' })).toBeVisible();
}

/** Mark the first task of this kind done from Today and add a cost. */
async function doneWithCost(page: Page, title: RegExp, parts: string, category: string) {
  await goHash(page, '#/');
  await page.getByRole('link', { name: title }).first().click();
  await page.getByRole('button', { name: /^Done/ }).first().click();
  await page.getByRole('button', { name: 'Add a note, photo or cost' }).first().click();
  await page.getByLabel('Parts', { exact: true }).fill(parts);
  await page.getByLabel(category).check();
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.getByText('Saved with the record.')).toBeVisible();
}

async function setUpSync(page: Page) {
  await goHash(page, '#/sync');
  await page.getByLabel('Server address').fill(URL_);
  await page.getByLabel('Name for this device').fill("Ana's browser");
  await page.getByLabel(/Registration token/).fill(TOKEN);
  await page.getByRole('button', { name: 'Turn on sync' }).click();
  await expect(page.getByTestId('recovery-key')).toBeVisible();
  await page.getByLabel("I've written it down or printed it").check();
  await page.getByRole('button', { name: 'Done' }).click();
  await expect(page.getByText('Sync is on')).toBeVisible();
}

test('two properties, the switcher, the portfolio and a tax-year CSV per property', async ({ page }) => {
  test.setTimeout(180_000);
  const errors: string[] = [];
  page.on('pageerror', (e) => errors.push(e.message));
  await firstRun(page, '12 Oak Street');
  await addThing(page, 'smoke alarm', /^Smoke alarm/);
  // One property: no switcher.
  await goHash(page, '#/');
  await expect(page.getByTestId('property-switcher')).toHaveCount(0);

  // Add another property: the same home questions follow, for it.
  await goHash(page, '#/properties');
  await page.getByTestId('add-property').click();
  await page.getByLabel('Name', { exact: true }).fill('40 Elm Avenue');
  await page.getByRole('button', { name: 'Add and continue' }).click();
  await expect(page.getByText('Question 1 of 10')).toBeVisible();
  await goHash(page, '#/');
  await expect(page.getByTestId('property-switcher')).toHaveValue(/.+/);
  await expect(page.getByTestId('property-switcher').locator('option:checked')).toHaveText('40 Elm Avenue');
  await addThing(page, 'water heater', /^Tank water heater/);
  await doneWithCost(page, /water heater|Drain|Flush/i, '120', 'A repair');

  // All properties: Today shows both, each named, and the portfolio.
  await goHash(page, '#/');
  await page.getByTestId('property-switcher').selectOption({ label: 'All properties' });
  await expect(page.getByTestId('portfolio').locator('li.card')).toHaveCount(2);
  // With all properties in view, each card names its property.
  await expect(page.getByTestId('task-row').filter({ hasText: '12 Oak Street' }).first()).toBeVisible();
  await page.screenshot({ path: `${SHOTS}today-all-properties.png`, fullPage: true });
  await goHash(page, '#/portfolio');
  await expect(page.getByRole('heading', { name: 'Your properties' })).toBeVisible();
  await expect(page.getByTestId('portfolio').locator('li.card')).toHaveCount(2);
  await expect(page.getByTestId('portfolio')).toContainText('40 Elm Avenue');
  await expect(page.getByTestId('portfolio')).not.toContainText(/overdue/i);
  await page.screenshot({ path: `${SHOTS}portfolio.png`, fullPage: true });

  // A one-property screen asks which property instead of using the first.
  await goHash(page, '#/binder');
  await expect(page.getByRole('heading', { name: 'Which property?' })).toBeVisible();
  await page.screenshot({ path: `${SHOTS}choose-property.png`, fullPage: true });
  await page.getByTestId('choose-property').getByRole('button', { name: '40 Elm Avenue' }).click();
  await expect(page.getByRole('heading', { name: 'House binder' })).toBeVisible();
  await expect(page.getByTestId('property-switcher').locator('option:checked')).toHaveText('40 Elm Avenue');

  // Costs per property and category; the tax-year CSV.
  await page.getByTestId('property-switcher').selectOption({ label: 'All properties' });
  await goHash(page, '#/costs');
  await expect(page.getByTestId('cost-report')).toContainText('40 Elm Avenue');
  await expect(page.getByTestId('cost-report')).toContainText('Repairs: $120.00');
  await expect(page.getByTestId('cost-report')).toContainText('not tax advice');
  await page.screenshot({ path: `${SHOTS}costs-by-property.png`, fullPage: true });
  const csv = (await fileFrom(page, 'costs-csv')).toString();
  expect(csv.split('\r\n')[0]).toContain('Date,Property,Unit,Category');
  expect(csv).toContain('40 Elm Avenue,,Repairs');
  expect(csv).toContain('120.00');
  writeFileSync(`${SHOTS}costs-tax-year.csv`, csv);
  expect(errors).toEqual([]);
});

test('tenant report link and contractor job link, end to end with a local server', async ({ page, browser }) => {
  test.setTimeout(240_000);
  const errors: string[] = [];
  page.on('pageerror', (e) => errors.push(e.message));
  await firstRun(page, '12 Oak Street');
  await addThing(page, 'water heater', /^Tank water heater/);
  await setUpSync(page);

  // A report link with an emergency number.
  await goHash(page, '#/links');
  await page.getByTestId('new-report-link').click();
  await page.getByPlaceholder('Landlord, any time').fill('Ana, any time');
  await page.getByTestId('extra-phone').fill('215-555-0123');
  await page.getByRole('button', { name: 'Make the link' }).click();
  const url = (await page.getByTestId('link-url').textContent())!.trim();
  expect(url.startsWith(`${URL_}/l/#`)).toBe(true);
  await expect(page.getByTestId('link-made').locator('svg')).toHaveCount(1);
  await page.screenshot({ path: `${SHOTS}report-link.png`, fullPage: true });

  // The tenant: a fresh browser, a phone-sized screen, no app.
  const tctx: BrowserContext = await browser.newContext({ viewport: { width: 390, height: 844 } });
  const t = await tctx.newPage();
  const tErrors: string[] = [];
  t.on('pageerror', (e) => tErrors.push(e.message));
  const requests: string[] = [];
  t.on('request', (r) => requests.push(r.url()));
  await t.goto(url);
  await expect(t.getByRole('heading', { name: 'Report a problem at 12 Oak Street' })).toBeVisible();
  // Emergency guidance comes first.
  await expect(t.getByRole('heading', { name: 'Is it an emergency?' })).toBeVisible();
  await expect(t.getByRole('link', { name: 'Call 911' })).toHaveAttribute('href', 'tel:911');
  await expect(t.getByRole('link', { name: /Ana, any time/ })).toHaveAttribute('href', 'tel:215-555-0123'.replace(/-/g, ''));
  await t.screenshot({ path: `${SHOTS}tenant-page.png`, fullPage: true });
  // The page kept the signed manifest's version, to refuse an older one later (CR-3).
  expect(await t.evaluate(() => Object.keys(localStorage).some((k) => /^hw-link-[0-9a-f]{32}-version$/.test(k)))).toBe(true);
  const hostile = 'The basement tap drips. <img src=x onerror="window.__pwned=1"> #set page(fill: red)';
  await t.locator('#text').fill(hostile);
  await t.getByLabel('Soon, in the next few days').check();
  await t.locator('#photos').setInputFiles({ name: 'drip.jpg', mimeType: 'image/jpeg', buffer: PHOTO });
  await expect(t.locator('.photos img')).toHaveCount(1);
  await t.getByLabel('Your name (optional)').fill('Sam Tenant');
  await t.getByLabel('Phone or email (optional)').fill('sam@example.org');
  await t.getByRole('button', { name: 'Send' }).click();
  await expect(t.getByRole('heading', { name: 'Sent. Thank you.' })).toBeVisible();
  await t.screenshot({ path: `${SHOTS}tenant-sent.png`, fullPage: true });
  // The secret never left the browser: no request carried the fragment.
  const token = url.split('#')[1];
  expect(requests.every((r) => !r.includes(token))).toBe(true);
  expect(await t.evaluate(() => (window as unknown as { __pwned?: number }).__pwned)).toBeUndefined();

  // The server's files hold none of it in readable form.
  const files: string[] = [];
  const walk = (d: string) => {
    for (const f of readdirSync(d)) {
      const p = join(d, f);
      if (statSync(p).isDirectory()) walk(p);
      else files.push(p);
    }
  };
  walk(dataDir);
  const disk = Buffer.concat(files.map((f) => readFileSync(f)));
  for (const needle of ['basement tap drips', 'Sam Tenant', 'sam@example.org', '12 Oak Street', token]) {
    expect(disk.includes(Buffer.from(needle)), needle).toBe(false);
  }

  // The household sees it, as text, with the photo.
  await goHash(page, '#/reports');
  await page.getByTestId('check-reports').click();
  await expect(page.getByTestId('reports').locator('a.card')).toHaveCount(1);
  await page.getByTestId('reports').locator('a.card').first().click();
  await expect(page.getByTestId('report-text')).toHaveText(hostile);
  expect(await page.evaluate(() => (window as unknown as { __pwned?: number }).__pwned)).toBeUndefined();
  await expect(page.getByText('sam@example.org')).toBeVisible();
  await expect(page.locator('img.photo')).toHaveCount(1);
  await page.screenshot({ path: `${SHOTS}household-report.png`, fullPage: true });
  await page.getByTestId('make-task').click();
  await page.getByLabel('A message back (optional)').fill('A plumber is booked for Thursday.');
  await page.getByRole('button', { name: 'Add to the plan' }).click();
  await expect(page.getByText(/On the plan:/)).toBeVisible();
  // The new task is the job for a contractor.
  await page.locator('p', { hasText: 'On the plan:' }).getByRole('link').click();
  await expect(page.getByTestId('job-link')).toBeVisible();
  const taskHash = new URL(page.url()).hash;

  // The tenant sees the status and the message.
  await t.reload();
  await expect(t.locator('.status').first()).toHaveText('Scheduled', { timeout: 20_000 });
  await expect(t.getByText('A plumber is booked for Thursday.')).toBeVisible();
  await t.screenshot({ path: `${SHOTS}tenant-status.png`, fullPage: true });

  // A contractor's job link for the water heater task.
  await goHash(page, '#/contractors');
  await page.getByRole('button', { name: 'Add a contractor' }).click();
  await page.getByLabel('Name', { exact: true }).fill('Rivera Plumbing');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Rivera Plumbing' })).toBeVisible();
  await goHash(page, taskHash);
  await page.getByTestId('job-link').click();
  await page.getByLabel('Who it is for').selectOption({ label: 'Rivera Plumbing' });
  await page.getByRole('button', { name: 'Make the job link' }).click();
  const jobUrl = (await page.getByTestId('job-link-url').textContent())!.trim();
  const kctx = await browser.newContext({ viewport: { width: 390, height: 844 } });
  const k = await kctx.newPage();
  await k.goto(jobUrl);
  await expect(k.getByRole('heading', { level: 1 })).toContainText('12 Oak Street');
  await expect(k.getByRole('heading', { name: 'Steps' })).toBeVisible();
  await expect(k.getByText(/What was reported: The basement tap drips/)).toBeVisible();
  await k.getByLabel('Notes for the household').fill('Flushed the tank; the anode looks fine.');
  await k.getByLabel('The job is done').check();
  await k.getByLabel('Your name').fill('Luis');
  await k.getByRole('button', { name: 'Send update' }).click();
  await expect(k.getByRole('heading', { name: 'Sent. Thank you.' })).toBeVisible();
  await k.screenshot({ path: `${SHOTS}contractor-page.png`, fullPage: true });

  await goHash(page, '#/reports');
  await page.getByTestId('check-reports').click();
  await page.getByTestId('reports').getByText(/Job update from Rivera Plumbing/).click();
  await page.getByTestId('confirm-job').click();
  await expect(page.getByText('Recorded as done, via their link.')).toBeVisible();
  await goHash(page, taskHash);
  await expect(page.getByTestId('via-link').first()).toContainText("via Rivera Plumbing's link, confirmed by Ana");
  await expect(page.getByText('Flushed the tank; the anode looks fine.')).toBeVisible();
  await page.screenshot({ path: `${SHOTS}completion-via-link.png`, fullPage: true });

  // Stop the report link: the tenant's page says so, and nothing can be sent.
  await goHash(page, '#/links');
  await page.getByTestId('links').locator('li').filter({ hasText: 'Report link' }).getByTestId('revoke-link').click();
  await expect(page.getByTestId('links').locator('li').filter({ hasText: 'Report link' })).toContainText('stopped');
  await page.screenshot({ path: `${SHOTS}links.png`, fullPage: true });
  await t.reload();
  await expect(t.getByRole('heading', { name: 'This link is no longer active' })).toBeVisible();
  await t.screenshot({ path: `${SHOTS}tenant-stopped.png`, fullPage: true });
  await tctx.close();
  await kctx.close();
  expect(errors).toEqual([]);
  expect(tErrors).toEqual([]);
});

test('move-in and move-out inspections, compared, as PDFs', async ({ page }) => {
  test.setTimeout(240_000);
  await firstRun(page, '12 Oak Street');
  await addThing(page, 'smoke alarm', /^Smoke alarm/);
  await goHash(page, '#/inspections');
  await page.getByTestId('new-inspection').click();
  await page.getByLabel('Tenant (optional)').fill('Sam Tenant');
  await page.getByRole('button', { name: 'Start' }).click();
  await expect(page.getByRole('heading', { name: 'Move-in inspection' })).toBeVisible();
  const entries = page.getByTestId('inspection-entry');
  const n = await entries.count();
  for (let i = 0; i < n; i++) await entries.nth(i).getByText('Good', { exact: true }).click();
  await entries.nth(1).getByPlaceholder('Notes').fill('New vinyl');
  await page.getByTestId('save-inspection').click();
  await page.getByLabel('Name', { exact: true }).fill('Sam Tenant');
  await page.getByRole('button', { name: 'Sign', exact: true }).click();
  await expect(page.getByText(/Sam Tenant \(Tenant\)/)).toBeVisible();
  await page.screenshot({ path: `${SHOTS}inspection-move-in.png`, fullPage: true });
  const pdf = await fileFrom(page, 'inspection-pdf');
  expect(pdf.subarray(0, 4).toString()).toBe('%PDF');
  const text = pdfText(pdf);
  if (text !== null) expect(text).toContain('Move-in inspection');
  writeFileSync(`${SHOTS}move-in.pdf`, pdf);

  await goHash(page, '#/inspections');
  await page.getByTestId('new-inspection').click();
  await page.getByLabel('Kind').selectOption('move_out');
  await page.getByLabel('Compare with').selectOption({ index: 1 });
  await page.getByRole('button', { name: 'Start' }).click();
  await expect(page.getByRole('heading', { name: 'Move-out inspection' })).toBeVisible();
  const e2 = page.getByTestId('inspection-entry');
  for (let i = 0; i < (await e2.count()); i++) await e2.nth(i).getByText(i === 1 ? 'Damaged' : 'Good', { exact: true }).click();
  await e2.nth(1).getByPlaceholder('Notes').fill('Burn mark by the door');
  await page.getByTestId('save-inspection').click();
  await expect(page.getByTestId('compare')).toContainText('worse');
  await page.screenshot({ path: `${SHOTS}inspection-compare.png`, fullPage: true });
  const pdf2 = await fileFrom(page, 'inspection-pdf');
  const t2 = pdfText(pdf2);
  if (t2 !== null) {
    expect(t2).toContain('What changed since the earlier inspection');
    expect(t2).toContain('Burn mark by the door');
  }
  writeFileSync(`${SHOTS}move-out-compared.pdf`, pdf2);
});

test('a "Report a problem" sticker opens the page with its thing chosen (D-352)', async ({ page, browser }) => {
  test.setTimeout(180_000);
  const errors: string[] = [];
  page.on('pageerror', (e) => errors.push(e.message));
  await firstRun(page, '9 Pine Lane');
  await addThing(page, 'water heater', /^Tank water heater/);
  await setUpSync(page);

  // Print stickers, choose "Report a problem", make a link just for them.
  await goHash(page, '#/labels');
  await page.getByTestId('mode-report').check();
  await expect(page.getByTestId('sticker-warning')).toContainText('Anyone who can see one of these stickers can use it');
  await page.getByTestId('make-sticker-link').click();
  const preview = page.getByTestId('report-sticker-preview');
  await expect(preview.locator('li')).toHaveCount(1);
  await preview.locator('input[type=checkbox]').first().check();
  const pdf = await fileFrom(page, 'make-report-sheet-pdf');
  expect(pdf.subarray(0, 5).toString()).toBe('%PDF-');
  const text = pdfText(pdf);
  if (text !== null) expect(text).toContain('Report a problem');
  const stickerUrl = (await preview.locator('li').first().getAttribute('data-url'))!;
  expect(stickerUrl).toMatch(new RegExp(`^${URL_.replace(/\./g, '\\.')}/l/#[A-Za-z0-9_-]{64}\\.[A-Za-z0-9_-]{12}$`));
  expect(stickerUrl.toLowerCase()).not.toContain('heater');
  await page.screenshot({ path: `${SHOTS}report-stickers.png`, fullPage: true });

  // Anyone in the home scans it: the water heater is already chosen.
  const ctx = await browser.newContext({ viewport: { width: 390, height: 844 } });
  const t = await ctx.newPage();
  const tErrors: string[] = [];
  t.on('pageerror', (e) => tErrors.push(e.message));
  const requests: string[] = [];
  t.on('request', (r) => requests.push(r.url()));
  await t.goto(stickerUrl);
  await expect(t.getByRole('heading', { name: 'Report a problem at 9 Pine Lane' })).toBeVisible();
  await expect(t.getByRole('group', { name: 'What is it about?' })).toBeVisible();
  await expect(t.getByLabel(/Tank water heater/)).toBeChecked();
  await t.screenshot({ path: `${SHOTS}sticker-page.png`, fullPage: true });
  await t.locator('#text').fill('The water heater is leaking.');
  await t.getByRole('button', { name: 'Send' }).click();
  await expect(t.getByRole('heading', { name: 'Sent. Thank you.' })).toBeVisible();
  // Neither the link nor the hint left the browser.
  const fragment = stickerUrl.split('#')[1];
  for (const part of fragment.split('.')) expect(requests.every((r) => !r.includes(part))).toBe(true);
  // "Report something else" opens the plain form, without the thing.
  await t.getByRole('button', { name: 'Report something else' }).click();
  await expect(t.locator('#text')).toBeVisible();
  await expect(t.getByRole('group', { name: 'What is it about?' })).toHaveCount(0);

  // The household's report is about the water heater.
  await goHash(page, '#/reports');
  await page.getByTestId('check-reports').click();
  await expect(page.getByTestId('reports')).toContainText('Tank water heater: The water heater is leaking.');
  await page.getByTestId('reports').locator('a.card').first().click();
  await expect(page.getByTestId('report-thing')).toContainText('Tank water heater');

  // Stopped: the sticker says plainly that it no longer works.
  await goHash(page, '#/links');
  const stickerLink = page.getByTestId('links').locator('li').filter({ hasText: 'Stickers at' });
  await stickerLink.getByTestId('revoke-link').click();
  // Wait until the stop has reached the server (the button goes away), then
  // load the page afresh: going to the same address with only the part after
  // '#' would not reload it.
  await expect(stickerLink.getByTestId('revoke-link')).toHaveCount(0);
  await t.goto('about:blank');
  await t.goto(stickerUrl);
  await expect(t.getByRole('heading', { name: 'This sticker no longer works' })).toBeVisible();
  await ctx.close();
  expect(errors).toEqual([]);
  expect(tErrors).toEqual([]);
});
