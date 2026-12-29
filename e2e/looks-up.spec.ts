import { expect, test } from './fixture/test';
import { fixtureCalls } from './fixture/helpers';

type Page = import('@playwright/test').Page;

const open = async (page: Page, more = '&ai=1') => {
  await page.goto(`/e2e/fixture/index.e2e.html?scenario=demo${more}`);
  await page.locator('[role=option]').first().waitFor();
  await expect
    .poll(() => page.evaluate(() => window.__siftFixture!.control.callCount('ai_status')))
    .toBeGreaterThan(0);
};
const reply = async (page: Page) => {
  await page
    .getByRole('option', { name: /Samuel Osei/ })
    .first()
    .click();
  await page.getByRole('button', { name: 'Reply', exact: true }).click();
  await expect(page.locator('.sift-editor .tiptap')).toBeFocused();
};

test('a suggested reply looks something up, says where it is from, and what to check', async ({ page }) => {
  await open(page);
  await reply(page);
  await page.keyboard.press('Tab');
  await expect(page.getByText('Looking in your mail for')).toBeVisible();
  const from = page.getByRole('group', { name: 'From your mail' });
  await expect(from.getByRole('button')).toHaveCount(1);
  await expect(from).toContainText('Check this');

  await page.keyboard.press('Tab');
  const editor = page.locator('.sift-editor .tiptap');
  await expect(editor.locator('.sift-fact')).toHaveText(['€1,840', '23 January']);
  await expect(editor.locator('[data-check=true]')).toHaveText('23 January');
  await from.getByRole('button').click();
  await expect(page.locator('.sift-fact-source blockquote')).toHaveCount(1);
  await expect(page.getByText(/The text says “23 January”/)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(editor, 'the popover closes, not the message').toBeVisible();

  // A fact that was changed is the user's own.
  await editor.getByText('23 January').dblclick();
  await page.keyboard.type('Friday');
  await expect(editor.locator('.sift-fact')).toHaveText(['€1,840']);

  await page.keyboard.press('Meta+Enter');
  await expect.poll(() => fixtureCalls(page, 'ai_draft_sent').then((c) => c.length)).toBe(1);
  const [told] = (await fixtureCalls(page, 'ai_draft_sent')) as { written: string; sent: string }[];
  expect(told.written).toContain('due on 23 January');
  expect(told.sent).toContain('Friday');
  const drafts = (await fixtureCalls(page, 'drafts_upsert')) as { draft: { bodyHtml: string } }[];
  expect(drafts.at(-1)!.draft.bodyHtml, 'nothing of it is sent').not.toMatch(/sift-fact|data-check/);
});

test('For you has an answer with its sources, and what was promised', async ({ page }) => {
  await open(page, '&ai=1&ready=1&learned=1');
  await page.getByTestId('nav-for-you').click();
  const costs = page.getByTestId('for-you-w-costs');
  await costs.getByRole('button').first().click();
  await expect(costs.locator('blockquote .sift-fact')).toHaveText(['€1,840', '2071', 'Friday']);
  await costs.getByRole('radio', { name: 'Send him the invoice' }).click();
  await expect(costs.locator('blockquote .sift-fact')).toHaveText(['2071']);

  const promised = page.getByRole('region', { name: 'You said you would' });
  await expect(promised).toContainText('To Leila');
  await expect(promised).toContainText('Today');
  await promised.getByRole('button').first().click();
  await promised.getByRole('button', { name: 'Done' }).click();
  await expect(promised).toHaveCount(0);

  const learned = page.getByRole('region', { name: 'Learned from your changes' });
  await expect(learned.getByRole('listitem')).toHaveCount(1);
  await learned.getByRole('button', { name: /^Forget/ }).click();
  await expect(learned).toHaveCount(0);
  expect(await fixtureCalls(page, 'lessons_put')).toEqual([{ id: 2, text: '' }]);
});

test('writing what was promised starts from the promise', async ({ page }) => {
  await open(page, '&ai=1&ready=1');
  await page.getByTestId('nav-for-you').click();
  const promised = page.getByRole('region', { name: 'You said you would' });
  await promised.getByRole('button').first().click();
  await promised.getByRole('button', { name: 'Write it' }).click();
  await expect(page.locator('.sift-editor .tiptap')).toContainText('Friday works for me');
  const tasks = await page.evaluate(() => window.__siftFixture!.control.ai.tasks());
  expect(tasks.at(-1)).toMatchObject({ kind: 'draft', wish: /three lines about the studio/ });
});

test('an update asks about the new things once and keeps what was decided', async ({ page }) => {
  await open(page, '&ai=1&ready=1&more=1');
  const dialog = page.getByRole('dialog', { name: 'Claude can do more for you' });
  await expect(dialog.getByText('New', { exact: true })).toHaveCount(2);
  await expect(dialog.getByText('Now does more')).toHaveCount(1);
  await dialog.getByRole('switch', { name: 'Learn from what I change' }).click();
  await dialog.getByRole('button', { name: 'Save' }).click();
  await expect(dialog).toHaveCount(0);
  const [change] = (await fixtureCalls(page, 'ai_update')) as { preferences: object }[];
  expect(change.preferences).toMatchObject({ setUp: true, prepareInbox: true, promises: true, learn: false });
});

test('what was learned can be read, changed and added to in Settings', async ({ page }) => {
  await open(page, '&ai=1&ready=1&learned=1');
  await page.keyboard.press('Meta+,');
  await page.getByRole('dialog', { name: 'Settings' }).getByText('AI', { exact: true }).click();
  const list = page.getByRole('group', { name: 'What Sift learned about how you write' });
  await expect(list.getByRole('textbox')).toHaveCount(2);
  await list.getByRole('textbox').first().fill('Start with the name');
  await page.keyboard.press('Enter');
  await list.getByRole('button', { name: 'Add one yourself' }).click();
  await page.keyboard.type('Never use exclamation marks');
  await page.keyboard.press('Enter');
  await expect(list.getByRole('textbox')).toHaveCount(3);
  expect(await fixtureCalls(page, 'lessons_put')).toMatchObject([
    { id: 2, text: 'Start with the name' },
    { id: null, text: 'Never use exclamation marks' },
  ]);
});

test('a big question becomes a list, and leaving a line out changes the sum', async ({ page, context }) => {
  await open(page);
  await page.keyboard.press('/');
  await page.keyboard.type('How much did we pay Print Works in the last year?');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('progressbar', { name: 'Messages read' })).toBeVisible();
  const answer = page.getByRole('region', { name: 'Answer' });
  await expect(answer.getByRole('listitem')).toHaveCount(5);
  await expect(answer).toContainText('2,637.50');
  await expect(answer).toContainText('Only an offer, nobody accepted it');
  await expect(answer).toContainText('in 41 messages, added up by Sift');

  await answer.getByRole('button', { name: 'Leave out Credit for damaged posters' }).click();
  await expect(answer).toContainText('2,677.50');
  await answer.getByRole('button', { name: 'Count Brochure, 2,000 copies' }).click();
  await expect(answer).toContainText('6,577.50');

  await answer.getByRole('button', { name: /^Posters, invoice 2071/ }).click();
  await expect(page.getByRole('heading', { name: 'Invoice 2071 is due on Friday' })).toBeVisible();
  await context.grantPermissions(['clipboard-read', 'clipboard-write']).catch(() => {});
  await answer.getByRole('button', { name: 'Copy for a spreadsheet' }).click();
  await expect(page.getByText('Copied. Paste it into a spreadsheet.')).toBeVisible();
});
