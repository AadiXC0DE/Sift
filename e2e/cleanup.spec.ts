/** Clean up: leave mailing lists and archive what they sent, a few at a time. */
import { createRequire } from 'node:module';
import type { Page } from '@playwright/test';
import { FIXED_NOW } from './fixture/dataset';
import { E2E_ENTRY } from './fixture/entry';
import { fixtureCalls } from './fixture/helpers';
import { expect, test } from './fixture/test';

const axePath = createRequire(import.meta.url).resolve('axe-core/axe.min.js');

const view = (page: Page) => page.locator('.sift-cleanup');
const row = (page: Page, name: string) => view(page).getByRole('row', { name });
const numbers = (page: Page, name: string) => row(page, name).locator('.num').allInnerTexts();
// Not the inner text: WebKit has none for rows that are not laid out yet.
const names = (page: Page) => view(page).locator('[data-id] b').allTextContents();
const openedUrls = (page: Page) => page.evaluate(() => window.__siftFixture!.control.openedUrls());

async function openDemo(page: Page, query = ''): Promise<void> {
  await page.clock.setFixedTime(FIXED_NOW);
  // A newsletter of the demo has a picture on a made-up address.
  await page.context().route(/^https:/, (route) => route.fulfill({ status: 200, body: '' }));
  await page.goto(`${E2E_ENTRY}?scenario=demo${query}`);
  await page.locator('[role=option]').first().waitFor();
}
async function openCleanUp(page: Page): Promise<void> {
  await page.keyboard.press('g');
  await page.keyboard.press('u');
  await expect(view(page).getByRole('grid')).toBeVisible();
}

test('senders are listed with exact numbers, and careful ones stand apart', async ({ page }) => {
  await openDemo(page);
  await openCleanUp(page);
  expect(await names(page)).toEqual([
    'Cedar & Co',
    'Meridian Hotels',
    'Plotline Webinars',
    'Framework Digest',
    'Kettle Records',
    'Type Weekly',
    'runners',
    'The Slow Letter',
    // Look before you unsubscribe
    'Fjord Bank',
    'Print Works',
    // Unsubscribed, the one that still writes first
    'Halden Outdoor',
    'Lumen Lamps',
  ]);
  expect((await numbers(page, 'Meridian Hotels')).slice(0, 3)).toEqual(['26', '0', '4']);
  await expect(row(page, 'Halden Outdoor')).toContainText(/Unsubscribed on .*12.*, but it still writes/);
  await expect(row(page, 'Lumen Lamps')).toContainText(/Unsubscribed on Nov 29, 2025\.$/);
  // Nobody who writes in person is offered, and nothing is chosen for the user.
  await expect(view(page).getByText('Eva Sund')).toHaveCount(0);
  await expect(view(page).locator('[aria-selected=true]')).toHaveCount(0);

  await view(page).getByRole('checkbox', { name: 'Select all' }).click();
  await expect(view(page).locator('[aria-selected=true]')).toHaveCount(8);
  await expect(row(page, 'Fjord Bank')).toHaveAttribute('aria-selected', 'false');
});

test('several are left together, each with its own honest result', async ({ page }) => {
  await openDemo(page);
  await openCleanUp(page);
  await view(page)
    .getByRole('button', { name: /^Select the 4 you never read$/ })
    .click();
  await row(page, 'Plotline Webinars').click();
  await expect(view(page).getByRole('status')).toContainText('5 selected.');
  await page.evaluate(() => window.__siftFixture!.control.delay('cleanup_unsubscribe', 150));
  await view(page).getByRole('button', { name: 'Unsubscribe', exact: true }).first().click();
  await expect(view(page).getByRole('status')).toContainText(/Unsubscribing: \d of 5 done/);
  await expect(view(page).getByRole('status')).toContainText(
    '1 unsubscribed. 2 to finish on their website. 1 to finish by email. 1 failed.',
  );
});

