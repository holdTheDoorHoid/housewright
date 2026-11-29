import { test, expect } from '@playwright/test';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';

// Written for the web UI security review (WE-2, WE-3, WE-6); first run in a
// browser on 2026-11-29.

test('WE-2: the web app refuses a sync server on its own address', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Join a household on another device' }).click();
  await page.getByLabel('Server address').fill('HTTP://LOCALHOST:4173/');
  await page.getByLabel('Code').fill('ABCD-EFGH-IJKL-MNOP-QRST-UVWX');
  await page.getByRole('button', { name: 'Join', exact: true }).click();
  await expect(page.getByRole('alert')).toContainText("That address is this app's own website");
});

test('WE-3: inside a frame the app says so and starts no worker', async ({ page, context }) => {
  // The parent is a real page on 127.0.0.1 (another origin and site than
  // localhost:4173). A page made up with route() has no address, so Chrome
  // treats it as public and its Local Network Access check refuses to load
  // localhost in its frame (net::ERR_BLOCKED_BY_LOCAL_NETWORK_ACCESS_CHECKS):
  // that, not the guard, is why the first version of this test saw nothing.
  const parent = createServer((_req, res) => {
    res.setHeader('content-type', 'text/html');
    res.end('<iframe id="f" src="http://localhost:4173/"></iframe>');
  });
  await new Promise<void>((done) => parent.listen(0, '127.0.0.1', done));
  const { port } = parent.address() as AddressInfo;
  // Every request from every frame and worker: the app's worker script and
  // its WebAssembly must never be fetched.
  const fetched: string[] = [];
  context.on('request', (r) => fetched.push(r.url()));
  const workers: string[] = [];
  page.on('worker', (w) => workers.push(w.url()));
  try {
    await page.goto(`http://127.0.0.1:${port}/`);
    const frame = page.frameLocator('#f');
    await expect(frame.getByRole('heading', { name: 'Open Housewright in its own tab' })).toBeVisible();
    await expect(frame.getByRole('link', { name: 'Open Housewright' })).toHaveAttribute('target', '_blank');
    await page.waitForTimeout(1000);
    expect(workers).toEqual([]);
    expect(fetched.filter((u) => /worker|\.wasm/.test(u))).toEqual([]);
    // The same page on its own does start them, so the checks above can fail.
    await page.goto('/');
    await expect(page.getByRole('heading', { name: 'Welcome to Housewright' })).toBeVisible();
    expect(fetched.filter((u) => /worker|\.wasm/.test(u)).length).toBeGreaterThan(0);
  } finally {
    parent.close();
  }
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
  // Without 'unsafe-inline' for styles the bar must still be drawn: 1 of 10
  // is a tenth of its track.
  const ratio = await page
    .locator('.bar > span')
    .evaluate((el) => el.getBoundingClientRect().width / el.parentElement!.getBoundingClientRect().width);
  expect(ratio).toBeCloseTo(0.1, 2);
  expect(violations).toEqual([]);
});
