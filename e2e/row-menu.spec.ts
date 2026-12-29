import { expect, test } from './fixture/test';
import { persistedThread } from './fixture/helpers';

test('the menu key opens the menu of the row in use, and Escape gives the keys back', async ({
  page,
  app,
  browserName,
}) => {
  // A Mac has no such key, and Playwright's WebKit sends no event for it.
  test.skip(browserName === 'webkit');
  await app.gotoApp();
  await app.ready();
  await app.row('blue-01').click();
  await page.keyboard.press('j');
  await page.keyboard.press('Shift+F10');
  await expect(page.getByRole('menu')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('menu')).toHaveCount(0);
  const list = page.getByRole('listbox');
  const before = await list.getAttribute('aria-activedescendant');
  await page.keyboard.press('j');
  await expect(list).not.toHaveAttribute('aria-activedescendant', before!);
});

test('a right click works on that row, not on the conversation that is open', async ({ page, app }) => {
  await app.gotoApp();
  await app.row('blue-01').click();
  await app.row('blue-02').click({ button: 'right' });
  await page.getByRole('menuitem', { name: /^Archive/ }).click();
  await expect.poll(async () => (await persistedThread(page, 'blue-02')).labelIds).not.toContain('INBOX');
  expect((await persistedThread(page, 'blue-01')).labelIds).toContain('INBOX');
});

test('the answer buttons keep their words on one line in a narrow window', async ({ page, app }) => {
  await page.setViewportSize({ width: 860, height: 640 });
  await app.gotoApp();
  await app.row('blue-01').click();
  const all = page.locator('.sift-reply-bar').getByRole('button', { name: 'Reply all' });
  await expect(all).toBeVisible();
  const one = page.locator('.sift-reply-bar').getByRole('button', { name: 'Reply', exact: true });
  const height = (b: typeof all) => b.evaluate((e) => e.scrollHeight);
  expect(await height(all)).toBe(await height(one));
  expect(await all.evaluate((e) => getComputedStyle(e).whiteSpace)).toBe('nowrap');
});
