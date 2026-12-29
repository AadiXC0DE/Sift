import type { Page } from '@playwright/test';
import { expect, test } from './fixture/test';
import { E2E_ENTRY } from './fixture/entry';
import { settingEntries } from '../src/features/settings/settingsList';
import { pressList } from './fixture/helpers';

async function openSettings(page: Page) {
  await page.keyboard.press('Meta+,');
  const dialog = page.getByRole('dialog', { name: 'Settings' });
  await expect(dialog).toBeVisible();
  return dialog;
}

test('settings: one is found by another word and shown on its page', async ({ page, app }) => {
  await app.gotoApp();
  const dialog = await openSettings(page);
  await expect(dialog.getByLabel('Find a setting')).toBeFocused();
  await page.keyboard.type('zoom');
  await page.keyboard.press('Enter');
  await expect(dialog.getByRole('heading', { name: 'Appearance' })).toBeVisible();
  const row = dialog.locator('[data-found]');
  await expect(row).toContainText('Size of everything');
  await expect(row).toBeInViewport();
  await expect(row).toHaveCount(0);

  await dialog.getByLabel('Find a setting').fill('nothing like it');
  await expect(dialog.getByText('No setting matches')).toBeVisible();
  // Escape is about the search first.
  await page.keyboard.press('Escape');
  await expect(dialog.getByRole('button', { name: 'General', exact: true })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(dialog).toBeHidden();
});

// These name something that is there only with an account of the right kind.
const PAGE_ONLY = ['Connect an AI', 'Signatures'];

test('settings: everything the search knows is on its page', async ({ page }) => {
  await page.goto(`${E2E_ENTRY}?scenario=demo&ready=1`);
  await page.locator('[data-testid^="row-"]').first().waitFor();
  const dialog = await openSettings(page);
  const missing: string[] = [];
  for (const entry of settingEntries.filter((e) => !PAGE_ONLY.includes(e.name))) {
    await dialog.getByLabel('Find a setting').fill(entry.name);
    await dialog
      .getByRole('group', { name: 'Settings found' })
      .getByRole('button', { name: `${entry.name} ${entry.tab}` })
      .first()
      .click();
    const shown = dialog.locator(
      '[data-found]',
      entry.at === 'Colors' ? {} : { hasText: entry.at ?? entry.name },
    );
    if (
      !(await shown.waitFor({ timeout: 1500 }).then(
        () => true,
        () => false,
      ))
    )
      missing.push(entry.name);
  }
  expect(missing).toEqual([]);
});

test('keys: another app’s keys are shown first, then used, then undone', async ({ page, app }) => {
  await app.gotoApp();
  const dialog = await openSettings(page);
  await dialog.getByRole('button', { name: 'Shortcuts', exact: true }).click();
  const compose = dialog.getByRole('button', { name: 'Change shortcut for Compose' });
  await dialog.getByRole('button', { name: 'Outlook', exact: true }).click();
  await expect(dialog.getByRole('region', { name: 'What Outlook keys change' })).toContainText('Compose');
  await expect(compose.first()).toHaveText(/^c /);
  await dialog.getByRole('button', { name: 'Use Outlook keys' }).click();
  await expect(compose.first()).toHaveText(/^n /);
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(compose.first()).toHaveText(/^c /);
});

test('palette: what was run last comes first', async ({ page, app }) => {
  await app.gotoApp();
  await app.ready();
  await pressList(page, 'Meta+k');
  await page.keyboard.type('go to sent');
  await expect(page.locator('.sift-palette mark').first()).toHaveText('Go to Sent');
  await page.keyboard.press('Enter');
  await expect(page.locator('.sift-palette')).toHaveCount(0);
  await page.keyboard.press('Meta+k');
  await expect(page.getByText('Recent', { exact: true })).toBeVisible();
  await expect(page.getByRole('option', { selected: true }).first()).toContainText('Go to Sent');
});
