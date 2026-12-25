import { expect, test } from '@playwright/test';

const PAGES = ['/', '/download', '/faq', '/privacy', '/changelog', '/shortcuts'];

for (const width of [320, 390, 768, 1440]) {
  test(`every page fits ${width}px and loads without errors`, async ({ page }) => {
    const errors: string[] = [];
    page.on('pageerror', (e) => errors.push(e.message));
    await page.setViewportSize({ width, height: 900 });
    for (const path of PAGES) {
      await page.goto(path);
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), path).toBe(true);
      await expect(page.locator('#github-nav')).toBeVisible();
      await expect(page.locator('h1')).toHaveCount(1);
    }
    expect(errors).toEqual([]);
  });
}

test('the snooze demo runs the app’s parser', async ({ page }) => {
  await page.goto('/');
  await page.fill('#snooze-when', 'tomorrow 3pm');
  await expect(page.locator('#snooze-out')).toHaveText(/^Tomorrow, 3:00/);
  await page.fill('#snooze-when', 'whenever');
  await expect(page.locator('#snooze-out')).toHaveText(/rephrase/);
});

test('downloads work without JavaScript', async ({ browser, baseURL }) => {
  const context = await browser.newContext({ javaScriptEnabled: false, baseURL });
  const page = await context.newPage();
  await page.goto('/download');
  for (const platform of ['macos', 'windows', 'linux']) {
    await expect(page.locator(`[data-platform=${platform}] a`).first()).toHaveAttribute('href', /github\.com/);
  }
  await context.close();
});
