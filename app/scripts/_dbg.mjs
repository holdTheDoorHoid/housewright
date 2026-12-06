import { chromium } from '@playwright/test';
const browser = await chromium.launch({ channel: 'chromium' });
const ctx = await browser.newContext({ viewport: { width: 320, height: 700 } });
const page = await ctx.newPage();
await page.goto('http://localhost:4173/');
await page.evaluate(() => localStorage.setItem('hw-display', JSON.stringify({ text: 'largest', contrast: true, dates: 'dates' })));
await page.reload();
await page.getByLabel('Your name').fill('Alex');
await page.getByRole('button', { name: 'Next: the home questions', exact: true }).click();
await page.getByText('Question 1 of 10').waitFor();
await page.evaluate(() => (location.hash = '#/settings'));
await page.waitForTimeout(1500);
console.log(await page.evaluate(() => {
  const w = document.documentElement.clientWidth;
  const out = [`scrollWidth ${document.documentElement.scrollWidth} client ${w}`];
  for (const e of document.querySelectorAll('*')) {
    const r = e.getBoundingClientRect();
    if (r.right > w + 0.5 || e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).overflowX === 'visible' && e.clientWidth > 0)
      out.push(`${e.tagName} ${e.className} right=${Math.round(r.right)} sw=${e.scrollWidth} cw=${e.clientWidth} "${(e.textContent||'').trim().slice(0,40)}"`);
  }
  return out.slice(0, 20).join('\n');
}));
await browser.close();
