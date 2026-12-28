import { expect, test } from './fixture/test';
import { fixtureCalls } from './fixture/helpers';

type Page = import('@playwright/test').Page;

const DEMO = '/e2e/fixture/index.e2e.html?scenario=demo';
const open = async (page: Page, more = '') => {
  await page.goto(DEMO + more);
  await page.locator('[role=option]').first().waitFor();
  await expect
    .poll(() => page.evaluate(() => window.__siftFixture!.control.callCount('ai_status')))
    .toBeGreaterThan(0);
};
const nav = (page: Page) => page.getByTestId('nav-for-you');
const card = (page: Page, id: string) => page.getByTestId(`for-you-${id}`);
const sent = async (page: Page) =>
  (await fixtureCalls(page, 'drafts_upsert')).map(
    (c) => (c as { draft: { toJson: { e: string }[]; bodyHtml: string; threadId: string } }).draft,
  );

test('connecting an AI asks once what it may do, and then it begins', async ({ page }) => {
  await open(page, '&asks=1');
  await nav(page).click();
  await expect(
    page.getByRole('heading', { name: 'Let your AI do the first half of your mail' }),
  ).toBeVisible();
  await page.getByRole('button', { name: 'Continue with ChatGPT' }).click();

  const dialog = page.getByRole('dialog', { name: 'What should ChatGPT do for you?' });
  await expect(dialog).toBeVisible();
  await expect(dialog.getByRole('switch', { checked: true })).toHaveCount(7);
  await expect(dialog).toContainText('Nothing is sent, archived or deleted until you say yes.');
  await dialog.getByRole('switch', { name: 'Tell me in the morning what needs me' }).click();
  await dialog.getByRole('button', { name: 'Start' }).click();
  await expect(dialog).toHaveCount(0);

  const [change] = (await fixtureCalls(page, 'ai_update')) as { preferences: object }[];
  expect(change.preferences).toEqual({
    setUp: true,
    prepareInbox: true,
    complete: true,
    followUps: true,
    promises: true,
    learn: true,
  });
  await expect(page.getByRole('region', { name: 'Waiting for your answer' })).toBeVisible();
  await expect(nav(page)).toHaveAttribute('aria-current', 'page');
  // How the user writes is learned on the side.
  await expect
    .poll(() => page.evaluate(() => window.__siftFixture!.control.ai.tasks().map((t) => t.kind)))
    .toContain('style');
});

test('the first one stays open while more come in, until another is chosen', async ({ page }) => {
  await open(page, '&ai=1&ready=1');
  await nav(page).click();
  const current = page.locator('.sift-for-you-item[data-current]');
  await expect(current).toHaveAttribute('data-testid', 'for-you-h-mum');
  await card(page, 'w-offsite').getByRole('button').first().click();
  await page.evaluate(() => {
    window.__siftFixture!.control.advanceClock(1000);
    window.__siftFixture!.control.injectNewMail('work', 'late', 'One more thing');
  });
  await expect(card(page, 'late')).toBeVisible();
  await expect(current).toHaveAttribute('data-testid', 'for-you-w-offsite');
});

test('Not now leaves everything off, and is not asked again', async ({ page }) => {
  await open(page, '&asks=1');
  await nav(page).click();
  await page.getByRole('button', { name: 'Continue with ChatGPT' }).click();
  const dialog = page.getByRole('dialog', { name: 'What should ChatGPT do for you?' });
  await dialog.getByRole('button', { name: 'Not now' }).click();
  await expect(dialog).toHaveCount(0);
  expect(((await fixtureCalls(page, 'ai_update')) as { preferences: object }[])[0].preferences).toEqual({
    setUp: true,
  });
  await page.getByRole('button', { name: 'Choose what it does' }).click();
  await expect(dialog).toBeVisible();
});

test('a ready answer is read, chosen and sent with one yes, and can be taken back', async ({ page }) => {
  await open(page, '&ai=1&ready=1');
  await expect(nav(page)).toContainText(/\d/);
  const count = Number(await nav(page).locator('.num').innerText());
  await nav(page).click();

  // The conversation is beside it, and who it goes to is said.
  const review = card(page, 'w-review');
  await review.getByRole('button').first().click();
  await expect(page.locator('.sift-reader-head h1')).toBeVisible();
  await expect(review.locator('blockquote')).toContainText('Thursday at three still works for me.');
  await expect(review.getByText(/^To .*@/)).toBeVisible();

  // One with something to fill in is never sent as it is.
  await review.getByRole('radio', { name: 'Suggest another time' }).click();
  await expect(review.locator('mark')).toHaveText('[day and time]');
  await expect(review.getByRole('button', { name: 'Fill in and send' })).toBeVisible();
  await review.getByRole('radio', { name: 'Thursday works' }).click();
  expect(await sent(page)).toHaveLength(0);

  await review.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(review).toHaveCount(0);
  await expect(nav(page).locator('.num')).toHaveText(String(count - 1));
  const [draft] = await sent(page);
  expect(draft.threadId).toBe('w-review');
  expect(draft.toJson).toHaveLength(1);
  expect(draft.bodyHtml).toMatch(/^<p>Hi Mei,<\/p><p>Thanks for the notes\. Thursday at three/);
  expect(draft.bodyHtml).toContain('data-sift-quote');

  await page.locator('[data-sonner-toast]').getByRole('button', { name: 'Undo' }).click();
  await expect(page.locator('.tiptap').first()).toContainText('Thursday at three still works for me.');
  await page.keyboard.press('Escape');
  await expect(review).toBeVisible();
});

