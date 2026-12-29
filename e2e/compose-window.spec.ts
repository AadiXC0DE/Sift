import type { Page } from '@playwright/test';
import { expect, test } from './fixture/test';
import { drafts, persistedThread, pressList } from './fixture/helpers';

const composer = (page: Page) => page.getByLabel('Subject', { exact: true });
const bar = (page: Page) => page.getByRole('region', { name: 'Message being written' });

async function write(page: Page, subject: string, text: string): Promise<void> {
  await pressList(page, 'c');
  await composer(page).fill(subject);
  await page.locator('.tiptap').click();
  await page.keyboard.type(text);
}

test('a minimized message leaves the mail usable, and goes on where it was', async ({ page, app }) => {
  await app.gotoApp();
  await write(page, 'Garden party', 'We begin at six');
  await page.getByRole('button', { name: 'Minimize', exact: true }).click();
  await expect(composer(page)).toBeHidden();
  await expect(bar(page)).toContainText('Garden party');
  await expect(bar(page)).toContainText('Saved');
  expect(await drafts(page)).toHaveLength(1);

  // Keys go to the mail, and Escape does not close the message.
  await app.row('blue-01').click();
  await page.keyboard.press('Escape');
  await page.keyboard.press('Control+Enter');
  await pressList(page, 'e');
  await expect.poll(async () => (await persistedThread(page, 'blue-01')).labelIds).not.toContain('INBOX');
  await expect(bar(page)).toBeVisible();

  await page.keyboard.press('Control+Shift+m');
  await expect(composer(page)).toBeVisible();
  await expect(bar(page)).toHaveCount(0);
  await page.keyboard.type(', bring a chair');
  await expect(page.locator('.tiptap')).toContainText('We begin at six, bring a chair');
  await page.keyboard.press('Escape');
  await expect(composer(page)).toHaveCount(0);
  const saved = await drafts(page);
  expect(saved).toHaveLength(1);
  expect(JSON.stringify(saved[0])).toContain('bring a chair');
});

test('a half-typed address is still there after minimizing', async ({ page, app }) => {
  await app.gotoApp();
  await pressList(page, 'c');
  await page.getByLabel('To recipients').fill('some');
  await page.keyboard.press('Control+Shift+m');
  await expect(bar(page)).toBeVisible();
  await bar(page)
    .getByRole('button', { name: /^Go on writing/ })
    .click();
  await expect(page.locator('.sift-compose-row').filter({ hasText: 'some' })).toBeVisible();
  await expect(page.getByLabel('To recipients')).toBeFocused();
});

test('another message puts the minimized one in Drafts, once', async ({ page, app }) => {
  await app.gotoApp();
  await write(page, 'First', 'one');
  await page.keyboard.press('Control+Shift+m');
  await pressList(page, 'c');
  await expect(page.getByText('The message you were writing is in Drafts')).toBeVisible();
  await expect(composer(page)).toHaveValue('');
  await composer(page).fill('Second');
  await page.getByRole('button', { name: 'Close composer' }).click();
  await expect(composer(page)).toHaveCount(0);
  expect((await drafts(page)).map((d) => d.subject).sort()).toEqual(['First', 'Second']);
});

test('opening the minimized draft from Drafts goes on with it; throwing it away closes it', async ({
  page,
  app,
}) => {
  await app.gotoApp();
  await app.row('blue-02').click();
  await pressList(page, 'r');
  await expect(composer(page)).toBeVisible();
  await expect(page.locator('.tiptap')).toBeFocused();
  await page.keyboard.type('Count me in');
  await page.keyboard.press('Control+Shift+m');
  const draft = page.locator('.sift-draft');
  await draft.locator('.sift-message-head').click();
  await expect(composer(page)).toBeVisible();
  await expect(page.locator('.tiptap')).toContainText('Count me in');
  await page.keyboard.press('Control+Shift+m');
  await draft.getByRole('button', { name: 'Discard draft' }).click();
  await expect(bar(page)).toHaveCount(0);
  expect(await drafts(page)).toHaveLength(0);
});

test('the large view is remembered', async ({ page, app }) => {
  await app.gotoApp();
  await write(page, 'Long letter', 'Dear all');
  await page.getByRole('button', { name: 'Large view' }).click();
  await expect(page.locator('.sift-sheet')).toHaveAttribute('data-large', 'true');
  const width = await page.locator('.tiptap').evaluate((el) => el.getBoundingClientRect().width);
  expect(width).toBeLessThanOrEqual(760);
  await page.keyboard.press('Escape');
  await expect(composer(page)).toHaveCount(0);
  await page.reload();
  await app.ready();
  await pressList(page, 'c');
  await expect(page.locator('.sift-sheet')).toHaveAttribute('data-large', 'true');
});
