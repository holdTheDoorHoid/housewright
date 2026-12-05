import { test, expect, type Page } from '@playwright/test';

// "Get to know your home" (D-369) on the real web build: after first run,
// open it from More, answer an emergency question and a quirk, stop with
// "Done for now", reload, and find both answers and the progress kept.

async function firstRun(page: Page) {
  await page.goto('/');
  await page.getByLabel('Your name').fill('Alex');
  await page.getByRole('button', { name: 'Next: the home questions', exact: true }).click();
  for (let n = 1; n <= 10; n++) {
    await expect(page.getByText(`Question ${n} of 10`)).toBeVisible();
    await page.getByRole('button', { name: 'Not sure', exact: true }).click();
  }
  await expect(page.getByRole('heading', { name: 'Your starting plan' })).toBeVisible({ timeout: 30_000 });
}

async function openDeep(page: Page) {
  // After a reload the app is still starting: wait for its tab bar before
  // changing the route, or the start-up can land on a different screen.
  await expect(page.getByRole('link', { name: 'More', exact: true })).toBeVisible({ timeout: 30_000 });
  await page.evaluate(() => (location.hash = '#/more'));
  await page.getByRole('link', { name: /Get to know your home/ }).click();
  await expect(page.getByRole('heading', { name: 'Get to know your home', level: 1 })).toBeVisible();
}

test('Get to know your home: answers are saved as you go and progress is kept', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (e) => errors.push(e.message));
  await firstRun(page);
  await openDeep(page);
  await expect(page.getByTestId('deep-total')).toContainText('0 of');

  // An emergency question.
  await page.getByTestId('deep-section-emergency').click();
  await expect(page.getByRole('heading', { name: 'Where is your water main shutoff?' })).toBeVisible();
  await page.getByRole('textbox', { name: 'Water main shutoff' }).fill('Basement, front wall');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.getByTestId('deep-saved')).toContainText('Saved');
  await page.getByRole('button', { name: 'Done for now' }).click();
  await expect(page.getByTestId('deep-section-emergency')).toContainText('1 of');

  // A quirk.
  await page.getByTestId('deep-section-quirks').click();
  await expect(page.getByRole('heading', { name: /door or window that sticks/ })).toBeVisible();
  await page.getByRole('textbox', { name: 'Your answer' }).fill('The back door sticks in damp weather: lift the handle');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.getByTestId('deep-saved')).toContainText('Saved');
  await expect(page.getByText('The back door sticks in damp weather: lift the handle')).toBeVisible();
  await page.getByRole('button', { name: 'Done for now' }).click();

  // Reopen after a reload: progress and answers are still there.
  await page.reload();
  await openDeep(page);
  await expect(page.getByTestId('deep-total')).toContainText('2 of');
  await expect(page.getByTestId('deep-section-emergency')).toContainText('1 of');
  await expect(page.getByTestId('deep-section-quirks')).toContainText('1 of');
  // It opens on the next unanswered question; Back shows the saved answer.
  await page.getByTestId('deep-section-emergency').click();
  await expect(page.getByRole('heading', { level: 1 })).not.toHaveText('Where is your water main shutoff?');
  await page.getByRole('button', { name: 'Back' }).click();
  await expect(page.getByTestId('deep-current')).toContainText('Basement, front wall');
  expect(errors).toEqual([]);
});
