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
  await expect(page.getByRole('button', { name: 'Continue with ChatGPT' })).toBeVisible();

  await page.getByLabel('API key', { exact: true }).fill('wrong');
  await page.getByLabel('API key', { exact: true }).press('Enter');
  await expect(page.getByRole('alert')).toContainText('didn’t accept');
  const connect = (name: string) =>
    page
      .locator('section', { has: page.getByRole('heading', { name, exact: true }) })
      .getByRole('button', { name: 'Connect' })
      .click();
  await connect('Codex');
  await expect(page.getByText('Using Codex')).toBeVisible();
  await page.getByRole('button', { name: 'Disconnect' }).click();
  await connect('Claude');
  await expect(page.getByText('Using Claude Code')).toBeVisible();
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

test('a question typed into search is answered above the mail it came from', async ({ page }) => {
  await openConnected(page);
  await page.keyboard.press('/');
  const search = page.getByLabel('Search', { exact: true });
  await page.keyboard.type('which invoices are still open?');
  await expect(page.getByText('Press Enter to have ChatGPT answer this from your mail')).toBeVisible();
  await page.keyboard.press('Enter');
  const answer = page.getByRole('region', { name: 'Answer' });
  await expect(answer).toContainText('Two invoices are still open.');
  // The model also cited a ninth message, which was never sent to it.
  await expect(answer.locator('.sift-cite')).toHaveCount(2);
  // What it came from are ordinary conversations.
  const rows = page.locator('[role=option]');
  await expect(rows).toHaveCount(2);
  await answer.locator('.sift-cite').nth(1).click();
  await expect(page.locator('.sift-reader-head h1')).toBeVisible();

  // The next question replaces this one and knows about it.
  await search.fill('and which is the smaller one?');
  await search.press('Enter');
  await expect.poll(async () => (await tasks(page)).length).toBe(2);
  expect((await tasks(page)).at(-1)).toMatchObject({
    kind: 'ask',
    earlier: [{ question: 'which invoices are still open?' }],
  });
  await search.press('Escape');
  await expect(answer).toHaveCount(0);
  await expect(rows.nth(3)).toBeVisible();
});

test('words are still a search, and operators always are', async ({ page }) => {
  await openConnected(page);
  const search = page.getByLabel('Search', { exact: true });
  for (const words of ['invoice', 'what is:unread from:acme']) {
    await search.fill(words);
    await expect(page.getByText('Press Enter to have')).toHaveCount(0);
  }
  await search.press('Enter');
  expect(await tasks(page)).toHaveLength(0);
});

test('a draft can be stopped, written, changed and undone, and is never sent with a gap', async ({
  page,
}) => {
  await openConnected(page);
  await page.locator('[role=option]').nth(1).click();
  await page.keyboard.press('r');
  const message = page.locator('.sift-editor .ProseMirror');
  await expect(message).toHaveAttribute('contenteditable', 'true');
  // The prompt opens in the message, and is no part of it.
  const text = () =>
    message.evaluate((el) =>
      [...el.children]
        .filter((c) => !c.matches('.sift-prompt'))
        .map((c) => c.textContent)
        .join(' | '),
    );
  const before = await text();

  await page.keyboard.press('Meta+j');
  await page.getByLabel('What to say').fill('yes to friday');
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'Stop' }).click();
  await expect.poll(text).toBe(before);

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
  await page.keyboard.type('what is this about?');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('alert')).toContainText('usage limit');
  await page.getByRole('button', { name: 'Manage usage' }).click();
  expect(await page.evaluate(() => window.__siftFixture!.control.openedUrls())).toContain(
    'https://chatgpt.com/settings/usage',
  );
});

const openReply = async (page: Page, key: string) => {
  await page.locator('[role=option]').nth(1).click();
  await page.keyboard.press(key);
  const message = page.locator('.sift-editor .ProseMirror');
  await expect(message).toHaveAttribute('contenteditable', 'true');
  return message;
};
const savedBodies = (page: Page) =>
  page.evaluate(() =>
    window
      .__siftFixture!.control.calls()
      .filter((c) => c.cmd === 'drafts_upsert')
      .map((c) => (c.args as { draft: { bodyHtml: string } }).draft.bodyHtml),
  );

