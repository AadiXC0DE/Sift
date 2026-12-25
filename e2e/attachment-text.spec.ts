import { expect, test } from './fixture/test';

type Page = import('@playwright/test').Page;

const open = async (page: Page, query = '') => {
  await page.goto(`/e2e/fixture/index.e2e.html?scenario=demo${query}`);
  await page.locator('[role=option]').first().waitFor();
};
const search = (page: Page) => page.getByRole('textbox', { name: 'Search' });

test('a search finds words that are only in a file and names the file', async ({ page }) => {
  await open(page);
  await search(page).fill('terminate');
  const rows = page.getByRole('listbox', { name: /Results for/ }).getByRole('option');
  await expect(rows).toHaveCount(1);
  await expect(rows).toContainText('Contract for the second phase');
  await expect(rows.locator('.sift-row-file')).toHaveText('Found in brightline-phase-2.pdf');
  await rows.click();
  await expect(page.getByRole('heading', { name: 'Contract for the second phase' })).toBeVisible();

  // The message itself says this one, so its own words are shown.
  await search(page).fill('countersign');
  await expect(rows).toContainText('Here is the signed contract');
  await expect(rows.locator('.sift-row-file')).toHaveCount(0);
});

test('the file name stays inside a narrow window', async ({ page }) => {
  await page.setViewportSize({ width: 860, height: 620 });
  await open(page);
  await search(page).fill('terminate');
  const row = page.getByRole('listbox', { name: /Results for/ }).getByRole('option');
  const name = row.locator('.sift-row-file > span').last();
  await expect(name).toHaveText('brightline-phase-2.pdf');
  // All of it can be read, next to the subject and inside the row.
  expect(await name.evaluate((e) => e.scrollWidth <= e.clientWidth)).toBe(true);
  const [outer, subject, file] = await Promise.all(
    [row, row.locator('.sift-row-text'), row.locator('.sift-row-file')].map((l) => l.boundingBox()),
  );
  expect(subject!.x + subject!.width).toBeLessThanOrEqual(file!.x);
  expect(file!.x + file!.width).toBeLessThanOrEqual(outer!.x + outer!.width);
});

test('an answer from a file names it and opens its message', async ({ page }) => {
  await open(page, '&ai=1');
  await expect
    .poll(() => page.evaluate(() => window.__siftFixture!.control.callCount('ai_status')))
    .toBeGreaterThan(0);
  await page.keyboard.press('Meta+j');
  await page.getByLabel('Question').fill('how can we terminate the contract?');
  await page.keyboard.press('Enter');
  const source = page.locator('.sift-ai-rows button');
  await expect(source).toHaveCount(1);
  await expect(source).toContainText('brightline-phase-2.pdf in Contract for the second phase');
  await expect(
    page.getByRole('button', { name: 'Open message 2, from Jonas Weber, with brightline-phase-2.pdf' }),
  ).toBeVisible();
  await source.click();
  await expect(page.getByRole('heading', { name: 'Contract for the second phase' })).toBeVisible();
});

for (const scheme of ['light', 'dark'] as const) {
  test(`screenshots, ${scheme}`, async ({ page }) => {
    test.skip(!process.env.SIFT_SHOTS, 'only for looking at');
    await page.emulateMedia({ colorScheme: scheme });
    await page.setViewportSize({ width: 860, height: 620 });
    await open(page, '&ai=1');
    await search(page).fill('terminate');
    await page.locator('.sift-row-file').waitFor();
    await page.screenshot({ path: `${process.env.SIFT_SHOTS}/search-${scheme}.png` });
    await search(page).fill('');
    await page.keyboard.press('Escape');
    await page.keyboard.press('Meta+j');
    await page.getByLabel('Question').fill('how can we terminate the contract?');
    await page.keyboard.press('Enter');
    await page.locator('.sift-ai-rows button').waitFor();
    await page.screenshot({ path: `${process.env.SIFT_SHOTS}/ask-${scheme}.png` });
  });
}