test('a website is opened only by a click, and the user says when it worked', async ({ page }) => {
  await openDemo(page);
  await openCleanUp(page);
  const plotline = row(page, 'Plotline Webinars');
  await plotline.hover();
  await plotline.getByRole('button', { name: 'Unsubscribe' }).click();
  await expect(plotline).toContainText('Needs its website.');
  expect(await openedUrls(page)).toEqual([]);
  await expect(plotline.getByRole('button', { name: 'Mark as unsubscribed' })).toHaveCount(0);
  await plotline.getByRole('button', { name: 'Open plotline.example' }).click();
  expect(await openedUrls(page)).toEqual(['https://www.plotline.example/leave']);
  await plotline.getByRole('button', { name: 'Mark as unsubscribed' }).click();
  await expect(plotline).toContainText('Unsubscribed.');
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(plotline).toContainText('Needs its website.');
});

test('an email is written from the right account and sent by nobody but the user', async ({ page }) => {
  await openDemo(page);
  await openCleanUp(page);
  const framework = row(page, 'Framework Digest');
  await framework.hover();
  await framework.getByRole('button', { name: 'Unsubscribe' }).click();
  await framework.getByRole('button', { name: 'Write it' }).click();
  await expect(page.getByText('leave@framework.example', { exact: true })).toBeVisible();
  await expect(page.getByRole('combobox', { name: 'From' })).toContainText('nora@harborstudio.example');
  expect(await fixtureCalls(page, 'drafts_send')).toEqual([]);
});

test('a failure says what to do and can be tried again', async ({ page }) => {
  await openDemo(page);
  await openCleanUp(page);
  const kettle = row(page, 'Kettle Records');
  await kettle.hover();
  await kettle.getByRole('button', { name: 'Unsubscribe' }).click();
  await expect(kettle).toContainText('Failed. Not reached. Check your connection.');
  await kettle.getByRole('button', { name: 'Try again' }).click();
  await expect(kettle).toContainText('Unsubscribed.');

  // The next visit finds it among those that were left.
  await view(page).getByRole('button', { name: 'Close' }).click();
  await openCleanUp(page);
  await expect(kettle).toContainText('Unsubscribed today.');
  expect((await names(page)).indexOf('Kettle Records')).toBeGreaterThan(9);
});

test('archiving takes what is in the inbox, and undo puts it back', async ({ page }) => {
  await openDemo(page);
  await openCleanUp(page);
  await row(page, 'Cedar & Co').click();
  await row(page, 'Meridian Hotels').click();
  await view(page).getByRole('button', { name: 'Archive 9 in inbox' }).click();
  await expect(row(page, 'Cedar & Co')).toContainText('5 archived.');
  expect((await numbers(page, 'Meridian Hotels'))[2]).toBe('0');
  await expect(page.getByText('9 messages archived')).toBeVisible();
  const inbox = () =>
    page.evaluate(
      () =>
        window
          .__siftFixture!.control.threads()
          .filter((t) => /^t-(cedar|meridian)-/.test(t.id) && t.labelIds.includes('INBOX')).length,
    );
  expect(await inbox()).toBe(0);
  await page.keyboard.press('z');
  await expect.poll(async () => (await numbers(page, 'Meridian Hotels'))[2]).toBe('4');
  await expect(row(page, 'Cedar & Co')).not.toContainText('archived');
  expect(await inbox()).toBe(9);
});

test('a sender that ignores it gets a rule, which can be taken back', async ({ page }) => {
  await openDemo(page);
  await openCleanUp(page);
  const halden = row(page, 'Halden Outdoor');
  await halden.getByRole('button', { name: 'Archive new mail' }).click();
  await expect(halden).toContainText('New mail is archived.');
  const rules = () => page.evaluate(() => window.__siftFixture!.control.rules().map((r) => r.name));
  expect(await rules()).toEqual(['Archive mail from Halden Outdoor']);
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(halden.getByRole('button', { name: 'Archive new mail' })).toBeVisible();
  expect(await rules()).toEqual([]);
});

test('the keyboard does all of it', async ({ page }) => {
  await openDemo(page);
  await openCleanUp(page);
  await expect(row(page, 'Cedar & Co')).toBeFocused();
  await page.keyboard.press('x');
  await page.keyboard.press('j');
  await page.keyboard.press('Space');
  await expect(view(page).getByRole('status')).toContainText('2 selected.');
  await page.keyboard.press('e');
  await expect(row(page, 'Meridian Hotels')).toContainText('4 archived.');
  await page.keyboard.press('u');
  await expect(view(page).getByRole('status')).toContainText('2 selected. 2 unsubscribed.');
  // Without a selection the keys act on the row they are on.
  await view(page).getByRole('button', { name: 'Clear' }).click();
  await page.keyboard.press('j');
  await page.keyboard.press('u');
  await expect(row(page, 'Plotline Webinars')).toContainText('Needs its website.');
  expect(await fixtureCalls(page, 'cleanup_unsubscribe')).toHaveLength(3);
});