test('a half-written draft is never saved or sent', async ({ page }) => {
  await openConnected(page);
  const message = await openReply(page, 'r');
  await message.click();
  await page.keyboard.type('My own words');
  await page.keyboard.press('Meta+j');
  await page.getByLabel('What to change').fill('say more');
  await page.keyboard.press('Enter');
  await expect(message).toContainText('Friday');
  // Editing another field saves the draft in the middle of the writing.
  await page.getByLabel('Subject').fill('New subject');
  await page.keyboard.press('Meta+Enter');
  await page.waitForTimeout(200);
  expect(await page.evaluate(() => window.__siftFixture!.control.callCount('drafts_send'))).toBe(0);
  await page.getByRole('button', { name: 'Stop' }).click();
  await expect(message).toContainText('My own words');
  await page.keyboard.press('Meta+Enter');
  await expect
    .poll(() => page.evaluate(() => window.__siftFixture!.control.callCount('drafts_send')))
    .toBe(1);
  for (const body of await savedBodies(page)) expect(body).not.toContain('Friday');
  expect((await savedBodies(page)).at(-1)).toContain('My own words');
});

test('drafting on a forward leaves the forwarded message alone', async ({ page }) => {
  await openConnected(page);
  const message = await openReply(page, 'f');
  await expect(message).toContainText('Forwarded message');
  await page.keyboard.press('Meta+j');
  await page.getByLabel('What to say').fill('for your records');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeVisible();
  await expect(message).toContainText(/Thanks[\s\S]+Forwarded message[\s\S]+body for blue-01/);
  const [task] = await tasks(page);
  expect(JSON.stringify(task)).not.toContain('body for blue-01');
});

test('Tab takes what is offered in grey, and typing something else hides it', async ({ page }) => {
  await openConnected(page);
  const message = await openReply(page, 'Shift+R');
  const ghost = message.locator('.sift-ghost');
  await expect(ghost).toContainText('Friday works for me');
  await expect(ghost.getByText('Tab')).toBeVisible();
  expect((await tasks(page))[0]).toMatchObject({ kind: 'draft', wish: '' });

  // The same words move through it, others end it.
  await page.keyboard.type('Hi,');
  await expect(ghost).toContainText('Friday works for me');
  await page.keyboard.type(' no');
  await expect(ghost).toHaveCount(0);

  // ⌘→ goes on from there.
  await page.keyboard.press('Control+ArrowRight');
  await expect(ghost).toContainText('and I will bring the signed contract.');
  await expect(ghost).toContainText('Tab');
  expect((await tasks(page))[1]).toMatchObject({ kind: 'continue', currentText: 'Hi, no' });
  await page.keyboard.press('Control+ArrowRight');
  await expect(ghost).toHaveText(/^ I will bring/);
  await page.keyboard.press('Tab');
  await expect(ghost).toHaveCount(0);
  await expect(message).toContainText('Hi, no and I will bring the signed contract.');

  // In a text of one's own Tab leaves, as it always did.
  await page.keyboard.press('Tab');
  await expect(message).not.toBeFocused();
  expect(await tasks(page)).toHaveLength(2);
});

test('a reply that is still grey is not sent by mistake, and word by word keeps its gaps', async ({
  page,
}) => {
  await openConnected(page);
  const message = await openReply(page, 'Shift+R');
  await expect(message.locator('.sift-ghost')).toContainText('Tab');
  await page.keyboard.press('Meta+Enter');
  await expect(page.getByText('Press Tab to use the suggestion first')).toBeVisible();
  const sent = () => page.evaluate(() => window.__siftFixture!.control.callCount('drafts_send'));
  expect(await sent()).toBe(0);
  for (let i = 0; i < 30 && (await message.locator('.sift-ghost').count()); i++) {
    await page.keyboard.press('Control+ArrowRight');
  }
  await expect(message).toContainText('I can be there at [time].');
  await page.keyboard.press('Meta+Enter');
  await expect(page.getByText('Fill in [time] first')).toBeVisible();
  expect(await sent()).toBe(0);
});

test('Escape, then Tab, leaves an empty reply', async ({ page }) => {
  await openConnected(page);
  const message = await openReply(page, 'r');
  await expect(message).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(message.locator('.sift-ghost')).toContainText('Tab');
  await page.keyboard.press('Escape');
  await page.keyboard.press('Tab');
  await expect(message).not.toBeFocused();
  expect(await tasks(page)).toHaveLength(1);
});

