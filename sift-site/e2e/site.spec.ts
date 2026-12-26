import { expect, test } from '@playwright/test';

const PAGES = [
  '/',
  '/download',
  '/faq',
  '/privacy',
  '/changelog',
  '/shortcuts',
  '/compare',
  '/connect',
  '/404',
];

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
    await expect(page.locator(`[data-platform=${platform}] a`).first()).toHaveAttribute(
      'href',
      /github\.com/,
    );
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
  const picture = page.locator('.yours-shot .on-light');
  await expect(picture).toHaveAttribute('src', '/theme-gruvbox-light.webp');
  await expect.poll(() => picture.evaluate((i: HTMLImageElement) => i.naturalWidth)).toBeGreaterThan(0);
  await page.emulateMedia({ colorScheme: 'dark' });
  await expect.poll(background).toBe('rgb(40, 40, 40)');
  await page.emulateMedia({ colorScheme: 'light' });
  await page.getByRole('button', { name: 'Sift', exact: true }).click();
  await expect.poll(background).toBe(own);
});

test('the app runs in the page, can be used and shown around, and takes on a theme', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto('/');
  await expect(page.locator('.plays')).toHaveAttribute('data-live', '');
  const app = page.frameLocator('.window iframe');
  await expect(app.getByText('Countersign the signed contract this week', { exact: false })).toBeVisible();
  const play = async (name: string) => {
    await page.click(`[data-play=${name}]`);
    await expect(page.locator(`[data-play=${name}]`)).toHaveAttribute('data-playing', '');
  };
  const done = (name: string) =>
    expect(page.locator(`[data-play=${name}]`)).not.toHaveAttribute('data-playing', '', { timeout: 20000 });
  await play('reply');
  await done('reply');
  await expect(app.locator('.ProseMirror')).toContainText('budget');
  // A second one starts over; the first doesn't interfere.
  await play('do');
  await play('ask');
  await done('ask');
  await expect(app.getByText('It can miss things')).toBeVisible();
  await play('meet');
  await done('meet');
  await expect(app.locator('.sift-cite').first()).toBeVisible();
  await page.click('[data-theme-name=Nord]');
  await expect
    .poll(() => app.locator('html').evaluate((e) => getComputedStyle(e).getPropertyValue('--n0').trim()))
    .toBe(
      await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue('--bg').trim()),
    );
});

test('a small screen gets pictures and never loads the app', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const asked: string[] = [];
  page.on('request', (r) => asked.push(r.url()));
  await page.goto('/', { waitUntil: 'networkidle' });
  expect(asked.filter((u) => u.includes('/demo/'))).toEqual([]);
  // The pile keeps off the words above it.
  await page.waitForTimeout(2500);
  const [slips, words] = await page.evaluate(() => [
    Math.min(
      ...[...document.querySelectorAll<HTMLElement>('.slip')]
        .filter((s) => getComputedStyle(s).visibility === 'visible')
        .map((s) => s.getBoundingClientRect().top),
    ),
    document.querySelector('.hero-side')!.getBoundingClientRect().bottom,
  ]);
  expect(slips).toBeGreaterThan(words - 4);
});

test('Tab takes the reply, and an open gap is not sent', async ({ page }) => {
  await page.goto('/');
  const letter = page.locator('#letter');
  const says = page.locator('#letter-says');
  await letter.focus();
  await page.keyboard.press('Tab');
  await expect(page.locator('#gap')).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(says).toContainText('won’t send this');
  await page.locator('#gap').fill('Thursday');
  await expect(says).toHaveText('Ready when you are.');
  await page.keyboard.press('Enter');
  await expect(says).toContainText('Sent');
  await expect(page.locator('#gap')).toHaveValue('[date]');
});

test('what each message wants can be compared with what was sent', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/');
  const flip = page.locator('.flip');
  await expect(flip).toHaveAttribute('aria-pressed', 'true');
  await flip.click();
  await expect(flip).toHaveText('As it was sent');
  await expect(page.locator('.need ol')).not.toHaveAttribute('data-sifted', '');
});

test('the shortcuts page answers to keys', async ({ page }) => {
  await page.goto('/shortcuts');
  await page.keyboard.press('e');
  await expect(page.locator('[data-hit]')).toHaveCount(1);
  await expect(page.locator('[data-hit]')).toContainText('Archive');
  await page.keyboard.press('g');
  await page.keyboard.press('i');
  await expect(page.locator('[data-hit]')).toContainText(/inbox/i);
});

test('search engines and language models get what they need', async ({ page, request }) => {
  const titles = new Set<string>();
  for (const path of PAGES.filter((p) => p !== '/404')) {
    await page.goto(path);
    titles.add(await page.title());
    const words = (await page.locator('meta[name=description]').getAttribute('content')) ?? '';
    expect(words.length, path).toBeGreaterThan(70);
    expect(words.length, path).toBeLessThan(200);
    const image = await page.locator('meta[property="og:image"]').getAttribute('content');
    expect((await request.get(new URL(image!).pathname)).ok(), path).toBe(true);
    for (const text of await page.locator('script[type="application/ld+json"]').allTextContents())
      JSON.parse(text);
  }
  expect(titles.size).toBe(PAGES.length - 1);
  expect(await (await request.get('/llms-full.txt')).text()).toContain('Why does Sift need an app password?');
  const map = await (await request.get('/sitemap-0.xml')).text();
  expect(map).toContain('/connect');
  expect(map).not.toMatch(/demo|404|benchmarks/);
});
