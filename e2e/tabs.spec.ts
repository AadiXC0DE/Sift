import type { Page } from '@playwright/test';
import { expect, test } from './fixture/test';

const tab = (page: Page, name: RegExp) =>
  page.getByRole('group', { name: 'Inbox split' }).getByRole('button', { name });
const subjects = (page: Page) => page.locator('[role=option]');

async function openDemo(page: Page, query = '?scenario=demo&ai=1&ready=1') {
  await page.goto(`/e2e/fixture/index.e2e.html${query}`);
  await page.locator('[role=option]').first().waitFor();
}

async function addTab(page: Page, name: string, query: string) {
  const dialog = page.getByRole('dialog', { name: 'Settings' });
  await dialog.getByRole('button', { name: 'New tab' }).click();
  await dialog.getByLabel('Name').fill(name);
  await dialog.getByLabel('What belongs in it').fill(query);
  await expect(dialog.getByRole('status')).toContainText('in your inbox now');
  await dialog.getByRole('button', { name: 'Save tab' }).click();
}

test('tabs: mail goes to the first tab it fits and leaves the others', async ({ page }) => {
  await openDemo(page);
  const people = await subjects(page).count();
  await page.keyboard.press('Meta+,');
  const dialog = page.getByRole('dialog', { name: 'Settings' });
  await dialog.getByRole('button', { name: 'Inbox', exact: true }).click();
  await addTab(page, 'Brightline', 'from:brightline');
  await addTab(page, 'Money', 'subject:invoice OR subject:contract');
  await page.screenshot({ path: 'test-results/tabs/settings.png' });
  await dialog.getByRole('button', { name: 'Close' }).click();

  await tab(page, /^Brightline/).click();
  await expect(subjects(page).first()).toContainText('Jonas Weber');
  const own = await subjects(page).count();
  await page.screenshot({ path: 'test-results/tabs/list.png' });
  await tab(page, /^People/).click();
  await expect.poll(() => subjects(page).count()).toBeLessThan(people);
  await expect(page.locator('[role=listbox]')).not.toContainText('Jonas Weber');
  expect(own).toBeGreaterThan(0);

  // By keyboard, and they are still there after a restart.
  await page.keyboard.press('}');
  await expect(tab(page, /^Brightline/)).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.press('{');
  await page.keyboard.press('{');
  await expect(tab(page, /^Waiting for you/)).toHaveAttribute('aria-pressed', 'true');
  await page.reload();
  await expect(tab(page, /^Money/)).toBeVisible();
});

test('tabs: without a split the rest has its own tab, and a deleted tab gives its mail back', async ({
  page,
}) => {
  await openDemo(page);
  await page.keyboard.press('Meta+,');
  const dialog = page.getByRole('dialog', { name: 'Settings' });
  await dialog.getByRole('button', { name: 'Inbox', exact: true }).click();
  await dialog.getByRole('switch', { name: 'Split inbox' }).click();
  await addTab(page, 'Brightline', 'from:brightline');
  await dialog.getByRole('button', { name: 'Close' }).click();
  await tab(page, /^Everything else/).click();
  await expect(page.locator('[role=listbox]')).not.toContainText('Jonas Weber');

  await page.keyboard.press('Meta+,');
  await dialog.getByRole('button', { name: 'Inbox', exact: true }).click();
  await dialog.getByRole('button', { name: /^Brightline/ }).click();
  await dialog.getByRole('button', { name: 'Delete' }).click();
  await dialog.getByRole('button', { name: 'Close' }).click();
  await expect(page.locator('[role=listbox]')).toContainText('Jonas Weber');
});

test('tabs: a search becomes a tab from the command palette', async ({ page }) => {
  await openDemo(page);
  await page.keyboard.press('/');
  await page.keyboard.type('from:priya');
  // The command is only offered once the search is what the list shows.
  await expect(page.locator('[role=listbox]')).not.toHaveAttribute('aria-label', 'Inbox');
  await page.keyboard.press('Meta+k');
  await expect(page.getByPlaceholder('Search, ask, or say what to do')).toBeFocused();
  await page.keyboard.type('inbox tab from');
  await page.keyboard.press('Enter');
  const dialog = page.getByRole('dialog', { name: 'Settings' });
  await expect(dialog.getByLabel('What belongs in it')).toHaveValue('from:priya');
});