test('a suggestion is no part of the message until it is taken', async ({ page }) => {
  await openConnected(page);
  const message = await openReply(page, 'Shift+R');
  await expect(message.locator('.sift-ghost')).toContainText('Tab');
  await page.keyboard.press('Escape');
  await expect(message.locator('.sift-ghost')).toHaveCount(0);
  // Only the suggestion: the message closes with the next one.
  await expect(message).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(message).toHaveCount(0);
  const saved = await page.evaluate(() =>
    JSON.stringify(window.__siftFixture!.control.calls().filter((c) => c.cmd === 'drafts_upsert')),
  );
  expect(saved).not.toContain('Friday works for me');
});

test('replies are ready under the mail once that is turned on', async ({ page }) => {
  await page.goto('/e2e/fixture/index.e2e.html?ai=1');
  await page.locator('[role=option]').nth(1).click();
  await page.keyboard.press('Meta+,');
  const dialog = page.getByRole('dialog', { name: 'Settings' });
  await dialog.getByRole('button', { name: 'AI', exact: true }).click();
  await dialog.getByRole('switch', { name: 'Prepare new mail' }).click();
  await page.keyboard.press('Escape');
  const choices = page.getByRole('group', { name: 'Suggested replies' });
  await expect(choices.getByRole('button')).toHaveCount(3);
  const message = page.locator('.sift-editor .ProseMirror');

  // Reply offers the first one.
  await page.keyboard.press('r');
  await expect(message.locator('.sift-ghost')).toContainText('One thing before I sign');
  await page.keyboard.press('Escape');
  await page.keyboard.press('Escape');
  await expect(message).toHaveCount(0);

  // A number writes that one, and what only the user knows still stops it.
  await page.keyboard.press('3');
  await expect(message).toContainText("I can't get to it this week");
  await expect(message.locator('.sift-ghost')).toHaveCount(0);
  await page.keyboard.press('Meta+Enter');
  await expect(page.getByText('Fill in [date] first')).toBeVisible();
  expect((await tasks(page)).filter((t) => t.kind === 'replies')).toHaveLength(1);
});

test('a message can be read in another language', async ({ page }) => {
  await openConnected(page);
  await page.locator('[role=option]').nth(1).click();
  await page.locator('[data-testid^="message-actions-"]').first().click();
  await page.getByRole('menuitem', { name: /Translate to/ }).click();
  const translation = page.getByRole('region', { name: 'Translation' });
  await expect(translation).toContainText('the translated message');
  await translation.getByRole('button', { name: 'Show original' }).click();
  await expect(translation).toHaveCount(0);
});

test('Settings: a described style can be undone, and a rule comes from a sentence', async ({ page }) => {
  await openConnected(page);
  await page.keyboard.press('Meta+,');
  const dialog = page.getByRole('dialog', { name: 'Settings' });
  await dialog.getByRole('button', { name: 'AI', exact: true }).click();
  await dialog.getByRole('button', { name: 'Describe it from my sent mail' }).click();
  const style = dialog.getByRole('textbox', { name: /^How you write/ });
  await expect(style).toHaveValue(/sign off with just my name\.$/);
  await dialog.getByRole('button', { name: 'Undo' }).click();
  await expect(style).toHaveValue('');

  await dialog.getByRole('button', { name: 'Rules', exact: true }).click();
  const wish = dialog.getByLabel('Describe a rule').first();
  await wish.fill('hide what is not important');
  await wish.press('Enter');
  await expect(dialog.getByRole('alert')).toContainText('It isn’t clear which mail that is.');
  await wish.fill('file receipts and skip the inbox');
  await wish.press('Enter');
  await expect(dialog.getByLabel('Name', { exact: true })).toHaveValue('File receipts');
  await expect(dialog.getByLabel('with a subject that has')).toHaveValue('receipt');
  await expect(dialog.getByLabel('Label', { exact: true })).not.toHaveValue('');
  await dialog.getByRole('button', { name: 'Save for later' }).click();
  await expect(dialog.getByText('File receipts')).toBeVisible();
});

test('connecting an AI sends no mail by itself', async ({ page }) => {
  await page.goto('/e2e/fixture/index.e2e.html');
  await page.locator('[role=option]').first().waitFor();
  await page.keyboard.press('g');
  await page.keyboard.press('c');
  await page.getByRole('button', { name: 'Connect', exact: true }).first().click();
  await expect(page.getByRole('button', { name: 'Choose what it does' })).toBeVisible();
  await page.waitForTimeout(300);
  expect(await tasks(page)).toHaveLength(0);
  // With nothing prepared, the same key catches up on what is unread.
  await page.keyboard.press('g');
  await page.keyboard.press('c');
  await expect(page.getByRole('heading', { name: 'Waiting for your reply' })).toBeVisible();
});

