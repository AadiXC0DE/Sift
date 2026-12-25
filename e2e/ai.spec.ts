import { expect, test } from './fixture/test';
import type { AiTask } from '../src/features/ai/ipc';

type Page = import('@playwright/test').Page;

const tasks = (page: Page): Promise<AiTask[]> =>
  page.evaluate(() => window.__siftFixture!.control.ai.tasks());
const openConnected = async (page: Page) => {
  await page.goto('/e2e/fixture/index.e2e.html?ai=1');
  await page.locator('[role=option]').first().waitFor();
  // The connection is read once the app is idle.
  await expect
    .poll(() => page.evaluate(() => window.__siftFixture!.control.callCount('ai_status')))
    .toBeGreaterThan(0);
};

test('without a connection AI stays out of the way and explains itself when asked for', async ({ page }) => {
  await page.goto('/e2e/fixture/index.e2e.html');
  await page.locator('[role=option]').first().click();
  await expect(page.getByRole('button', { name: 'Summarize' })).toHaveCount(0);
  await page.keyboard.press('Meta+j');
  await page.getByRole('button', { name: 'Choose an AI' }).click();
  await expect(page.getByRole('button', { name: 'Continue with ChatGPT' })).toBeVisible();

  await page.getByLabel('API key', { exact: true }).fill('wrong');
  await page.getByLabel('API key', { exact: true }).press('Enter');
  await expect(page.getByRole('alert')).toContainText('didn’t accept');
  await page.getByRole('button', { name: 'Connect', exact: true }).first().click();
  await expect(page.getByText('Using your Claude plan through Claude Code')).toBeVisible();
  expect(await tasks(page)).toHaveLength(0);
});

test('a summary is asked for once and closes', async ({ page }) => {
  await openConnected(page);
  const rows = page.locator('[role=option]');
  await rows.nth(1).click();
  await page.keyboard.press('m');
  const summary = page.getByRole('region', { name: 'Summary' });
  await expect(summary).toContainText('Send Priya the guest list');
  await expect(summary).toContainText('Written by ChatGPT');
  await rows.nth(2).click();
  await expect(summary).toHaveCount(0);
  await rows.nth(1).click();
  await expect(summary).toContainText('Lisbon');
  expect(await tasks(page)).toHaveLength(1);
  await page.getByRole('button', { name: 'Close summary' }).click();
  await expect(summary).toHaveCount(0);
});

test('an answer links to the mail it came from', async ({ page }) => {
  await openConnected(page);
  await page.keyboard.press('Meta+k');
  await expect(page.getByPlaceholder('Type a command, search or ask…')).toBeFocused();
  await page.keyboard.type('which invoices are still open?');
  await page.keyboard.press('Enter');
  const view = page.locator('.sift-ai-view');
  await expect(view.locator('.sift-ai-rows button')).toHaveCount(2);
  // The model also cited a ninth message, which was never sent to it.
  await expect(view.locator('.sift-cite')).toHaveText(['1', '2']);
  await view.locator('.sift-cite').nth(1).click();
  await expect(view.locator('.sift-ai-rows button').nth(1)).toHaveAttribute('aria-current', 'true');
  await expect(page.locator('.sift-reader-head h1')).toBeVisible();

  await page.getByLabel('Question').fill('and the smaller one?');
  await page.getByLabel('Question').press('Enter');
  await expect(view.locator('article')).toHaveCount(2);
  const asked = (await tasks(page)).at(-1);
  expect(asked).toMatchObject({ kind: 'ask', earlier: [{ question: 'which invoices are still open?' }] });
});

test('a draft can be stopped, written, changed and undone, and is never sent with a gap', async ({
  page,
}) => {
  await openConnected(page);
  await page.locator('[role=option]').nth(1).click();
  await page.keyboard.press('r');
  const message = page.locator('.sift-editor .ProseMirror');
  await expect(message).toHaveAttribute('contenteditable', 'true');
  const before = await message.innerText();

  await page.keyboard.press('Meta+j');
  await page.getByLabel('What to say').fill('yes to friday');
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'Stop' }).click();
  await expect.poll(() => message.innerText()).toBe(before);

  await page.getByRole('button', { name: 'Draft', exact: true }).last().click();
  await expect(message).toContainText('Friday works for me. I can be there at [time].');
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeVisible();
  await page.keyboard.press('Meta+Enter');
  await expect(page.getByText('Fill in [time] first')).toBeVisible();
  // The gap is selected, so typing fills it.
  await page.keyboard.type('three');
  await expect(message).toContainText('I can be there at three.');

  await page.getByRole('button', { name: 'Shorter' }).click();
  await expect(message).toContainText('Friday works.');
  await expect(message).not.toContainText('three');
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(message).toContainText('I can be there at three.');
  expect((await tasks(page)).at(-1)).toMatchObject({ kind: 'rewrite', change: 'Make it clearly shorter.' });
});

test('catching up opens mail beside the list and can clear the rest', async ({ page }) => {
  await openConnected(page);
  await page.keyboard.press('g');
  await page.keyboard.press('c');
  const view = page.locator('.sift-ai-view');
  await expect(view.getByRole('heading', { name: 'Waiting for your reply' })).toBeVisible();
  await view.locator('.sift-ai-rows button').first().click();
  await expect(page.locator('.sift-reader-head h1')).toBeVisible();
  await view.getByRole('button', { name: 'Mark 2 as read' }).click();
  await expect(view.getByRole('heading', { name: 'Good to know' })).toHaveCount(0);
});

test('an error says what to do about it', async ({ page }) => {
  await openConnected(page);
  await page.evaluate(() =>
    window.__siftFixture!.control.ai.failNext({
      code: 'ai_plan_limit',
      message: 'You’ve reached the usage limit of your ChatGPT plan or the one you set for Sift.',
      retryable: false,
    }),
  );
  await page.keyboard.press('Meta+j');
  await page.keyboard.type('anything');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('alert')).toContainText('usage limit');
  await page.getByRole('button', { name: 'Manage usage' }).click();
  expect(await page.evaluate(() => window.__siftFixture!.control.openedUrls())).toContain(
    'https://chatgpt.com/settings/usage',
  );
});
