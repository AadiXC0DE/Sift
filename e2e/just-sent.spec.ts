import type { Page } from '@playwright/test';
import { expect, test } from './fixture/test';
import { drafts, fixtureCalls, outbox, pressList, sidebarView } from './fixture/helpers';

const send = async (page: Page, subject: string) => {
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
  await page.keyboard.press('c');
  await page.getByLabel('To recipients').fill('bob@example.test');
  await page.keyboard.press('Enter');
  await page.getByLabel('Subject').fill(subject);
  await page.locator('.tiptap').first().click();
  await page.keyboard.type('Hello Bob, the numbers are in.');
  await page.keyboard.press('Control+Enter');
  await expect(page.getByLabel('To recipients')).toHaveCount(0);
  return (await outbox(page))[0].op_id;
};
const control = (page: Page, what: 'inflight' | 'done', opId: number) =>
  page.evaluate(([id, state]) => window.__siftFixture!.control.setOpState(id, state), [opId, what] as const);
const arrive = (page: Page, opId: number) =>
  page.evaluate((id) => window.__siftFixture!.control.fileSentCopy(id), opId);

test('a message is in Sent as soon as it is sent, and stays there when Gmail has it', async ({
  page,
  app,
}) => {
  await app.gotoApp();
  await sidebarView(page, 'Sent');
  const opId = await send(page, 'Numbers for March');

  const row = page.getByRole('group', { name: 'Just sent' });
  await expect(row).toContainText('To bob');
  await expect(row).toContainText('Numbers for March');
  await expect(row).toContainText('Sending…');

  await row.getByRole('button', { name: 'Open Numbers for March' }).click();
  await expect(page.getByRole('heading', { name: 'Numbers for March' })).toBeVisible();
  await expect(page.frameLocator('iframe[title="Email"]').getByText('the numbers are in')).toBeVisible();

  await control(page, 'done', opId);
  await expect(row).toContainText('Just now');
  await expect(row.getByRole('button', { name: 'Undo' })).toHaveCount(0);
  await expect(page.locator('[data-sonner-toast]', { hasText: /^Sent/ }).first()).toBeVisible();

  // Gmail's copy takes its place, in the list and in the reader.
  const thread = await arrive(page, opId);
  await expect(row).toHaveCount(0);
  await expect(app.row(thread)).toContainText('To bob');
  await expect(page.getByRole('heading', { name: 'Numbers for March' })).toBeVisible();
  await expect(page.getByTestId(`msg-sent-${opId}-m`)).toHaveAttribute('aria-expanded', 'true');
});

test('Undo in the row brings the message back to write on', async ({ page, app }) => {
  await app.gotoApp();
  await sidebarView(page, 'Sent');
  await send(page, 'Too soon');
  await page.getByRole('group', { name: 'Just sent' }).getByRole('button', { name: 'Undo' }).click();
  await expect(page.getByLabel('Subject')).toHaveValue('Too soon');
  await expect(page.getByRole('group', { name: 'Just sent' })).toHaveCount(0);
});

test('an answer stands in its conversation at once', async ({ page, app }) => {
  await app.gotoApp();
  await app.ready();
  await pressList(page, 'r');
  await page.locator('.tiptap').first().click();
  await page.keyboard.type('Yes, Thursday works.');
  await page.keyboard.press('Control+Enter');
  const opId = (await outbox(page))[0].op_id;
  const mine = page.locator('[data-testid^="sent-"]');
  await expect(mine).toContainText('Sending…');
  await expect(mine.frameLocator('iframe').getByText('Yes, Thursday works.')).toBeVisible();
  await control(page, 'done', opId);
  await arrive(page, opId);
  await expect(mine).toHaveCount(0);
  await expect(page.getByTestId(`msg-sent-${opId}-m`)).toHaveAttribute('aria-expanded', 'true');
});

test('opening Reply and closing it leaves no draft', async ({ page, app }) => {
  await app.gotoApp();
  await app.ready();
  await pressList(page, 'r');
  await expect(page.locator('.tiptap[contenteditable="true"]')).toBeVisible();
  await page.waitForTimeout(500);
  await page.keyboard.press('Escape');
  await expect(page.getByLabel('To recipients')).toHaveCount(0);
  await page.waitForTimeout(400);
  expect(await drafts(page)).toHaveLength(0);
  expect(await fixtureCalls(page, 'drafts_upsert')).toHaveLength(0);
});

