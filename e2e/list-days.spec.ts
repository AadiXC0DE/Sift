import { expect, test } from './fixture/test';
import {
  listScroller,
  listScrollTop,
  pressList,
  scrollListTo,
  sidebarView,
  topVisibleRowId,
} from './fixture/helpers';

const DEMO = '/e2e/fixture/index.e2e.html?scenario=demo&ai=1&ready=1&platform=windows';

test('lists by time have a heading for each day, and the switch takes them away', async ({ page, app }) => {
  await app.gotoApp();
  await app.ready();
  const headings = page.locator('.sift-list-heading');
  await expect(headings.first()).toBeVisible();
  const words = await headings.allTextContents();
  expect(new Set(words).size).toBe(words.length);
  // They are not rows: nothing but options is in the list for a screen reader.
  await expect(page.getByRole('listbox').getByRole('heading')).toHaveCount(0);

  // The row under a heading is where its place in the list says.
  const first = page.getByRole('option').first();
  const box = (await first.boundingBox())!;
  const heading = (await headings.first().boundingBox())!;
  expect(Math.abs(heading.y + heading.height - box.y)).toBeLessThan(1);

  // Down and up again with the keys: the row in use is always in sight, and at
  // the top its heading is too.
  for (let i = 0; i < 25; i++) await pressList(page, 'j');
  const inSight = () =>
    listScroller(page).evaluate((el) => {
      const row = document.getElementById(
        el.querySelector('[role="listbox"]')!.getAttribute('aria-activedescendant')!,
      )!;
      const [a, b] = [row.getBoundingClientRect(), el.getBoundingClientRect()];
      return a.top >= b.top - 1 && a.bottom <= b.bottom + 1;
    });
  await expect.poll(inSight).toBe(true);
  for (let i = 0; i < 25; i++) await pressList(page, 'k');
  await expect.poll(() => listScrollTop(page)).toBe(0);

  // Another density keeps the row that is being looked at.
  await scrollListTo(page, 0.4);
  const top = await topVisibleRowId(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('button', { name: 'Appearance' }).click();
  await page.getByText('Comfortable', { exact: true }).click();
  await expect.poll(() => topVisibleRowId(page)).toBe(top);

  const row = page.locator('.sift-setting', { hasText: 'Group by day' });
  await row.getByRole('switch').click();
  await expect(headings).toHaveCount(0);
});

test('snoozed mail says when it comes back, soonest first', async ({ page }) => {
  await page.goto(DEMO);
  await page.getByRole('option').first().waitFor();
  await sidebarView(page, 'Snoozed');
  const wakes = page.locator('.sift-row-wake');
  await expect(wakes).toHaveCount(2);
  await expect(wakes.first()).toContainText(/^Comes back (Today|Tomorrow) /);
  await expect(page.locator('.sift-list-heading')).toHaveCount(0);
});

test('a label keeps the color it is given, in the sidebar and on its mail', async ({ page }) => {
  await page.goto(DEMO);
  await page.getByRole('option').first().waitFor();
  const label = page.locator('[data-label-name]').first();
  const name = (await label.getAttribute('data-label-name'))!;
  await label.hover();
  await page.getByRole('button', { name: `Actions for label ${name}`, exact: true }).click();
  await page.getByRole('menuitem', { name: 'Color' }).click();
  await page.getByRole('menuitem', { name: 'Plum' }).click();
  const ink = (selector: string) =>
    page
      .locator(selector)
      .first()
      .evaluate((el) => getComputedStyle(el).color);
  const icon = `[data-label-name="${name}"] svg`;
  await expect.poll(() => ink(icon)).toBe('rgb(184, 69, 168)');
  await label.click();
  await expect.poll(() => ink(`[role="option"] [title="${name}"]`)).toBe('rgb(149, 44, 136)');
  await page.reload();
  await page.getByRole('option').first().waitFor();
  await expect.poll(() => ink(icon)).toBe('rgb(184, 69, 168)');
});

test('the numbers in the sidebar follow the mail and the drafts', async ({ page }) => {
  await page.goto(DEMO);
  await page.getByRole('option').first().waitFor();
  const count = (view: string) =>
    page
      .locator('nav[aria-label="Mailbox"]')
      .getByRole('button', { name: new RegExp(`^${view}`) })
      .first()
      .locator('.num');
  await expect(count('Drafts')).toHaveText('1');
  await sidebarView(page, 'Drafts');
  await expect(page.getByTestId('draft-row')).toHaveCount(1);

  await sidebarView(page, 'Inbox');
  await page.getByRole('option').first().waitFor();
  const before = Number(await count('Inbox').textContent());
  await page.getByRole('listbox').focus();
  await page.keyboard.press('Control+a');
  await page.keyboard.press('e');
  await expect
    .poll(async () => Number((await count('Inbox').allTextContents())[0] ?? 0))
    .toBeLessThan(before);
});

test('the next morning Today has become Yesterday, with nobody touching the list', async ({ page }) => {
  await page.goto(DEMO);
  const heading = page.locator('.sift-list-heading').first();
  await expect(heading).toHaveText('Today');
  await page.evaluate(() => {
    const now = Date.now() + 86_400_000;
    window.Date = class extends Date {
      constructor(...args: unknown[]) {
        super(...((args.length ? args : [now]) as [number]));
      }
      static now = () => now;
    } as DateConstructor;
    window.dispatchEvent(new Event('focus'));
  });
  await expect(heading).toHaveText('Yesterday');
});
