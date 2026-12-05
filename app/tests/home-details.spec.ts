import { test, expect, type Page } from '@playwright/test';

// Home details (D-368) on the real web build: after first run, change the ZIP
// code (and see the frost dates follow it), clear it, rename yourself and the
// household, change the time zone and one answer about the house, then reload
// and find every change still there.

async function firstRun(page: Page) {
  await page.goto('/');
  await page.getByLabel('Your name').fill('Alex');
  await page.getByRole('button', { name: 'Next: the home questions', exact: true }).click();
  for (let n = 1; n <= 10; n++) {
    await expect(page.getByText(`Question ${n} of 10`)).toBeVisible();
    if (n === 5) {
      await page.getByRole('textbox', { name: 'ZIP code' }).fill('19103');
      await page.getByRole('textbox', { name: 'ZIP code' }).blur();
      await expect(page.getByTestId('climate')).toContainText('Average first frost');
      await page.getByRole('button', { name: 'Next', exact: true }).click();
    } else {
      await page.getByRole('button', { name: 'Not sure', exact: true }).click();
    }
  }
  await expect(page.getByRole('heading', { name: 'Your starting plan' })).toBeVisible({ timeout: 30_000 });
}

async function openHomeDetails(page: Page) {
  await page.evaluate(() => (location.hash = '#/more'));
  await page.getByRole('link', { name: /Home details/ }).click();
  await expect(page.getByRole('heading', { name: 'Home details', level: 1 })).toBeVisible();
}

test('Home details: change ZIP, names, time zone and an answer; they persist', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (e) => errors.push(e.message));
  await firstRun(page);
  await openHomeDetails(page);

  // The ZIP code from first run, with its frost dates.
  const zipRow = page.getByTestId('hd-row-zip');
  await expect(page.getByTestId('hd-value-zip')).toHaveText('19103');
  await expect(page.getByTestId('frost-line')).toContainText('Seasonal jobs follow 19103');

  // A wrong shape is refused before anything is saved.
  await zipRow.getByRole('button', { name: 'Change' }).click();
  await zipRow.getByRole('textbox', { name: 'ZIP code' }).fill('1910');
  await zipRow.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(zipRow.getByRole('alert')).toContainText('five digits');

  // A new ZIP code: the frost dates follow it.
  await zipRow.getByRole('textbox', { name: 'ZIP code' }).fill('85004');
  await zipRow.getByRole('textbox', { name: 'ZIP code' }).blur();
  await zipRow.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.getByTestId('hd-saved')).toContainText('85004');
  await expect(page.getByTestId('hd-value-zip')).toHaveText('85004');

  // Clearing it goes back to general dates.
  await zipRow.getByRole('button', { name: 'Change' }).click();
  await zipRow.getByRole('button', { name: 'Clear the ZIP code' }).click();
  await expect(page.getByTestId('hd-saved')).toContainText('ZIP code cleared');
  await expect(page.getByTestId('hd-value-zip')).toHaveText('Not answered');

  // And back to a ZIP code, so the reload below checks one.
  await zipRow.getByRole('button', { name: 'Change' }).click();
  await zipRow.getByRole('textbox', { name: 'ZIP code' }).fill('85004');
  await zipRow.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.getByTestId('hd-value-zip')).toHaveText('85004');

  // Your name.
  await page.getByRole('button', { name: 'Change', exact: true }).nth(2).click();
  await page.getByLabel('Your name').fill('Alex Rivera');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.getByTestId('hd-value-me')).toHaveText('Alex Rivera');

  // Household name.
  await page.getByRole('button', { name: 'Change', exact: true }).nth(3).click();
  await page.getByLabel('Household name').fill('The Riveras');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.getByTestId('hd-value-household')).toHaveText('The Riveras');

  // Time zone.
  await page.getByRole('button', { name: 'Change', exact: true }).nth(4).click();
  await page.getByLabel('Time zone').selectOption('America/Phoenix');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.getByTestId('hd-saved')).toContainText('follow this time zone');
  await expect(page.getByTestId('hd-value-tz')).toHaveText('America / Phoenix');

  // One answer about the house: it was skipped, now it is a house.
  const homeType = page.getByTestId('hd-row-q-home_type');
  await expect(homeType).toContainText('Not answered');
  await homeType.getByRole('button', { name: 'Change' }).click();
  await homeType.getByRole('button', { name: 'A house', exact: true }).click();
  await homeType.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(homeType.getByTestId('hd-saved')).toContainText('Saved.');
  await expect(homeType).not.toContainText('Not answered');

  // Everything survives a reload.
  await page.reload();
  await expect(page.getByRole('heading', { name: 'Home details', level: 1 })).toBeVisible();
  await expect(page.getByTestId('hd-value-zip')).toHaveText('85004');
  await expect(page.getByTestId('frost-line')).toContainText('85004');
  await expect(page.getByTestId('hd-value-me')).toHaveText('Alex Rivera');
  await expect(page.getByTestId('hd-value-household')).toHaveText('The Riveras');
  await expect(page.getByTestId('hd-value-tz')).toHaveText('America / Phoenix');
  await expect(page.getByTestId('hd-row-q-home_type')).not.toContainText('Not answered');

  expect(errors).toEqual([]);
});
