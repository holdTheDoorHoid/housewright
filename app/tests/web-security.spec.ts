import { test, expect } from '@playwright/test';

// Written for the web UI security review (WE-2, WE-3). NOT RUN locally: needs
// the WebAssembly build; CI runs it.

test('WE-2: the web app refuses a sync server on its own address', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Join a household on another device' }).click();
  await page.getByLabel('Server address').fill('HTTP://LOCALHOST:4173/');
  await page.getByLabel('Code').fill('ABCD-EFGH-IJKL-MNOP-QRST-UVWX');
  await page.getByRole('button', { name: 'Join', exact: true }).click();
  await expect(page.getByRole('alert')).toContainText("That address is this app's own website");
});

test('WE-3: inside a frame the app says so and starts no worker', async ({ page, context }) => {
  const workers: string[] = [];
  context.on('worker', (w) => workers.push(w.url()));
  await context.route('http://parent.test/', (route) =>
    route.fulfill({ contentType: 'text/html', body: '<iframe id="f" src="http://localhost:4173/"></iframe>' }),
  );
  await page.goto('http://parent.test/');
  const frame = page.frameLocator('#f');
  await expect(frame.getByRole('heading', { name: 'Open Housewright in its own tab' })).toBeVisible();
  await page.waitForTimeout(1000);
  expect(workers).toEqual([]);
});

// WE-1 (attachment of type text/html is only downloaded, never opened as a
// page): needs a synced record with that type, which only the Rust side can
// seed today. Covered by the unit tests in src/lib/files.test.ts.

test('WE-6: the first screens raise no Content Security Policy violation', async ({ page }) => {
  const violations: string[] = [];
  page.on('console', (m) => {
    if (/content security policy/i.test(m.text())) violations.push(m.text());
  });
  await page.goto('/');
  await expect(page.getByRole('heading', { name: 'Welcome to Housewright' })).toBeVisible();
  await page.getByLabel('Your name').fill('Alex');
  await page.getByRole('button', { name: 'Next: the home questions', exact: true }).click();
  await expect(page.getByText('Question 1 of 10')).toBeVisible(); // the progress bar sets a style
  expect(violations).toEqual([]);
});
