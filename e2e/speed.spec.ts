import type { Page } from '@playwright/test';
import { expect, test } from './fixture/test';

/**
 * How the interface keeps up with an inbox of 5,000 conversations. The clock of
 * a shared runner says little, so what fails a build is far from what is
 * measured; `docs/perf.md` has the numbers and how they were taken:
 * `SIFT_SPEED=1 pnpm e2e speed --project chromium` prints them.
 */
const STRICT = !!process.env.SIFT_SPEED;
const INBOX = '/e2e/fixture/index.e2e.html?scenario=demo&ai=1&ready=1&many=5000';

interface Watched {
  frames: number[];
  tasks: number[];
}

/** Every frame and every task over 50 ms, from now until it is read. */
async function watch(page: Page): Promise<() => Promise<Watched>> {
  await page.evaluate(() => {
    const seen = { frames: [] as number[], tasks: [] as number[], stop: false };
    (window as unknown as { __watched: typeof seen }).__watched = seen;
    new PerformanceObserver((list) => {
      for (const e of list.getEntries()) if (!seen.stop) seen.tasks.push(Math.round(e.duration));
    }).observe({ type: 'longtask' });
    let last = performance.now();
    const frame = (at: number) => {
      seen.frames.push(at - last);
      last = at;
      if (!seen.stop) requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  });
  return () =>
    page.evaluate(() => {
      const seen = (window as unknown as { __watched: Watched & { stop: boolean } }).__watched;
      seen.stop = true;
      return { frames: seen.frames.slice(2), tasks: seen.tasks };
    });
}

const at = (all: number[], p: number) => [...all].sort((a, b) => a - b)[Math.ceil(all.length * p) - 1];

function say(what: string, { frames, tasks }: Watched) {
  if (!STRICT) return;
  const slow = frames.filter((f) => f > 34).length;
  console.log(
    `${what}: ${frames.length} frames, p50 ${at(frames, 0.5).toFixed(1)} ms, p95 ${at(frames, 0.95).toFixed(1)} ms, ` +
      `longest ${Math.max(...frames).toFixed(1)} ms, ${slow} over two frames; tasks over 50 ms: ${tasks.join(', ') || 'none'}`,
  );
}

test.beforeEach(async ({ browserName, page }) => {
  // The others don't report long tasks.
  test.skip(browserName !== 'chromium');
  // Where the keys come to rest, a mail may open that has pictures on the web.
  await page.route(/\.example\//, (route) => route.fulfill({ status: 204 }));
});

test('speed: j held down moves through a long list without a stutter', async ({ page }) => {
  await page.goto(INBOX);
  const rows = page.locator('[role=option]');
  await rows.first().waitFor();
  await page.keyboard.press('j');
  await page.waitForTimeout(500);
  const read = await watch(page);
  // As fast as a keyboard repeats a key that is held down.
  for (let i = 0; i < 150; i++) {
    await page.keyboard.down('j');
    await page.waitForTimeout(25);
  }
  await page.keyboard.up('j');
  const seen = await read();
  say('j held down', seen);
  const listbox = page.locator('[role=listbox]').first();
  await expect(listbox).toHaveAttribute('aria-activedescendant', /./);
  // It went all the way, over the edge of the first page.
  const top = await page.locator('[data-testid="list-scroller"]').evaluate((el) => el.scrollTop);
  expect(top).toBeGreaterThan(120 * 40);
  expect(at(seen.frames, 0.95)).toBeLessThan(STRICT ? 34 : 200);
  expect(Math.max(0, ...seen.tasks)).toBeLessThan(STRICT ? 51 : 400);
  // Only what is on screen is drawn.
  expect(await rows.count()).toBeLessThan(60);
});

test('speed: the app opens on a long inbox', async ({ page }) => {
  const shown: number[] = [];
  const tasks: number[] = [];
  await page.addInitScript(() => {
    const seen = { tasks: [] as number[], shown: 0 };
    (window as unknown as { __opened: typeof seen }).__opened = seen;
    new PerformanceObserver((list) => {
      for (const e of list.getEntries()) seen.tasks.push(Math.round(e.duration));
    }).observe({ type: 'longtask', buffered: true });
    const look = () => {
      if (document.querySelector('[role=option]')) seen.shown = performance.now();
      else requestAnimationFrame(look);
    };
    requestAnimationFrame(look);
  });
  for (let i = 0; i < (STRICT ? 20 : 2); i++) {
    await page.goto(INBOX);
    await page.locator('[role=option]').first().waitFor();
    await page.waitForTimeout(STRICT ? 600 : 100);
    const seen = await page.evaluate(
      () => (window as unknown as { __opened: { tasks: number[]; shown: number } }).__opened,
    );
    shown.push(seen.shown);
    tasks.push(...seen.tasks);
  }
  if (STRICT) {
    const list = tasks.sort((a, b) => b - a).join(', ');
    console.log(
      `opening: first rows after p50 ${at(shown, 0.5).toFixed(0)} ms, p95 ${at(shown, 0.95).toFixed(0)} ms; tasks over 50 ms in ${shown.length} starts: ${list || 'none'}`,
    );
  }
  expect(at(shown, 0.5)).toBeLessThan(STRICT ? 1000 : 5000);
});