test('Settings: other AI apps are off until allowed, then get a command to copy', async ({ page }) => {
  await page.goto('/e2e/fixture/index.e2e.html');
  await page.locator('[role=option]').first().waitFor();
  await page.keyboard.press('Meta+,');
  const dialog = page.getByRole('dialog', { name: 'Settings' });
  await dialog.getByRole('button', { name: 'AI', exact: true }).click();
  // Nothing is connected in Sift, and accounts can still be kept out.
  await expect(dialog.getByRole('switch', { name: /^Use AI with/ }).first()).toBeChecked();
  const allow = dialog.getByRole('switch', { name: 'Let other AI apps use Sift' });
  await expect(allow).not.toBeChecked();
  await expect(dialog.getByText('claude mcp add')).toHaveCount(0);
  await allow.click();
  await expect(dialog.getByText(/^claude mcp add --scope user sift -- ".*sift\.exe" mcp$/)).toBeVisible();
  await expect(dialog.getByText(/^Last used by Claude Code/)).toBeVisible();
  await allow.click();
  await expect(dialog.getByText('claude mcp add')).toHaveCount(0);
});

const say = async (page: Page, wish: string) => {
  await page.keyboard.press('Meta+k');
  await page.getByPlaceholder('Search, ask, or say what to do').fill(wish);
  await page.keyboard.press('Enter');
};

test('a sentence shows what it will change, does it, and one key takes it back', async ({ page }) => {
  await openConnected(page);
  const inbox = page.locator('[role=option]');
  const third = await inbox.nth(2).innerText();
  await say(page, 'mark old newsletters read and archive them');
  const rows = page.getByRole('list', { name: 'What will change' }).getByRole('listitem');
  await expect(rows).toHaveCount(7);
  await expect(rows.last()).toHaveText('and 1 more');
  // Seeing it changes nothing. (Opening mail marked it as read before.)
  const acted = () => page.evaluate(() => window.__siftFixture!.control.callCount('threads_action'));
  const before = await acted();
  await page.waitForTimeout(300);
  expect(await acted()).toBe(before);
  await expect(
    page.getByRole('option', { name: /^Mark 7 conversations as read and archive them/ }),
  ).toBeVisible();
  await page.keyboard.press('Enter');
  await expect(page.getByText('Marked 7 conversations as read and archived them')).toBeVisible();
  await expect.poll(() => inbox.nth(2).innerText()).not.toBe(third);
  await page.keyboard.press('z');
  await expect
    .poll(() => page.evaluate(() => window.__siftFixture!.control.callCount('action_undo')))
    .toBe(1);
  await expect.poll(async () => (await inbox.nth(2).innerText()).split('\n')[0]).toBe(third.split('\n')[0]);
});

test('a sentence can also write, find, ask, or match nothing', async ({ page }) => {
  await openConnected(page);
  await say(page, 'archive nothing at all');
  await expect(page.getByText('No mail matches that')).toBeVisible();
  // Typing again starts over.
  await page.getByPlaceholder('Search, ask, or say what to do').fill('settings');
  await expect(page.getByText('No mail matches that')).toHaveCount(0);
  await page.keyboard.press('Escape');

  await say(page, 'photos with a file attached');
  await expect(page.getByLabel('Search', { exact: true })).toHaveValue('has:attachment');

  await say(page, 'who still owes me money');
  await expect(page.getByRole('region', { name: 'Answer' })).toBeVisible();

  await say(page, 'tell jonas friday works');
  const message = page.locator('.sift-editor .ProseMirror');
  await expect(message).toContainText('Friday works for me');
  await expect(message.locator('.sift-ghost')).toHaveCount(0);
  await expect(page.getByLabel('Subject')).toHaveValue('Friday');
  expect((await tasks(page)).at(-1)).toMatchObject({ kind: 'draft', wish: 'Friday works' });
});

test('what is typed right after opening the command line is never lost', async ({ page }) => {
  await page.goto('/e2e/fixture/index.e2e.html?ai=1');
  await page.locator('[role=option]').first().waitFor();
  // Before its code has loaded, and again once it is there.
  for (const words of ['settings', 'archive']) {
    await page.keyboard.press('Meta+k');
    await page.keyboard.type(words);
    await expect(page.getByPlaceholder(/^(Search, ask|Type a command)/)).toHaveValue(words);
    await page.keyboard.press('Escape');
  }
});
