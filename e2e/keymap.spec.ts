import type { Page } from '@playwright/test';
import { expect, test } from './fixture/test';
import { E2E_ENTRY } from './fixture/entry';
import { persistedThread, pressList } from './fixture/helpers';

/** The conversation the reader currently shows, by its heading. */
const heading = (page: Page) => page.locator('.sift-reader-column h1, .sift-reader-column h2').first();

test('keys: a symbol typed with Shift reaches its action', async ({ page, app }) => {
  await app.gotoApp();
  await app.ready();
  await app.row('blue-01').click();
  // A real US keyboard sends Shift with `#`.
  await page.keyboard.down('Shift');
  await page.keyboard.press('#');
  await page.keyboard.up('Shift');
  await expect.poll(async () => (await persistedThread(page, 'blue-01')).labelIds).toContain('TRASH');
});

test('keys: "archive and next" archives the open conversation, not the next one', async ({ page, app }) => {
  await app.gotoApp();
  await app.ready();
  await app.row('blue-02').click();
  await expect(heading(page)).toBeVisible();
  const before = await heading(page).textContent();
  await pressList(page, ']');
  await expect.poll(async () => (await persistedThread(page, 'blue-02')).labelIds).not.toContain('INBOX');
  expect((await persistedThread(page, 'blue-03')).labelIds).toContain('INBOX');
  await expect(heading(page)).not.toHaveText(before ?? '');
});

test('keys: remapping in Settings applies at once and survives a reload', async ({ page, app }) => {
  await app.gotoApp();
  await app.ready();
  await page.keyboard.press('Meta+,');
  const dialog = page.getByRole('dialog', { name: 'Settings' });
  await dialog.getByRole('button', { name: 'Shortcuts', exact: true }).click();
  await dialog.getByRole('button', { name: 'Change shortcut for Archive', exact: true }).first().click();
  await page.keyboard.press('y');
  await expect(dialog.getByRole('button', { name: 'Change shortcut for Archive' }).first()).toHaveText('y');
  await dialog.getByRole('button', { name: 'Close' }).click();
  await page.reload();
  await app.ready();
  await app.row('blue-01').click();
  await pressList(page, 'y');
  await expect.poll(async () => (await persistedThread(page, 'blue-01')).labelIds).not.toContain('INBOX');
});

test('keys: Windows uses Ctrl for commands and says so', async ({ page, app }) => {
  await page.goto(`${E2E_ENTRY}?platform=windows`);
  await app.ready();
  await expect(page.locator('.sift-learn-keys')).toContainText('Ctrl+K');
  await page.keyboard.press('Control+k');
  await expect(page.getByPlaceholder('Type a command or search mail…')).toBeVisible();
  await page.keyboard.press('Escape');
  await page.keyboard.press('Control+,');
  await expect(page.getByRole('dialog', { name: 'Settings' })).toBeVisible();
});
