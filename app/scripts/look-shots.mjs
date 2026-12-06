// Screenshots of the app's look (D-371) for review: the web build, a fresh
// household made with the sample answers (ZIP 19103), then each main screen
// in light and dark at a 390×844 phone viewport, and Today and House at the
// largest text with Stronger contrast.
//
//   npx vite build --mode web && node scripts/look-shots.mjs [out-dir]
//
// Uses Playwright's Chromium (PW_CHANNEL, as the end-to-end tests do) and
// starts `vite preview --mode web --port 4173` itself.
import { chromium } from '@playwright/test';
import { spawn } from 'node:child_process';
import { mkdirSync } from 'node:fs';
import { resolve } from 'node:path';

const out = resolve(process.argv[2] ?? 'look-shots');
mkdirSync(out, { recursive: true });
const base = 'http://localhost:4173';

const server = spawn('npx', ['vite', 'preview', '--mode', 'web', '--port', '4173', '--strictPort'], {
  stdio: 'ignore',
  detached: true,
});
const stop = () => {
  try {
    process.kill(-server.pid);
  } catch {
    /* already gone */
  }
};
process.on('exit', stop);

async function waitForServer() {
  for (let i = 0; i < 100; i++) {
    try {
      if ((await fetch(base)).ok) return;
    } catch {
      /* not yet */
    }
    await new Promise((r) => setTimeout(r, 200));
  }
  throw new Error('vite preview did not start');
}

async function firstRun(page) {
  await page.goto(base + '/');
  await page.getByLabel('Your name').fill('Alex');
  await page.getByRole('button', { name: 'Next: the home questions', exact: true }).click();
  await page.getByRole('button', { name: 'A house', exact: true }).click();
  await page.getByRole('group', { name: 'How many smoke alarms?' }).getByRole('button', { name: '2 or 3', exact: true }).click();
  await page.getByRole('button', { name: 'Battery', exact: true }).click();
  await page.getByRole('group', { name: 'How many carbon monoxide (CO) alarms?' }).getByRole('button', { name: 'One', exact: true }).click();
  await page.getByRole('button', { name: 'Next', exact: true }).click();
  await page.getByRole('button', { name: /Gas furnace/ }).click();
  await page.getByRole('button', { name: 'Next', exact: true }).click();
  await page.getByRole('button', { name: 'A gas tank', exact: true }).click();
  await page.getByRole('textbox', { name: 'ZIP code' }).fill('19103');
  await page.getByRole('textbox', { name: 'ZIP code' }).blur();
  await page.getByTestId('climate').waitFor();
  await page.getByRole('button', { name: 'Next', exact: true }).click();
  await page.getByRole('button', { name: 'Not sure', exact: true }).click();
  await page.getByRole('button', { name: 'Basement', exact: true }).click();
  await page.getByRole('button', { name: 'Sump pump', exact: true }).click();
  await page.getByRole('button', { name: 'Washing machine', exact: true }).click();
  await page.getByRole('button', { name: 'Next', exact: true }).click();
  await page.getByRole('button', { name: 'Not sure', exact: true }).click();
  await page.getByRole('button', { name: 'Not sure', exact: true }).click();
  await page.getByRole('button', { name: 'More adults', exact: true }).click();
  await page.getByRole('button', { name: 'Show my plan', exact: true }).click();
  await page.getByRole('heading', { name: 'Your starting plan' }).waitFor({ timeout: 30_000 });
  // Switch on the suggested tasks of a few things, so Today and Plan have
  // cards from several sections.
  await page.goto(base + '/#/suggested');
  await page.getByRole('heading', { name: 'Everything we suggested' }).waitFor();
  for (let i = 0; i < 4; i++) {
    const b = page.getByRole('button', { name: /^Switch on:/ }).first();
    if (!(await b.count())) break;
    await b.click();
    await page.waitForTimeout(300);
  }
}

async function go(page, hash, ready) {
  await page.evaluate((h) => (location.hash = h), hash);
  await ready(page);
  // Fonts loaded, nothing still drawing.
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(250);
  await page.evaluate(() => window.scrollTo(0, 0));
}

