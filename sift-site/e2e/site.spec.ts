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

test('a theme colors the page, follows light and dark, and Sift’s own comes back', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'light' });
  await page.goto('/');
  const background = () => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
  const own = await background();
  await page.getByRole('button', { name: 'Gruvbox' }).click();
  await expect.poll(background).toBe('rgb(251, 241, 199)');
  const picture = page.locator('.yours .shot-light');
  await expect(picture).toHaveAttribute('src', '/theme-gruvbox-light.webp');
  await expect.poll(() => picture.evaluate((i: HTMLImageElement) => i.naturalWidth)).toBeGreaterThan(0);
  await page.emulateMedia({ colorScheme: 'dark' });
  await expect.poll(background).toBe('rgb(40, 40, 40)');
  await page.emulateMedia({ colorScheme: 'light' });
  await page.getByRole('button', { name: 'Sift', exact: true }).click();
  await expect.poll(background).toBe(own);
});
