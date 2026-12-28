import type { Page } from '@playwright/test';
import { expect, test } from './fixture/test';

const WORDS = 'Bills I still have to pay, and what needs my signature';
const tab = (page: Page, name: RegExp) =>
  page.getByRole('group', { name: 'Inbox split' }).getByRole('button', { name });
const rows = (page: Page) => page.locator('[role=option]');
const row = (page: Page, id: string) => page.getByTestId(`row-${id}`);
const settings = (page: Page) => page.getByRole('dialog', { name: 'Settings' });

async function open(page: Page, query = '?scenario=demo&ai=1') {
  await page.goto(`/e2e/fixture/index.e2e.html${query}`);
  await rows(page).first().waitFor();
}

async function openInbox(page: Page) {
  await page.keyboard.press('Meta+,');
  await settings(page).getByRole('button', { name: 'Inbox', exact: true }).click();
}

/** Settings, a new tab in words, not saved yet. */
async function describe(page: Page, words = WORDS) {
  await openInbox(page);
  await settings(page).getByRole('button', { name: 'New tab' }).click();
  await settings(page).getByLabel('Name').fill('To pay');
  await settings(page).getByRole('button', { name: 'In words' }).click();
  await settings(page).getByLabel('What belongs in it').fill(words);
}

async function make(page: Page) {
  await describe(page);
  await settings(page).getByRole('button', { name: 'Try it on recent mail' }).click();
  await expect(settings(page).getByText(/^3 of \d+ recent conversations would be in To pay/)).toBeVisible();
  await settings(page).getByRole('button', { name: 'Save tab' }).click();
  await expect(settings(page).getByText(/^New mail is sorted by Claude/)).toBeVisible();
  await settings(page).getByRole('button', { name: 'Close' }).click();
}

test('a tab in words is tried on recent mail, corrected and saved', async ({ page }) => {
  await open(page);
  await describe(page);
  const dialog = settings(page);
  await expect(dialog.getByText('Sends the newest 40 conversations in your inbox to Claude.')).toBeVisible();
  await expect(dialog.getByText(/^When you save this, Claude gets new mail in your inbox/)).toBeVisible();
  await dialog.getByRole('button', { name: 'Try it on recent mail' }).click();
  await expect(dialog.getByText(/^3 of/)).toBeVisible();
  const tried = dialog.locator('.sift-try li');
  await expect(tried).toHaveCount(3);
  await expect(dialog.getByText('€1,840 due on Friday')).toBeVisible();

  // Not this one. It stays in sight, to be put back.
  await dialog.getByRole('button', { name: /^Not this one: .*receipt/i }).click();
  await expect(dialog.getByText(/^2 of/)).toBeVisible();
  await expect(dialog.getByText('You said it doesn’t belong here')).toBeVisible();
  await expect(tried).toHaveCount(3);

  // One is missing: it is among those that were looked at.
  await dialog.getByRole('button', { name: 'Something is missing' }).click();
  await dialog.getByRole('button', { name: /^Belongs here: Sunday lunch/ }).click();
  await expect(dialog.getByText(/^3 of/)).toBeVisible();

  // Both go along the next time, and other words start anew with them.
  await dialog.getByRole('button', { name: 'Try again' }).click();
  await expect(dialog.getByText('You said it belongs here')).toBeVisible();
  const said = await page.evaluate(() => window.__siftFixture!.control.sorting.said());
  expect(said).toEqual(
    expect.arrayContaining([
      { id: 'h-receipt', belongs: false },
      { id: 'h-mum', belongs: true },
    ]),
  );
  await dialog.getByRole('button', { name: 'Save tab' }).click();

  const own = dialog.getByRole('button', { name: /^To pay/ });
  await expect(own).toContainText(WORDS);
  await expect(dialog.getByText(/^New mail is sorted by Claude\. \d+ of at most 500/)).toBeVisible();
  await dialog.getByRole('button', { name: 'Close' }).click();
  await tab(page, /^To pay/).click();
  await expect(rows(page)).toHaveCount(3);
  await expect(row(page, 'h-mum')).toBeVisible();
  await tab(page, /^People/).click();
  await expect(row(page, 'w-contract')).toHaveCount(0);
});

