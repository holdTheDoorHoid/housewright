import { test, expect, type Page } from '@playwright/test';
import { mkdirSync } from 'node:fs';

// Tools and supplies on the real web build (D-166 to D-178): the owner's
// example (WD-40 Specialist Silicone on the garage shelf is the window
// task's silicone lubricant), out means "need to buy" and a line on the
// shopping list under the hardware store, a furnace filter's size from the
// thing, ticking it bought, "next hardware-store trip" coming back after
// the purchase, and "used up" after Done counting the filter down.

const EVIDENCE = new URL('../../docs/supplies-evidence/', import.meta.url).pathname;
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

/** Add a thing of a kind; returns on the "added" card. */
async function addKind(page: Page, search: string, button: RegExp, fields: Record<string, string> = {}) {
  await goHash(page, '#/add');
  await page.getByRole('textbox', { name: 'What is it?' }).fill(search);
  await page.getByRole('button', { name: button }).click();
  await page.getByText('More details (optional)').click();
  for (const [label, value] of Object.entries(fields)) await page.getByLabel(label).fill(value);
  await page.getByRole('button', { name: 'Add', exact: true }).click();
  await expect(page.getByTestId('added')).toBeVisible();
}

/** "Switch on the top N", then wait until the thing's page is open. */
async function switchOnTop(page: Page) {
  await page.getByRole('button', { name: /^Switch on the top/ }).click();
  await expect(page.getByText(/^Switched on \d+ tasks?\./)).toBeVisible();
  await expect(page).toHaveURL(/#\/thing\//);
}

function line(page: Page, text: string) {
  return page.getByTestId('shopping-line').filter({ hasText: text });
}

test('tools and supplies: what you will need, the shopping list, the store trip and used up', async ({ page }) => {
  test.setTimeout(180_000);
  const errors: string[] = [];
  page.on('pageerror', (e) => errors.push(e.message));
  await firstRun(page);

  // 1. Record a product the household owns; the kind is suggested from its name.
  await goHash(page, '#/supplies');
  await expect(page.getByRole('heading', { name: 'Tools and supplies' })).toBeVisible();
  const form = page.getByTestId('supply-form');
  await form.getByLabel('What is it?').fill('WD-40 Specialist Silicone');
  await form.getByRole('button', { name: 'Silicone lubricant', exact: true }).click();
  await expect(form.getByTestId('chosen-kinds')).toContainText('Silicone lubricant');
  await form.getByLabel('Where it is kept').fill('garage shelf');
  await page.screenshot({ path: `${EVIDENCE}add-supply.png`, fullPage: true });
  await form.getByRole('button', { name: 'Add', exact: true }).click();
  const wd40 = page.getByTestId('supply').filter({ hasText: 'WD-40 Specialist Silicone' });
  await expect(wd40).toContainText('Silicone lubricant · garage shelf');

  // 2. The window task: "you have it — garage shelf".
  await addKind(page, 'windows', /^Windows and doors/);
  await page.getByRole('button', { name: 'Not now' }).click();
  await expect(page).toHaveURL(/#\/thing\//);
  await page.getByRole('link', { name: 'Clean and lubricate window and door tracks' }).click();
  const needs = page.getByTestId('needs');
  await expect(needs.getByRole('heading', { name: 'What you’ll need' })).toBeVisible();
  const silicone = needs.getByTestId('need').filter({ hasText: 'Silicone lubricant' });
  await expect(silicone).toContainText('You have it — garage shelf (WD-40 Specialist Silicone)');
  await expect(needs.getByTestId('need').filter({ hasText: 'Rags or old towels' })).toContainText('Check you have one');
  await page.screenshot({ path: `${EVIDENCE}task-you-have-it.png`, fullPage: true });
  await page.getByRole('button', { name: 'Switch on' }).click();
  const taskUrl = page.url();

  // 3. Out: the task says "need to buy", and the shopping list has it
  // under the hardware store (the task is due in spring, so look ahead).
  await goHash(page, '#/supplies');
  await wd40.getByRole('button', { name: 'Out', exact: true }).click();
  await expect(wd40.getByRole('button', { name: 'Out', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await page.getByLabel('The shopping list covers tasks due in the next').fill('120');
  await page.getByRole('button', { name: 'Save', exact: true }).last().click();
  await expect(page.getByText('The shopping list looks 120 days ahead.')).toBeVisible();
  await page.goto(taskUrl);
  await expect(page.getByTestId('needs').getByTestId('need').filter({ hasText: 'Silicone lubricant' })).toContainText(
    'Need to buy — you’re out',
  );
  await page.screenshot({ path: `${EVIDENCE}task-need-to-buy.png`, fullPage: true });
  await goHash(page, '#/shopping');
  const hardware = page.getByTestId('store').filter({ has: page.getByRole('heading', { name: 'Hardware store' }) });
  await expect(hardware.getByTestId('shopping-line').filter({ hasText: 'Silicone lubricant' })).toContainText('you’re out');

  // 4. A furnace filter of a known size: the exact line.
  await addKind(page, 'filter', /^Furnace \/ HVAC air filter/, { 'Filter size (e.g. 16x25x1)': '16x25x1' });
  await switchOnTop(page);
  await goHash(page, '#/shopping');
  await expect(hardware.getByTestId('shopping-line').filter({ hasText: 'Furnace filter 16x25x1' })).toBeVisible();
  await expect(line(page, 'Furnace filter 16x25x1')).toContainText('For Check and replace the furnace filter');
  await page.screenshot({ path: `${EVIDENCE}shopping-list.png`, fullPage: true });

  // 5. "Next hardware-store trip": the filter task waits ...
  await goHash(page, '#/');
  await page.getByRole('link', { name: /Check and replace the furnace filter/ }).first().click();
  await page.getByRole('button', { name: 'Reschedule' }).click();
  await page.getByRole('button', { name: /Next hardware-store trip/ }).click();
  await expect(page.getByTestId('waiting-for-store')).toBeVisible();
  await goHash(page, '#/');
  await expect(page.getByRole('link', { name: /Check and replace the furnace filter/ })).toHaveCount(0);
  // ... until it is ticked bought at the store, which records it.
  await goHash(page, '#/shopping');
  await expect(page.getByRole('heading', { name: 'Waiting for this trip' })).toBeVisible();
  await page.getByRole('button', { name: 'Bought Furnace filter 16x25x1' }).click();
  await expect(page.getByText(/Bought: Furnace filter 16x25x1\. Check and replace the furnace filter is back/)).toBeVisible();
  const ask = page.getByTestId('ask-place');
  await ask.getByLabel(/Where will you keep/).fill('basement shelf');
  await ask.getByRole('button', { name: 'Save' }).click();
  await expect(line(page, 'Furnace filter 16x25x1')).toHaveCount(0);
  await page.screenshot({ path: `${EVIDENCE}shopping-after-bought.png`, fullPage: true });
  await goHash(page, '#/supplies');
  const filters = page.getByTestId('supply').filter({ hasText: 'Furnace filter 16x25x1' });
  await expect(filters.getByTestId('count')).toHaveText('1 left');
  await expect(filters).toContainText('basement shelf');

  // 6. The task is back on Today; Done offers "used up", which counts down.
  await goHash(page, '#/');
  const row = page.getByRole('link', { name: /Check and replace the furnace filter/ }).first();
  await expect(row).toBeVisible();
  await row.click();
  await expect(
    page.getByTestId('needs').getByTestId('need').filter({ hasText: 'Furnace filter 16x25x1' }),
  ).toContainText('This uses your last one — basement shelf');
  await page.getByRole('button', { name: 'Done', exact: true }).click();
  await page.getByRole('button', { name: 'Used up: 1 × Furnace filter 16x25x1' }).click();
  await expect(page.getByText('Counted: 1 fewer Furnace filter 16x25x1.')).toBeVisible();
  await goHash(page, '#/supplies');
  await expect(filters.getByTestId('count')).toHaveText('0 left');
  await expect(filters.getByRole('button', { name: 'Out', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await page.screenshot({ path: `${EVIDENCE}supplies-after-used-up.png`, fullPage: true });

  expect(errors).toEqual([]);
});

test('the shopping list fits a phone screen', async ({ page }) => {
  test.setTimeout(120_000);
  await page.setViewportSize({ width: 390, height: 844 });
  await firstRun(page);
  await addKind(page, 'filter', /^Furnace \/ HVAC air filter/, { 'Filter size (e.g. 16x25x1)': '20x25x1' });
  await switchOnTop(page);
  await addKind(page, 'smoke', /^Smoke alarm/, {});
  await switchOnTop(page);
  await goHash(page, '#/shopping');
  await expect(line(page, 'Furnace filter 20x25x1')).toBeVisible();
  const width = await page.evaluate(() => document.documentElement.scrollWidth);
  expect(width).toBeLessThanOrEqual(390);
  await page.screenshot({ path: `${EVIDENCE}shopping-phone.png`, fullPage: true });
});
