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
  // It shows its dark side first, and so does the page.
  await page.getByRole('button', { name: 'Gruvbox' }).click();
  await expect.poll(background).toBe('rgb(40, 40, 40)');
  await page.click('#theme-toggle');
  await expect.poll(background).toBe('rgb(251, 241, 199)');
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await page.click('#theme-toggle');
  await expect.poll(background).toBe('rgb(40, 40, 40)');
  await page.click('#theme-toggle');
  await page.getByRole('button', { name: 'Sift', exact: true }).click();
  await expect.poll(background).toBe(own);
});

test('the app runs in the page, can be used and shown around, and takes on a theme', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto('/');
  await expect(page.locator('.window')).toHaveAttribute('data-ready', '', { timeout: 15000 });
  const app = page.frameLocator('.window iframe');
  await expect(app.getByText('Countersign the signed contract this week', { exact: false })).toBeVisible();
  const play = async (name: string) => {
    await page.click(`[data-play=${name}]`);
    await expect(page.locator(`[data-play=${name}]`)).toHaveAttribute('data-playing', '');
  };
  const done = (name: string) =>
    expect(page.locator(`[data-play=${name}]`)).not.toHaveAttribute('data-playing', '', { timeout: 20000 });
  // Also twice: what was sent is gone the second time.
  for (let i = 0; i < 2; i++) {
    await play('yes');
    await done('yes');
    await expect(app.locator('[data-testid="for-you-w-review"]')).toHaveCount(0);
  }
  await expect(app.locator('[data-testid="for-you-h-mum"]')).toHaveCount(0);
  // A second one starts over; the first doesn't interfere.
  await play('do');
  await play('ask');
  await done('ask');
  await expect(app.getByText('added up by Sift')).toBeVisible();
  await play('meet');
  await done('meet');
  await expect(app.locator('.sift-cite').first()).toBeVisible();
  await page.click('[data-theme-name=Nord]');
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await expect
    .poll(() => app.locator('html').evaluate((e) => getComputedStyle(e).getPropertyValue('--n0').trim()))
    .toBe(
      await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue('--bg').trim()),
    );
});

test('what is in a message ends up on its card, and a sum follows its lines', async ({ page }) => {
  await page.goto('/');
  const picks = page.locator('.picks');
  await picks.scrollIntoViewIfNeeded();
  await picks.getByRole('button', { name: 'A flight' }).click();
  const card = picks.locator('article:not([hidden]) .picks-card');
  await expect(card).toContainText('K7PWQX');
  await expect(picks.locator('.picks-flying')).toHaveCount(0);
  for (const part of await card.locator('[data-part]').all()) await expect(part).toHaveCSS('opacity', '1');

  const paid = page.locator('.paid');
  await expect(paid.locator('output')).toHaveText('€2,637.50');
  await paid.getByRole('button', { name: /^Brochure/ }).click();
  await expect(paid.locator('output')).toHaveText('€6,537.50');
  await paid.getByRole('button', { name: /^Posters/ }).click();
  await expect(paid.locator('output')).toHaveText('€4,697.50');
});

test('the sun decides what the day still holds', async ({ page }) => {
  await page.goto('/');
  const day = page.locator('.day');
  await day.scrollIntoViewIfNeeded();
  const sun = day.getByRole('slider', { name: 'Time of day' });
  await sun.fill('480');
  await expect(day.locator('time')).toHaveText('8:00');
  await expect(day.getByText('Morning round')).toBeVisible();
  await expect(day.getByText('Priya Raman')).toBeVisible();
  await expect(day.getByText('Nobody')).toBeHidden();
  await sun.fill('1110');
  await expect(day.getByText('Morning round')).toBeHidden();
  await expect(day.getByText('Choir')).toBeVisible();
  await expect(day.getByText('Nobody')).toBeVisible();
  // Every press of a key says another time.
  await sun.press('ArrowRight');
  await expect(day.locator('time')).toHaveText('18:35');
  await sun.press('ArrowRight');
  await expect(day.locator('time')).toHaveText('18:40');
});

