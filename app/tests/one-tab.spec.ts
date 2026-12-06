import { test, expect } from '@playwright/test';

// Only one tab may use the browser's database at a time (worker.ts). A
// reload must not trip that rule: the page being replaced can hold the lock
// for a moment, and the reloaded page waits for it. A second tab that is
// really open still gets "Already open elsewhere", and "Try again" works once
// the first tab has closed.

test('reloading never says "Already open elsewhere"; a second tab does', async ({ context }) => {
  const first = await context.newPage();
  await first.goto('/');
  await expect(first.getByLabel('Your name')).toBeVisible({ timeout: 30_000 });

  for (let i = 0; i < 3; i++) {
    await first.reload();
    await expect(first.getByLabel('Your name')).toBeVisible({ timeout: 30_000 });
    await expect(first.getByRole('heading', { name: 'Already open elsewhere' })).toHaveCount(0);
  }

  const second = await context.newPage();
  await second.goto('/');
  await expect(second.getByRole('heading', { name: 'Already open elsewhere' })).toBeVisible({ timeout: 15_000 });

  await first.close();
  await second.getByRole('button', { name: 'Try again' }).click();
  await expect(second.getByLabel('Your name')).toBeVisible({ timeout: 30_000 });
});