const heading = (name) => (page) => page.getByRole('heading', { name, exact: true }).first().waitFor();
const screens = [
  ['today', '#/', (p) => p.getByTestId('task-row').first().waitFor({ timeout: 30_000 })],
  ['house', '#/things', (p) => p.locator('a[href^="#/thing/"]').first().waitFor({ timeout: 30_000 })],
  ['thing', null, null], // the first thing on House, filled in below
  ['plan', '#/tasks', (p) => p.getByTestId('plan-on').waitFor({ timeout: 30_000 })],
  ['more', '#/more', (p) => p.getByRole('link', { name: /House binder/ }).waitFor()],
  ['settings', '#/settings', (p) => p.getByRole('heading').first().waitFor()],
  ['get-to-know', '#/deep', (p) => p.getByText(/answered/).first().waitFor({ timeout: 30_000 })],
];

// How many task cards are wholly on screen above the tab bar, on Today.
async function jobsInView(page) {
  await go(page, '#/', screens[0][2]);
  return page.evaluate(() => {
    const nav = document.querySelector('nav[aria-label="Main"]').getBoundingClientRect().top;
    return [...document.querySelectorAll('[data-testid="task-row"]')].filter((e) => e.getBoundingClientRect().bottom <= nav).length;
  });
}

async function display(page, d) {
  await page.evaluate((v) => localStorage.setItem('hw-display', JSON.stringify(v)), d);
  await page.reload();
  await page.getByRole('navigation', { name: 'Main' }).waitFor({ timeout: 30_000 });
}

await waitForServer();
const browser = await chromium.launch({ channel: process.env.PW_CHANNEL ?? 'chromium' });
try {
  const context = await browser.newContext({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 2 });
  const page = await context.newPage();
  page.on('pageerror', (e) => console.error('page error:', e.message));
  await firstRun(page);
  await go(page, '#/things', heading('House'));
  const thingHash = await page.locator('a[href^="#/thing/"]').first().getAttribute('href');
  screens[2] = ['thing', thingHash, (p) => p.getByTestId('sticker-code').waitFor()];

  for (const scheme of ['light', 'dark']) {
    await page.emulateMedia({ colorScheme: scheme });
    for (const [name, hash, ready] of screens) {
      await go(page, hash, ready);
      await page.screenshot({ path: `${out}/${name}-${scheme}.png` });
      console.log(`${name}-${scheme}.png`);
    }
  }
  await page.emulateMedia({ colorScheme: 'light' });
  console.log(`jobs fully above the tabs at Standard: ${await jobsInView(page)}`);
  await display(page, { text: 'largest', contrast: true, dates: 'dates' });
  for (const scheme of ['light', 'dark']) {
    await page.emulateMedia({ colorScheme: scheme });
    const which = scheme === 'light' ? screens.filter(([n]) => ['today', 'house', 'settings', 'get-to-know'].includes(n)) : screens.slice(0, 2);
    for (const [name, hash, ready] of which) {
      await go(page, hash, ready);
      await page.screenshot({ path: `${out}/${name}-largest-contrast-${scheme}.png` });
      console.log(`${name}-largest-contrast-${scheme}.png`);
    }
  }
  await page.emulateMedia({ colorScheme: 'light' });
  console.log(`jobs fully above the tabs at Largest: ${await jobsInView(page)}`);
  // Sideways scrolling check at the narrowest phone, largest text.
  await page.setViewportSize({ width: 320, height: 700 });
  for (const [name, hash, ready] of screens) {
    await go(page, hash, ready);
    const wide = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
    console.log(`320px largest ${name}: ${wide > 0 ? `SCROLLS SIDEWAYS by ${wide}px` : 'fits'}`);
    if (wide > 0) {
      // Name the widest leaves, so the cause is easy to find.
      const culprits = await page.evaluate(() => {
        const w = document.documentElement.clientWidth;
        return [...document.querySelectorAll('body *')]
          .filter((e) => e.getBoundingClientRect().right > w + 0.5)
          .reverse()
          .slice(0, 5)
          .map((e) => `${e.tagName.toLowerCase()}.${[...e.classList].join('.')} "${(e.textContent ?? '').trim().slice(0, 40)}"`);
      });
      for (const c of culprits) console.log(`   ${c}`);
    }
  }
  await display(page, { text: 'standard', contrast: false, dates: 'dates' });
} finally {
  await browser.close();
  stop();
}
