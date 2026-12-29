import path from 'node:path';
import { createRequire } from 'node:module';
import type { Page } from '@playwright/test';
import { expect, test } from './fixture/test';
import { fixtureCalls, listScroller, sidebarView } from './fixture/helpers';

const axePath = createRequire(import.meta.url).resolve('axe-core/axe.min.js');

async function openDemo(page: Page) {
  await page.goto('/e2e/fixture/index.e2e.html?scenario=demo&ai=1&ready=1');
  await page.locator('[role=option]').first().waitFor();
  await sidebarView(page, 'All Mail');
  await row(page, 'Rail Europe Desk').waitFor();
}
const row = (page: Page, name: string) =>
  page.getByRole('option').filter({ has: page.locator('.sift-row-from', { hasText: name }) });
const logo = (page: Page, name: string) => row(page, name).first().locator('.sift-face img');
const faces = <T>(page: Page, run: 'hold' | 'arrive', domains: string[] = []): Promise<T> =>
  page.evaluate(
    ([what, which]) =>
      what === 'hold'
        ? window.__siftFixture!.control.faces.hold(which as string[])
        : window.__siftFixture!.control.faces.arrive(),
    [run, domains] as const,
  ) as Promise<T>;

test('organizations have their logo and people their initials, wherever they are named', async ({ page }) => {
  await openDemo(page);
  await expect(logo(page, 'Rail Europe Desk')).toBeVisible();
  await expect(row(page, 'Jonas Weber').first().locator('.sift-avatar')).toHaveText('JW');
  await expect(row(page, 'Jonas Weber').first().locator('.sift-face')).toHaveCount(0);

  await row(page, 'Rail Europe Desk').click();
  const head = page.locator('.sift-message-head').first();
  await expect(head.locator('.sift-face img')).toBeVisible();
  await page.getByRole('button', { name: 'About Rail Europe Desk' }).click();
  const card = page.getByRole('dialog', { name: 'About Rail Europe Desk' });
  await expect(card.locator('.sift-face img')).toBeVisible();
  // The address stays in sight: a logo proves less than it seems to.
  await expect(card).toContainText('no-reply@railtickets.example');
  await page.keyboard.press('Escape');

  await page.getByTestId('nav-for-you').click();
  const due = page.getByTestId('for-you-w-invoice');
  await expect(due.locator('.sift-face img')).toBeVisible();
  const box = (await due.locator('.sift-face').boundingBox())!;
  expect([box.width, box.height]).toEqual([28, 28]);
});

test('mail in Spam has no logo', async ({ page }) => {
  await openDemo(page);
  await sidebarView(page, 'Spam');
  await page.locator('[role=option]').first().waitFor();
  await expect(page.locator('[role=option] .sift-face')).toHaveCount(0);
});

test('all logos are asked for once, and none while scrolling', async ({ page }) => {
  await openDemo(page);
  for (let top = 0; top <= 1500; top += 300) {
    await listScroller(page).evaluate((el, y) => (el.scrollTop = y), top);
    await page.waitForTimeout(40);
    // No row stands there without its picture, or with one that is on its way.
    const missing = await page
      .locator('[role=option] .sift-face')
      .evaluateAll(
        (all) => all.filter((f) => !(f.querySelector('img') as HTMLImageElement)?.complete).length,
      );
    expect(missing).toBe(0);
  }
  const asked = await fixtureCalls(page, 'faces_known');
  expect(asked.length).toBeLessThanOrEqual(2); // React runs an effect twice while developing.
});

test('a logo that is found takes the place of the initials without moving anything', async ({ page }) => {
  await openDemo(page);
  await faces(page, 'hold', ['railtickets.example']);
  const rail = row(page, 'Rail Europe Desk').first();
  await expect(rail.locator('.sift-avatar')).toHaveText('RD');
  const before = await rail.locator('.sift-row-from').boundingBox();
  await faces(page, 'arrive');
  await expect(logo(page, 'Rail Europe Desk')).toBeVisible();
  expect(await rail.locator('.sift-row-from').boundingBox()).toEqual(before);
  // Once it is there, nothing is left beneath it.
  await expect(rail.locator('.sift-avatar')).toHaveCount(0);
});

test('switched off, all of them are gone, also after a restart', async ({ page }) => {
  await openDemo(page);
  await page.keyboard.press('Meta+,');
  const dialog = page.getByRole('dialog', { name: 'Settings' });
  await dialog.getByRole('button', { name: 'Appearance', exact: true }).click();
  await expect(dialog.getByText('Fetched from each company’s own website')).toBeVisible();
  await dialog.getByRole('switch', { name: 'Show logos' }).click();
  await page.keyboard.press('Escape');
  await expect(page.locator('.sift-face')).toHaveCount(0);
  await expect(row(page, 'Rail Europe Desk').first().locator('.sift-avatar')).toHaveText('RD');
  expect((await fixtureCalls(page, 'settings_set')).at(-1)).toEqual({ patch: { showLogos: false } });

  await page.reload();
  await page.locator('[role=option]').first().waitFor();
  await sidebarView(page, 'All Mail');
  await expect(row(page, 'Rail Europe Desk').first().locator('.sift-avatar')).toHaveText('RD');
});

for (const theme of ['light', 'dark'] as const)
  test(`axe finds nothing in a list with logos, ${theme}`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: theme });
    await openDemo(page);
    await row(page, 'Rail Europe Desk').click();
    await page.addScriptTag({ path: path.resolve(axePath) });
    const found = await page.evaluate(async () => {
      type Found = { violations: { id: string; nodes: { target: string[] }[] }[] };
      const { axe } = window as unknown as { axe: { run: (on: unknown, how: unknown) => Promise<Found> } };
      const result = await axe.run(document, { runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa'] } });
      return result.violations.map((v) => [v.id, v.nodes.map((n) => `${n.target.join(' ')} ${n.html} ${n.failureSummary}`)]);
    });
    expect(found).toEqual([]);
  });