test('it opens from Newsletters and the palette, for the account in the sidebar', async ({ page }) => {
  await openDemo(page);
  await expect(page.getByRole('button', { name: 'Clean up' })).toHaveCount(0);
  await page.getByRole('button', { name: /^Newsletters/ }).click();
  await page.getByRole('button', { name: 'Clean up' }).click();
  await expect(row(page, 'Cedar & Co')).toContainText('to nora.lindqvist@post.example');
  await view(page).getByRole('button', { name: 'Close' }).click();

  await page.keyboard.press('Meta+2');
  await page.keyboard.press('Meta+k');
  await page.getByRole('combobox', { name: 'Command palette' }).fill('clean up');
  await page.keyboard.press('Enter');
  await expect(row(page, 'Cedar & Co')).toBeVisible();
  await expect(row(page, 'Meridian Hotels')).toHaveCount(0);
  await expect(row(page, 'Cedar & Co')).not.toContainText('to nora');
});

test('nothing to clean up is said in one sentence', async ({ page, app }) => {
  await app.gotoApp();
  // Only the second account of this mailbox has a newsletter.
  await page.keyboard.press('Meta+1');
  await page.keyboard.press('g');
  await page.keyboard.press('u');
  await expect(view(page)).toBeVisible();
  await expect(view(page).getByText('No mailing list wrote to you in the last 90 days.')).toBeVisible();
});

for (const theme of ['light', 'dark'] as const) {
  for (const width of [860, 1280]) {
    test(`it is readable in ${theme} at ${width}`, async ({ page }) => {
      await page.setViewportSize({ width, height: 800 });
      await page.emulateMedia({ colorScheme: theme });
      const shot = (name: string) =>
        page.screenshot({ path: `test-results/cleanup/${name}-${theme}-${width}.png` });
      await openDemo(page, '&platform=windows');
      await page.getByRole('button', { name: /^Newsletters/ }).click();
      // Like “Catch up”, the link gives way when the tabs need the room.
      await expect(page.getByRole('button', { name: 'Clean up' })).toBeVisible({ visible: width > 860 });
      await shot('newsletters');
      await openCleanUp(page);
      await shot('opened');
      await view(page)
        .getByRole('button', { name: /^Select the/ })
        .click();
      await row(page, 'Plotline Webinars').click();
      await row(page, 'Type Weekly').hover();
      await shot('chosen');
      await page.keyboard.press('u');
      await expect(view(page).getByRole('status')).toContainText('failed.');
      await row(page, 'Plotline Webinars').getByRole('button', { name: 'Open plotline.example' }).click();
      await view(page)
        .getByRole('button', { name: /^Archive \d+ in inbox$/ })
        .click();
      await expect(row(page, 'Meridian Hotels')).toContainText('archived.');
      await shot('results');

      // Nothing is cut off at the side, and no text runs into another.
      const problems = await view(page).evaluate((el) => {
        const found: string[] = [];
        if (el.scrollWidth > el.clientWidth) found.push('the view scrolls sideways');
        for (const r of el.querySelectorAll('[data-id]')) {
          const boxes = [...r.children].slice(0, 6).map((c) => c.getBoundingClientRect());
          boxes.forEach((b, i) => {
            if (i && b.left < boxes[i - 1].right) found.push(`${r.querySelector('b')?.textContent} ${i}`);
          });
        }
        return found;
      });
      expect(problems).toEqual([]);
      await page.addScriptTag({ path: axePath });
      const violations = await page.evaluate(async () => {
        const { axe } = window as unknown as {
          axe: { run: (on: string) => Promise<{ violations: { id: string; impact?: string }[] }> };
        };
        const { violations } = await axe.run('.sift-cleanup');
        return violations.filter((v) => v.impact === 'serious' || v.impact === 'critical').map((v) => v.id);
      });
      expect(violations).toEqual([]);

      await view(page)
        .locator('.sift-cleanup-scroll')
        .evaluate((el) => el.scrollTo(0, el.scrollHeight));
      await shot('end');
    });
  }
}
