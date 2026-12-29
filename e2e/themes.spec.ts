import type { Page } from '@playwright/test';
import { expect, test } from './fixture/test';

const shot = (page: Page, name: string) => page.screenshot({ path: `test-results/themes/${name}.png` });

async function openDemo(page: Page) {
  await page.goto('/e2e/fixture/index.e2e.html?scenario=demo&ai=1&ready=1');
  await page.locator('[role=option]').first().waitFor();
}

async function appearance(page: Page) {
  await page.keyboard.press('Meta+,');
  const dialog = page.getByRole('dialog', { name: 'Settings' });
  await dialog.getByRole('button', { name: 'Appearance', exact: true }).click();
  return dialog;
}

const token = (page: Page, name: string) =>
  page.evaluate((n) => getComputedStyle(document.documentElement).getPropertyValue(n).trim(), name);

test('themes: a theme colours the app and the message, stays after a restart, and Sift’s own comes back', async ({
  page,
}) => {
  await openDemo(page);
  const dialog = await appearance(page);
  await dialog.getByRole('button', { name: 'Nord', exact: true }).click();
  expect(await token(page, '--n0')).toBe('#f4f6fa');
  await dialog.getByRole('button', { name: 'Dark', exact: true }).click();
  expect(await token(page, '--n0')).toBe('#2e3440');
  await expect(dialog.getByRole('button', { name: 'Nord', exact: true })).toHaveAttribute(
    'aria-pressed',
    'true',
  );
  await shot(page, 'settings-nord-dark');

  await page.reload();
  await page.locator('[role=option]').first().waitFor();
  expect(await token(page, '--n0')).toBe('#2e3440');

  const again = await appearance(page);
  await again.getByRole('button', { name: 'Sift', exact: true }).click();
  await expect(page.locator('html')).not.toHaveAttribute('style', /--n0/);
});

test('themes: one can be made, renamed, shared and pasted', async ({ page }) => {
  await openDemo(page);
  const dialog = await appearance(page);
  await dialog.getByRole('button', { name: 'Make your own' }).click();
  await dialog.getByLabel('Background, light').fill('#f0fff0');
  await expect.poll(() => token(page, '--n0')).toBe('#f0fff0');
  await dialog.getByLabel('Name of the theme').fill('Mint');
  await dialog.getByLabel('Name of the theme').press('Enter');
  await expect(dialog.getByRole('button', { name: 'Mint', exact: true })).toHaveAttribute(
    'aria-pressed',
    'true',
  );
  await shot(page, 'settings-own');

  await dialog.getByLabel('Theme to add').fill('not a theme');
  await dialog.getByRole('button', { name: 'Add', exact: true }).click();
  await expect(dialog.getByRole('alert')).toContainText('four colors');
  await dialog.getByLabel('Theme to add').fill('Night owl dark #011627 #d6deeb #01111d #82aaff');
  await dialog.getByRole('button', { name: 'Add', exact: true }).click();
  await expect(dialog.getByRole('button', { name: 'Night owl', exact: true })).toHaveAttribute(
    'aria-pressed',
    'true',
  );

  await dialog.getByRole('button', { name: 'Delete' }).click();
  await expect(dialog.getByRole('button', { name: 'Night owl', exact: true })).toHaveCount(0);
  await expect(dialog.getByRole('button', { name: 'Sift', exact: true })).toHaveAttribute(
    'aria-pressed',
    'true',
  );
});

test('themes: a font of the user’s own is taken when it is installed, and only then', async ({ page }) => {
  await openDemo(page);
  const dialog = await appearance(page);
  await dialog.getByRole('button', { name: 'Other…' }).click();
  const field = dialog.getByLabel('Name of the font');
  await expect(field).toBeFocused();
  await field.fill('Nobody Has This');
  await page.keyboard.press('Enter');
  await expect(dialog.getByRole('alert')).toHaveText('“Nobody Has This” isn’t installed here.');
  expect(await token(page, '--font-ui')).not.toContain('Nobody');
  await shot(page, 'font-missing');
  await field.fill("x'; color: red");
  await page.keyboard.press('Enter');
  await expect(dialog.getByRole('alert')).toContainText('only letters');

  // Every system has another set. One of these is on each of them.
  let own = '';
  for (const name of ['Georgia', 'DejaVu Serif', 'Liberation Serif', 'Noto Serif']) {
    await field.fill(name);
    await page.keyboard.press('Enter');
    if ((await token(page, '--font-ui')).includes(name)) {
      own = name;
      break;
    }
  }
  expect(own).not.toBe('');
  await expect(dialog.getByRole('alert')).toHaveCount(0);
  await shot(page, 'font-own');
  await page.reload();
  await page.locator('[role=option]').first().waitFor();
  expect(await token(page, '--font-ui')).toContain(own);
  const again = await appearance(page);
  await expect(again.getByLabel('Name of the font')).toHaveValue(own);
  await again.getByRole('button', { name: 'System', exact: true }).last().click();
  await expect(again.getByLabel('Name of the font')).toHaveCount(0);
  expect(await token(page, '--font-ui')).not.toContain(own);
});