test('an open conversation says why it is in its tab, and both ways out can be undone', async ({ page }) => {
  await open(page);
  await make(page);
  await tab(page, /^To pay/).click();
  await row(page, 'h-receipt').click();
  const line = page.locator('.sift-in-tab');
  await expect(line).toContainText('In To pay: €38.40 for pots and soil');
  await line.getByRole('button', { name: 'Doesn’t belong here' }).click();
  // As after archiving, the next conversation in the tab opens.
  await expect(row(page, 'h-receipt')).toHaveCount(0);
  await expect(line).not.toContainText('€38.40');
  await expect(page.getByText('Taken out of To pay')).toBeVisible();
  await page.keyboard.press('z');
  await row(page, 'h-receipt').click();
  await expect(line).toContainText('€38.40');

  // The other way, by keyboard, from the menu of a conversation.
  await tab(page, /^People/).click();
  await row(page, 'h-mum').click();
  await expect(line).toHaveCount(0);
  await page.getByRole('button', { name: 'More actions', exact: true }).focus();
  await page.keyboard.press('Space');
  const entry = page.getByRole('menuitem', { name: 'Move to tab' });
  await expect(entry).toBeVisible();
  await expect(page.getByRole('menuitem', { name: /^Reply/ }).first()).toBeFocused();
  while (!(await entry.evaluate((el) => el === document.activeElement))) {
    await page.keyboard.press('ArrowDown');
  }
  await page.keyboard.press('ArrowRight');
  await expect(page.getByRole('menuitem', { name: 'To pay' })).toBeFocused();
  await page.screenshot({ path: 'test-results/sorting/menu.png' });
  await page.keyboard.press('Enter');
  // It leaves this tab, so the next conversation opens here too.
  await expect(row(page, 'h-mum')).toHaveCount(0);
  await tab(page, /^To pay/).click();
  await row(page, 'h-mum').click();
  await expect(line).toContainText('In To pay: you put it there');
  await page.keyboard.press('z');
  await expect(row(page, 'h-mum')).toHaveCount(0);
  await tab(page, /^People/).click();
  await row(page, 'h-mum').click();
  await expect(page.getByRole('heading', { name: 'Sunday lunch?' })).toBeVisible();
  await expect(line).toHaveCount(0);
});

test('new mail is sorted, and when that fails it stays where it was', async ({ page }) => {
  await open(page);
  await make(page);
  const arrives = (id: string, subject: string) =>
    page.evaluate(([i, s]) => window.__siftFixture!.control.injectNewMail('work', i, s), [id, subject]);
  await arrives('late', 'One more to pay');
  await tab(page, /^To pay/).click();
  await expect(row(page, 'late')).toBeVisible();

  await page.evaluate(() =>
    window.__siftFixture!.control.sorting.fail('The AI is having problems. Try again in a moment.'),
  );
  await arrives('later', 'Another to pay');
  await openInbox(page);
  await expect(settings(page).getByText('Sorting is paused: The AI is having problems.')).toBeVisible();
  await settings(page).getByRole('button', { name: 'Try again' }).click();
  await expect(settings(page).getByText(/^New mail is sorted by Claude/)).toBeVisible();
  await settings(page).getByRole('button', { name: 'Close' }).click();
  await expect(row(page, 'later')).toHaveCount(0);
  await tab(page, /^People/).click();
  await expect(row(page, 'later')).toBeVisible();
});