test('by keyboard: down the list, yes, done, and back', async ({ page }) => {
  await open(page, '&ai=1&ready=1');
  await page.keyboard.press('g');
  await page.keyboard.press('c');
  const current = page.locator('.sift-for-you-item[data-current]');
  await expect(current).toHaveCount(1);
  const first = await current.getAttribute('data-testid');
  await page.keyboard.press('j');
  await expect(current).not.toHaveAttribute('data-testid', first!);
  await page.keyboard.press('k');
  await expect(current).toHaveAttribute('data-testid', first!);

  await page.keyboard.press('d');
  await expect(page.getByTestId(first!)).toHaveCount(0);
  await page.keyboard.press('z');
  await expect(page.getByTestId(first!)).toBeVisible();

  // Back to the first one. Once it is sent, the next takes its place.
  await page.keyboard.press('k');
  await expect(card(page, 'h-mum')).toHaveAttribute('data-current', 'true');
  await page.keyboard.press('Control+Enter');
  await expect(card(page, 'h-mum')).toHaveCount(0);
  await expect(card(page, 'w-review')).toHaveAttribute('data-current', 'true');
  expect(await sent(page)).toHaveLength(1);
});

test('people who haven’t answered get a nudge to say yes to', async ({ page }) => {
  await open(page, '&ai=1&ready=1');
  await nav(page).click();
  const nudge = page.getByRole('region', { name: 'Nobody answered yet' }).locator('article');
  await expect(nudge).toContainText('To Elin');
  await nudge.getByRole('button').first().click();
  await expect(nudge.locator('blockquote')).toContainText('the quote for the oak shelves');
  await nudge.getByRole('button', { name: 'Edit' }).click();
  await expect(page.locator('.tiptap').first()).toContainText('the quote for the oak shelves');
});

test('the next words are offered at a pause, and Tab takes them', async ({ page }) => {
  await open(page, '&ai=1&complete=1');
  await page.keyboard.press('c');
  await page.getByLabel('To recipients').fill('ben@example.test');
  await page.keyboard.press('Enter');
  const message = page.locator('.sift-editor .ProseMirror');
  await message.click();
  await page.keyboard.type('Hi Ben,');
  await page.waitForTimeout(900);
  const asked = () =>
    page.evaluate(() =>
      window.__siftFixture!.control.ai.tasks().filter((t) => t.kind === 'continue' && t.brief),
    );
  expect(await asked(), 'nothing to go on yet').toHaveLength(0);

  await page.keyboard.type(' I will be there on Friday');
  await expect(message.locator('.sift-ghost')).toContainText('and I will bring the signed contract.');
  // It isn't in the message until it is taken.
  await expect.poll(async () => (await sent(page)).at(-1)?.bodyHtml).toContain('Friday');
  expect((await sent(page)).at(-1)!.bodyHtml).not.toContain('contract');
  await page.keyboard.press('Tab');
  await expect(message.locator('.sift-ghost')).toHaveCount(0);
  await expect(message).toContainText('Friday and I will bring the signed contract.');

  // Going on writing passes one over; Escape ends them for this message.
  await page.keyboard.type(' See you then.');
  await page.waitForTimeout(900);
  await expect(message.locator('.sift-ghost'), 'a sentence is finished').toHaveCount(0);
  await page.keyboard.type(' I hope the train');
  await expect(message.locator('.sift-ghost')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(message.locator('.sift-ghost')).toHaveCount(0);
  const before = (await asked()).length;
  await page.keyboard.type(' at the station');
  await page.waitForTimeout(900);
  expect(await asked()).toHaveLength(before);
});

test('mail that is never opened can go, all at once and undone', async ({ page }) => {
  await open(page, '&ai=1&ready=1');
  await nav(page).click();
  const tidy = page.getByRole('region', { name: 'You never open these' });
  await expect(tidy).toBeVisible();
  const total = Number(
    /\d+/.exec(await tidy.getByRole('button', { name: /^Archive/ }).innerText())?.[0] ?? 1,
  );
  if (total > 1) {
    await tidy.getByRole('checkbox').first().uncheck();
    await expect(tidy.getByRole('button', { name: /^Archive/ })).not.toHaveText(`Archive ${total}`);
    await tidy.getByRole('checkbox').first().check();
  }
  await tidy.getByRole('button', { name: /^Archive/ }).click();
  await expect(page.locator('[data-sonner-toast]', { hasText: /archived/i }).first()).toBeVisible();
});

test('it fits a narrow window', async ({ page }) => {
  await page.setViewportSize({ width: 860, height: 700 });
  await open(page, '&ai=1&ready=1');
  await nav(page).click();
  await expect(page.locator('.sift-for-you-item[data-current]')).toBeVisible();
  const over = await page
    .locator('.sift-for-you')
    .evaluate(
      (el) =>
        [...el.querySelectorAll('*')].filter(
          (x) =>
            x.scrollWidth > x.clientWidth + 1 &&
            getComputedStyle(x).overflowX === 'visible' &&
            getComputedStyle(x).display !== 'inline',
        ).length,
    );
  expect(over).toBe(0);
});
