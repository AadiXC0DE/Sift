import { createRequire } from 'node:module';
import { expect, test } from './fixture/test';
import { fixtureCalls } from './fixture/helpers';

type Page = import('@playwright/test').Page;

type Run = (
  within: string,
  options: unknown,
) => Promise<{ violations: { id: string; nodes: { target: string[] }[] }[] }>;

const axe = createRequire(import.meta.url).resolve('axe-core/axe.min.js');
const ENTRY = '/e2e/fixture/index.e2e.html';

async function open(page: Page, query = '', until = '.sift-file') {
  await page.goto(`${ENTRY}?scenario=demo${query}`);
  await page.locator('[role=option]').first().waitFor();
  await page.keyboard.press('g');
  await page.keyboard.press('f');
  const view = page.locator('.sift-files');
  await expect(view.locator(until).first()).toBeVisible();
  return view;
}
const names = (page: Page) => page.locator('.sift-file b').allTextContents();

test('every file is listed by month and opens its conversation at the message', async ({ page }) => {
  const view = await open(page);
  await expect(page.getByTestId('nav-files')).toHaveAttribute('aria-current', 'page');
  await expect(view.locator('h3').first()).toHaveText('January');
  const contract = view.locator('.sift-file', { hasText: 'brightline-phase-2.pdf' });
  await expect(contract).toContainText('Jonas Weber · Contract for the second phase');
  await expect(contract).toContainText('256 KB');
  await contract.locator('> button').click();
  await expect(page.locator('[data-testid="msg-w-contract-1"]')).toBeVisible();
  // The list stays beside it.
  await expect(contract).toHaveAttribute('data-current', 'true');
  await view.getByRole('button', { name: 'Close' }).click();
  await expect(view).toHaveCount(0);
  await expect(page.locator('[role=option]').first()).toBeVisible();
});

test('files are found by name, by person and by kind', async ({ page }) => {
  const view = await open(page);
  const field = view.getByRole('textbox', { name: 'Search files' });
  await page.keyboard.press('/');
  await expect(field).toBeFocused();
  await field.pressSequentially('leila ferry');
  await expect.poll(() => names(page)).toEqual(['ferry-at-sunrise.jpg']);
  // The first Escape empties the field, the next one leaves it.
  await page.keyboard.press('Escape');
  await expect(field).toHaveValue('');
  // What the user sent is found by whom it went to.
  await field.fill('ravi');
  await expect
    .poll(async () => (await names(page)).sort())
    .toEqual(['northline-brand-guide.pdf', 'places-with-the-old-logo.xlsx']);
  await expect(view.locator('.sift-file').first()).toContainText('To Ravi Menon');
  await view.getByRole('button', { name: 'Sheets' }).click();
  await expect.poll(() => names(page)).toEqual(['places-with-the-old-logo.xlsx']);
  await field.fill('nothing like this');
  await expect(view).toContainText('No files match');
  await view.getByRole('button', { name: 'Show all files' }).click();
  await expect.poll(async () => (await names(page)).length).toBeGreaterThan(5);
  await expect(view.getByRole('button', { name: 'All', exact: true })).toHaveAttribute(
    'aria-pressed',
    'true',
  );
});

test('the keys go through the files, open one, and preview it', async ({ page }) => {
  const view = await open(page);
  const rows = view.locator('.sift-file > button');
  await page.keyboard.press('ArrowDown');
  await expect(rows.nth(0)).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('j');
  await expect(rows.nth(2)).toBeFocused();
  await page.keyboard.press('ArrowUp');
  await expect(rows.nth(1)).toBeFocused();
  const name = (await names(page))[1];
  await page.keyboard.press('Space');
  await expect(page.getByRole('dialog', { name })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(rows.nth(1)).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.locator('[data-testid^="msg-"]').first()).toBeVisible();
  // To the last one, which is further down than what is on screen.
  for (let i = 0; i < 20; i++) await page.keyboard.press('ArrowDown');
  await expect(rows.last()).toBeFocused();
  await expect(rows.last()).toBeInViewport();
});

test('a file is saved, or opened when it has no preview', async ({ page }) => {
  const view = await open(page);
  const pdf = view.locator('.sift-file', { hasText: 'farmhouse-offer.pdf' });
  await pdf.hover();
  await pdf.getByRole('button', { name: 'Save farmhouse-offer.pdf' }).click();
  await expect(page.getByText('Saved farmhouse-offer.pdf')).toBeVisible();
  expect(await fixtureCalls(page, 'attachments_save_as')).toEqual([
    { accountId: 'work', attachmentId: 'w-offsite-4-a0' },
  ]);
  const sheet = view.locator('.sift-file', { hasText: 'q4-numbers.xlsx' });
  await sheet.hover();
  await sheet.getByRole('button', { name: 'Open q4-numbers.xlsx' }).click();
  await expect.poll(async () => (await fixtureCalls(page, 'attachments_open')).length).toBe(1);
});

test('the search and the place are kept while a conversation is read full width', async ({ page }) => {
  const view = await open(page);
  // The reader goes below the list, and then away. What was open in it is closed.
  await page.keyboard.press('`');
  await expect(page.locator('.sift-panes')).toHaveAttribute('data-stacked', 'true');
  await page.keyboard.press('`');
  await expect(view).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(page.locator('.sift-reader-column')).toHaveCount(0);
  await view.getByRole('textbox', { name: 'Search files' }).fill('invoice');
  await expect.poll(() => names(page)).toEqual(['invoice-2071.pdf']);
  await view.locator('.sift-file > button').click();
  await expect(view).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(view.getByRole('textbox', { name: 'Search files' })).toHaveValue('invoice');
  await expect.poll(() => names(page)).toEqual(['invoice-2071.pdf']);
});

test('a long list loads as it is scrolled', async ({ page }) => {
  await open(page, '&files=350');
  const rows = page.locator('.sift-file');
  expect(await rows.count()).toBeLessThan(40);
  await expect(async () => {
    await page.locator('.sift-files-scroll').evaluate((el) => el.scrollTo(0, el.scrollHeight));
    await expect(page.locator('.sift-file', { hasText: 'scan-350.pdf' })).toBeInViewport({ timeout: 200 });
  }).toPass();
  expect(await rows.count()).toBeLessThan(40);
  const asked = await fixtureCalls(page, 'files_list');
  expect(asked.filter((a) => (a as { after: unknown }).after).length).toBeGreaterThanOrEqual(3);
});

test('a failure says so and can be tried again', async ({ page }) => {
  const view = await open(page, '&filesFail=1', '[role=alert]');
  await expect(view.getByRole('alert')).toContainText('The mailbox could not be read.');
  await view.getByRole('button', { name: 'Try again' }).click();
  await expect(view.locator('.sift-file').first()).toBeVisible();
  await expect(view.getByRole('alert')).toHaveCount(0);
});

for (const theme of ['light', 'dark'])
  test(`nothing in the ${theme} view is hard to read or without a name`, async ({ page }) => {
    const view = await open(page);
    await page.evaluate((t) => (document.documentElement.dataset.theme = t), theme);
    await view.locator('.sift-file > button').first().click();
    await view.locator('.sift-file').nth(2).hover();
    await page.addScriptTag({ path: axe });
    // The colors of a row take a moment to change.
    await page.waitForTimeout(300);
    const found = await page.evaluate(async () => {
      const { run } = (window as unknown as { axe: { run: Run } }).axe;
      const { violations } = await run('.sift-files', {
        runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa'] },
      });
      return violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(' ')).join(', ')}`);
    });
    expect(found).toEqual([]);
  });