test('a small screen gets pictures and never loads the app', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const asked: string[] = [];
  page.on('request', (r) => asked.push(r.url()));
  await page.goto('/', { waitUntil: 'networkidle' });
  expect(asked.filter((u) => u.includes('/demo/'))).toEqual([]);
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

for (const width of [390, 1024, 1440, 1920]) {
  test(`the mail that falls keeps off the words at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await page.goto('/');
    const lying = () =>
      page.evaluate(() => {
        const words = [...document.querySelectorAll('.hero-side p, [data-get]')].map((e) =>
          e.getBoundingClientRect(),
        );
        const slips = [...document.querySelectorAll<HTMLElement>('.sky .slip')].filter(
          (s) => s.style.visibility === 'visible',
        );
        const on = slips.filter((s) => {
          const a = s.getBoundingClientRect();
          return words.some(
            (b) => a.left < b.right && a.right > b.left && a.top < b.bottom - 2 && a.bottom > b.top,
          );
        });
        return { slips: slips.length, on: on.length };
      });
    await expect.poll(async () => (await lying()).slips).toBeGreaterThan(3);
    await page.waitForTimeout(5000);
    await expect.poll(async () => (await lying()).on).toBe(0);
    expect((await lying()).slips).toBeGreaterThan(2);
  });
}

test('the wheel is for the page until somebody clicks into the app', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto('/');
  await expect(page.locator('.window')).toHaveAttribute('data-ready', '', { timeout: 15000 });
  await page.evaluate(() =>
    scrollTo({ top: document.querySelector('.window')!.getBoundingClientRect().top + scrollY - 80 }),
  );
  await page.waitForTimeout(700);
  // Over the list of the app, which could scroll itself.
  const app = page.frameLocator('.window iframe');
  const row = (await app.getByText('Three screen changes', { exact: false }).boundingBox())!;
  await page.mouse.move(row.x + 20, row.y + 5);
  const top = () => page.evaluate(() => scrollY);
  const before = await top();
  await page.mouse.wheel(0, 300);
  await expect.poll(top).toBeGreaterThan(before + 250);
  await page.mouse.wheel(0, -300);
  await expect.poll(top).toBeLessThan(before + 10);
  await page.mouse.click(row.x + 20, row.y + 5);
  await expect(app.getByRole('heading', { name: 'Notes on the booking screens' })).toBeVisible();
  await expect(page.locator('.window')).toHaveAttribute('data-used', '');
  await page.mouse.move(5, 500);
  await expect(page.locator('.window')).not.toHaveAttribute('data-used', '');
});

test('own colors go into the page, and out as a line Sift can read', async ({ page, context }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  await page.goto('/');
  await page.locator('.wells input[name=background]').fill('#102030');
  await expect
    .poll(() => page.evaluate(() => getComputedStyle(document.body).backgroundColor))
    .toBe('rgb(16, 32, 48)');
  await page.click('#copy-theme');
  await expect(page.locator('#copy-theme')).toContainText('Copied');
  expect(await page.evaluate(() => navigator.clipboard.readText())).toMatch(/^Mine light( #[0-9a-f]{6}){4}$/);
});

test('the keyboard on the page answers to the one on the desk', async ({ page }) => {
  await page.goto('/');
  await page.locator('.keyboard').scrollIntoViewIfNeeded();
  await page.locator('.card').scrollIntoViewIfNeeded();
  const from = page.locator('.card b');
  await expect(page.locator('.verb')).not.toBeEmpty();
  await page.keyboard.press('s');
  await expect(page.locator('.verb')).toHaveText('Star');
  // It stops playing by itself.
  await page.waitForTimeout(1800);
  await expect(page.locator('.verb')).toHaveText('Star');
  const first = await from.textContent();
  await page.keyboard.press('e');
  await expect(page.locator('.verb')).toHaveText('Archive');
  await expect(from).not.toHaveText(first!);
  await page.keyboard.press('z');
  await expect(from).toHaveText(first!);
});

test('nothing below the keyboard moves while its keys are shown on a phone', async ({ page }) => {
  for (const width of [320, 390]) {
    await page.setViewportSize({ width, height: 844 });
    await page.goto('/');
    const desk = page.locator('.desk');
    await desk.scrollIntoViewIfNeeded();
    const heights = new Set<number>();
    for (const key of ['e', 's', 'm', 'h', 'l', 'r', 'z', 'x']) {
      await page.keyboard.press(key);
      await page.waitForTimeout(80);
      heights.add(await desk.evaluate((el) => el.offsetHeight));
    }
    expect([...heights], `${width}px`).toHaveLength(1);
  }
});

test('mail drops into the tab it fits, and another description starts anew', async ({ page }) => {
  await page.goto('/');
  await page.locator('.tray').scrollIntoViewIfNeeded();
  await expect(page.locator('.tray li').first()).toContainText(/seed rounds|invest/);
  await page.getByRole('button', { name: 'Bills I still have to pay' }).click();
  await expect(page.locator('.tray b').first()).toHaveText('To pay');
  await expect(page.locator('.tray li').first()).toContainText('due');
});

test('nothing moves for those who asked for that, and all of it is there', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/');
  await expect(page.locator('.need ol')).toHaveAttribute('data-sifted', '');
  await expect(page.locator('.tray li')).toHaveCount(2);
  await page.waitForTimeout(600);
  const place = () =>
    page
      .locator('.sky .slip')
      .first()
      .evaluate((e) => e.style.transform);
  const at = await place();
  expect(at).toContain('translate');
  await page.waitForTimeout(400);
  expect(await place()).toBe(at);
});

test('the app that loads doesn’t pull the page to itself', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/');
  await page.evaluate(() =>
    scrollTo({
      top: document.querySelector('.board')!.getBoundingClientRect().top + scrollY,
      behavior: 'instant',
    }),
  );
  const at = await page.evaluate(() => scrollY);
  await expect(page.locator('.window')).toHaveAttribute('data-ready', '', { timeout: 15000 });
  await page.waitForTimeout(2500);
  expect(await page.evaluate(() => [scrollY, document.activeElement!.tagName])).toEqual([at, 'BODY']);
});

for (const o of [
  { name: 'light', width: 1440 },
  { name: 'dark', width: 1440, colorScheme: 'dark' as const },
  { name: 'dark chosen before', width: 1440, stored: 'dark' },
  { name: 'a narrow window', width: 1000 },
  { name: 'a phone', width: 390 },
]) {
  test(`nothing jumps or changes while the page loads: ${o.name}`, async ({ browser, baseURL }) => {
    const context = await browser.newContext({
      baseURL,
      viewport: { width: o.width, height: 900 },
      colorScheme: o.colorScheme ?? 'light',
    });
    if (o.stored) await context.addInitScript((t) => localStorage.setItem('sift-theme', t), o.stored);
    await context.addInitScript(() => {
      const shifts: number[] = [];
      Object.assign(window, { shifts });
      new PerformanceObserver((l) =>
        l.getEntries().forEach((e) => shifts.push((e as PerformanceEntry & { value: number }).value)),
      ).observe({
        type: 'layout-shift',
        buffered: true,
      });
    });
    const page = await context.newPage();
    // Slow fonts and pictures bring out what a fast computer hides.
    await page.route(/\.(woff2|webp)$/, async (route) => {
      await new Promise((r) => setTimeout(r, 400));
      await route.continue();
    });
    const pictures: string[] = [];
    page.on('request', (r) => /(ai-inbox|hero-phone)/.test(r.url()) && pictures.push(r.url()));
    await page.goto('/');
    // Not before it is complete.
    expect(
      await page
        .locator('.window')
        .evaluate((w) => 'waits' in (w as HTMLElement).dataset || w.querySelector('img')!.complete),
    ).toBe(true);
    await page.waitForTimeout(6500);
    const dark = o.colorScheme === 'dark' || o.stored === 'dark';
    expect(await page.locator('#shot img').evaluate((i: HTMLImageElement) => i.currentSrc)).toMatch(
      dark ? /-dark\.webp$/ : /(inbox-light|hero-phone)\.webp$/,
    );
    if (!o.stored) expect(pictures).toHaveLength(1);
    expect(
      await page.evaluate(() =>
        (window as unknown as { shifts: number[] }).shifts.reduce((a, b) => a + b, 0),
      ),
    ).toBeLessThan(0.0005);
    // The app is there, and nobody sees it before they use it.
    if (o.width >= 900) await expect(page.locator('.window')).toHaveAttribute('data-ready', '');
    await expect(page.locator('.window')).not.toHaveAttribute('data-live', '');
    await context.close();
  });
}

test('the app looks like its picture when it takes its place', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto('/');
  const box = page.locator('.window');
  await expect(box).toHaveAttribute('data-ready', '', { timeout: 15000 });
  await page.evaluate(() =>
    scrollTo({
      top: document.querySelector('.stage')!.getBoundingClientRect().top + scrollY - 70,
      behavior: 'instant',
    }),
  );
  await page.waitForTimeout(1200);
  const before = await box.screenshot({ animations: 'disabled' });
  await box.evaluate((b) => ((b as HTMLElement).dataset.live = ''));
  const after = await box.screenshot({ animations: 'disabled' });
  const different = await page.evaluate(
    async ([a, b]) => {
      const read = async (data: string) => {
        const image = await createImageBitmap(await (await fetch(`data:image/png;base64,${data}`)).blob());
        const canvas = new OffscreenCanvas(image.width, image.height).getContext('2d')!;
        canvas.drawImage(image, 0, 0);
        return canvas.getImageData(0, 0, image.width, image.height).data;
      };
      const [x, y] = [await read(a), await read(b)];
      let n = 0;
      for (let i = 0; i < x.length; i += 4)
        if (Math.abs(x[i] - y[i]) + Math.abs(x[i + 1] - y[i + 1]) + Math.abs(x[i + 2] - y[i + 2]) > 150) n++;
      return n / (x.length / 4);
    },
    [before.toString('base64'), after.toString('base64')],
  );
  // The picture has twice the pixels, so its letters are a little softer. A
  // different time or a row out of place is far more than this.
  expect(different).toBeLessThan(0.012);
});

test('the first screen is blue at once, and its words come together', async ({ page }) => {
  await page.route(/\.woff2$/, async (route) => {
    // One typeface much later than the other.
    await new Promise((r) => setTimeout(r, route.request().url().includes('schibsted') ? 700 : 50));
    await route.continue();
  });
  await page.goto('/', { waitUntil: 'commit' });
  const seen: { words: number; fonts: boolean; high: boolean }[] = [];
  for (let i = 0; i < 40; i++) {
    const now = await page.evaluate(() => {
      const copy = document.querySelector('.hero-copy');
      const hero = document.querySelector('.hero');
      return copy && hero
        ? {
            words: Number(getComputedStyle(copy).opacity),
            fonts: ["600 1em 'Funnel Display'", "400 1em 'Schibsted Grotesk'"].every((f) =>
              document.fonts.check(f),
            ),
            high: hero.getBoundingClientRect().bottom >= innerHeight,
          }
        : null;
    });
    if (now) seen.push(now);
    await page.waitForTimeout(40);
  }
  expect(seen.every((s) => s.high)).toBe(true);
  expect(seen.filter((s) => s.words > 0 && !s.fonts)).toEqual([]);
  expect(seen.some((s) => s.words === 0)).toBe(true);
  expect(seen.at(-1)!.words).toBe(1);
});

test('a theme somebody points at colors its section, and the page only when it is pressed', async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/');
  await page.locator('.look').scrollIntoViewIfNeeded();
  const color = (what: string) => page.locator(what).evaluate((e) => getComputedStyle(e).backgroundColor);
  const own = await color('body');
  await page.hover('[data-theme-name=Nord]');
  await expect.poll(() => color('.yours')).toBe('rgb(46, 52, 64)');
  await expect.poll(() => color('.look')).toBe('rgb(46, 52, 64)');
  expect(await color('body')).toBe(own);
  // It stops going around by itself, and is as before when nobody points.
  await page.waitForTimeout(2200);
  expect(await color('.yours')).toBe('rgb(46, 52, 64)');
  await page.mouse.move(1430, 860);
  await expect.poll(() => color('.yours')).toBe(own);
  await page.click('[data-theme-name=Nord]');
  await expect.poll(() => color('body')).toBe('rgb(46, 52, 64)');
  await page.click('[data-theme-name=Sift]');
  await expect(page.locator('[data-theme-name=Sift]')).toHaveAttribute('aria-pressed', 'true');
});

test('the mail that falls never covers the headline', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/');
  await expect
    .poll(() =>
      page
        .locator('.sky .slip')
        .evaluateAll((all) => all.filter((s) => (s as HTMLElement).style.visibility === 'visible').length),
    )
    .toBeGreaterThan(4);
  for (let i = 0; i < 12; i++) {
    const top = await page.evaluate(() => {
      const r = document.querySelector('h1')!.getBoundingClientRect();
      return [0.1, 0.35, 0.6, 0.85].map(
        (x) =>
          document.elementFromPoint(r.left + r.width * x, r.top + r.height / 2)?.closest('.slip') ?? null,
      );
    });
    expect(top.every((t) => t === null)).toBe(true);
    await page.waitForTimeout(120);
  }
});