test('a draft in a conversation looks like one and can be continued or discarded', async ({ page, app }) => {
  await app.gotoApp();
  await app.ready();
  const messages = page.locator('[data-testid^="msg-"]');
  const before = await messages.count();
  await pressList(page, 'r');
  await page.locator('.tiptap').first().click();
  await page.keyboard.type('Half an answer');
  await page.keyboard.press('Escape');
  await expect(page.getByLabel('To recipients')).toHaveCount(0);

  const [draft] = await drafts(page);
  await page.evaluate(
    (d) => window.__siftFixture!.control.injectGmailDraft(d.accountId, d.threadId!, 'gmail-draft'),
    draft,
  );
  const card = page.getByTestId(`draft-${draft.localId}`);
  await expect(card).toContainText('Draft');
  await expect(card).toContainText('Half an answer');
  // Gmail's copy of it is no message of the conversation.
  await expect(messages).toHaveCount(before);

  await card.getByRole('button', { name: /Half an answer/ }).click();
  await expect(page.locator('.tiptap').first()).toContainText('Half an answer');
  await page.keyboard.press('Escape');
  await card.getByRole('button', { name: 'Discard draft' }).click();
  await expect(card).toHaveCount(0);
  expect(await drafts(page)).toHaveLength(0);
});

test('mail that arrives is seen by whoever is at the top of the list, and moves nobody else', async ({
  page,
  app,
}) => {
  await app.gotoApp();
  await app.ready();
  const inject = (id: string) =>
    page.evaluate((name) => {
      const { ids, control } = window.__siftFixture!;
      control.injectNewMail(ids.accountA, name, `Mail ${name}`);
    }, id);
  await inject('one');
  await inject('two');
  await expect(app.row('one')).toBeInViewport({ ratio: 1 });
  await expect(app.row('two')).toBeInViewport({ ratio: 1 });

  const list = page.getByTestId('list-scroller');
  await list.evaluate((el) => (el.scrollTop = 270));
  await expect(app.row('blue-05')).toBeInViewport();
  const top = (await app.row('blue-05').boundingBox())!.y;
  await inject('three');
  await page.waitForTimeout(400);
  expect(Math.abs((await app.row('blue-05').boundingBox())!.y - top)).toBeLessThanOrEqual(1);
});

test('mail made for a wider window fits, and a forwarded message is not folded away', async ({
  page,
  app,
}) => {
  await app.gotoApp();
  await app.ready();
  const cells = '<td width="450" style="font:14px Arial">Column with words in it</td>'.repeat(2);
  const wide = `<style>table{border-collapse:collapse}</style><table width="900"><tr>${cells}</tr></table><img src="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='2000' height='1000'/%3E" width="2000" height="1000">`;
  const forward =
    '<div>Can you look at this?</div><div class="gmail_quote"><div class="gmail_attr">---------- Forwarded message ---------<br>From: Ann</div><p>The invoice is due on Friday.</p></div>';
  await page.evaluate(
    ([a, b]) => {
      const { ids, control } = window.__siftFixture!;
      control.injectNewMail(ids.accountA, 'wide', 'Wide newsletter', a);
      control.injectNewMail(ids.accountA, 'fwd', 'Fwd: Invoice', b);
    },
    [wide, forward],
  );
  await app.row('wide').click();
  const frame = page.frameLocator('iframe[title="Email"]');
  await expect(frame.locator('td').first()).toBeVisible();
  const seen = () =>
    frame.locator('body').evaluate((body) => {
      const picture = body.querySelector('img')!.getBoundingClientRect();
      const table = body.querySelector('table')!.getBoundingClientRect();
      return {
        over: Math.round(table.right - innerWidth),
        shape: picture.width / picture.height,
        below: Math.round(picture.bottom - innerHeight),
      };
    });
  await expect.poll(async () => (await seen()).over).toBeLessThanOrEqual(0);
  await expect.poll(async () => (await seen()).shape).toBeCloseTo(2, 1);
  await expect.poll(async () => (await seen()).below).toBeLessThanOrEqual(0);

  await app.row('fwd').click();
  await expect(frame.getByText('The invoice is due on Friday.')).toBeVisible();
  await expect(frame.getByText('Show quoted text')).toHaveCount(0);
});