test('another AI has to be allowed first, and without one Settings says so', async ({ page }) => {
  await open(page);
  await make(page);
  await openInbox(page);
  const dialog = settings(page);
  const show = (name: string) => dialog.getByRole('button', { name, exact: true }).click();
  await show('AI');
  await show('Disconnect');
  await show('Inbox');
  await expect(dialog.getByText(/^New mail isn’t sorted, because no AI is connected/)).toBeVisible();
  // It can still be renamed, and nothing in it is gone.
  await dialog.getByRole('button', { name: /^To pay/ }).click();
  await expect(dialog.getByLabel('What belongs in it')).toHaveValue(WORDS);
  await expect(dialog.getByRole('button', { name: 'Save tab' })).toBeEnabled();
  await dialog.getByRole('button', { name: 'Choose an AI' }).click();
  await dialog
    .locator('section', { has: page.getByRole('heading', { name: 'Codex', exact: true }) })
    .getByRole('button', { name: 'Connect' })
    .click();
  await expect(dialog.getByText('Using Codex')).toBeVisible();
  await show('Inbox');
  await expect(
    dialog.getByText(/^New mail isn’t sorted, because Codex hasn’t been allowed to/),
  ).toBeVisible();
  await page.screenshot({ path: 'test-results/sorting/other-ai.png' });
  await show('Sort with Codex');
  await expect(dialog.getByText(/^New mail is sorted by Codex/)).toBeVisible();
  await show('Close');
  await tab(page, /^To pay/).click();
  await expect(rows(page)).toHaveCount(3);
});

test('without an AI the form offers to connect one', async ({ page }) => {
  await open(page, '?scenario=demo');
  await openInbox(page);
  const dialog = settings(page);
  await dialog.getByRole('button', { name: 'New tab' }).click();
  await dialog.getByRole('button', { name: 'In words' }).click();
  await expect(dialog.getByText(/^Connect an AI you already have/)).toBeVisible();
  await expect(dialog.getByRole('button', { name: 'Save tab' })).toBeDisabled();
  await page.screenshot({ path: 'test-results/sorting/no-ai.png' });
  await dialog.getByRole('button', { name: 'Choose an AI' }).click();
  await expect(dialog.getByRole('button', { name: 'AI', exact: true })).toHaveAttribute('aria-current', /./);
});

for (const scheme of ['light', 'dark'] as const) {
  test(`it fits a narrow window, ${scheme}`, async ({ page }) => {
    await page.setViewportSize({ width: 860, height: 700 });
    await page.emulateMedia({ colorScheme: scheme });
    await open(page);
    await describe(page);
    const dialog = settings(page);
    await page.screenshot({ path: `test-results/sorting/form-${scheme}.png` });
    await dialog.getByRole('button', { name: 'Try it on recent mail' }).click();
    await expect(dialog.getByText(/^3 of/)).toBeVisible();
    await dialog.getByRole('button', { name: /^Not this one: .*receipt/i }).click();
    await page.screenshot({ path: `test-results/sorting/tried-${scheme}.png` });
    // Nothing is wider than its place, and the buttons are in one line.
    const form = dialog.locator('.sift-form');
    expect(await form.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
    const lefts = await dialog
      .locator('.sift-try li button')
      .evaluateAll((all) => all.map((b) => Math.round(b.getBoundingClientRect().left)));
    expect(new Set(lefts).size).toBe(1);
    await dialog.getByRole('button', { name: 'Something is missing' }).click();
    await dialog.getByRole('button', { name: 'Save tab' }).scrollIntoViewIfNeeded();
    await page.screenshot({ path: `test-results/sorting/tried-end-${scheme}.png` });
    await dialog.getByRole('button', { name: 'Save tab' }).click();
    await expect(dialog.getByText(/^New mail is sorted/)).toBeVisible();
    await page.screenshot({ path: `test-results/sorting/list-${scheme}.png` });
    await dialog.getByRole('button', { name: 'Close' }).click();
    await tab(page, /^To pay/).click();
    await row(page, 'w-contract').click();
    await expect(page.locator('.sift-in-tab')).toContainText('waits for your signature this week');
    await page.screenshot({ path: `test-results/sorting/reader-${scheme}.png` });
  });
}
