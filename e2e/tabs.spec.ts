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
  // The whole list, not the part of it that is drawn.
  const all = async () => Number(await subjects(page).first().getAttribute('aria-setsize'));
  const people = await all();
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
  await expect.poll(all).toBeLessThan(people);
  await expect(page.locator('[role=listbox]')).not.toContainText('Jonas Weber');
  expect(own).toBeGreaterThan(0);

  // By keyboard, and they are still there after a restart.
  await page.keyboard.press('}');
  await expect(tab(page, /^Brightline/)).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.press('{');
  await expect(tab(page, /^Brightline/)).toHaveAttribute('aria-pressed', 'false');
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

test('tabs: one can be told to keep quiet, and an edit of it doesn’t forget that', async ({ page }) => {
  await openDemo(page);
  await page.keyboard.press('Meta+,');
  const dialog = page.getByRole('dialog', { name: 'Settings' });
  const inbox = () => dialog.getByRole('button', { name: 'Inbox', exact: true }).first().click();
  await inbox();
  await addTab(page, 'Bills', 'subject:invoice');
  await addTab(page, 'Brightline', 'from:brightline');
  const bills = dialog.getByRole('switch', { name: 'Notify about mail in Bills' });
  await expect(bills).toBeChecked();
  await bills.click();
  await expect(bills).not.toBeChecked();
  await expect(dialog.getByRole('switch', { name: 'Notify about mail in Brightline' })).toBeChecked();
  await dialog.getByRole('button', { name: 'Move Bills down' }).click();
  await dialog.getByRole('button', { name: /^Bills/ }).click();
  await dialog.getByLabel('Name').fill('Invoices');
  await dialog.getByRole('button', { name: 'Save tab' }).click();
  await page.screenshot({ path: 'test-results/tabs/quiet.png' });

  await page.reload();
  await page.locator('[role=option]').first().waitFor();
  await page.keyboard.press('Meta+,');
  await inbox();
  await expect(dialog.getByRole('switch', { name: 'Notify about mail in Invoices' })).not.toBeChecked();

  // With all notifications off, the switches say why they do nothing.
  await expect(dialog.getByText('Notifications are off')).toHaveCount(0);
  await dialog.getByRole('button', { name: 'Notifications', exact: true }).click();
  await dialog.getByRole('switch', { name: 'Enable notifications' }).click();
  await inbox();
  await expect(dialog.getByText('Notifications are off')).toBeVisible();
  await page.screenshot({ path: 'test-results/tabs/quiet-off.png' });
  await dialog.getByRole('button', { name: 'Turn them on' }).click();
  await expect(dialog.getByRole('switch', { name: 'Enable notifications' })).toBeVisible();
});
