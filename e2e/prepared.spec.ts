import { expect, test } from './fixture/test';

type Page = import('@playwright/test').Page;

const DEMO = '/e2e/fixture/index.e2e.html?ai=1&scenario=demo';
const rows = (page: Page) => page.locator('[role=option]');
const row = (page: Page, id: string) => page.getByTestId(`row-${id}`);
const forYou = (page: Page) => page.getByTestId('nav-for-you').locator('.num');
const count = (page: Page, cmd: string) =>
  page.evaluate((c) => window.__siftFixture!.control.callCount(c), cmd);
const open = async (page: Page, url: string) => {
  await page.goto(url);
  await rows(page).first().waitFor();
  await expect.poll(() => count(page, 'ai_status')).toBeGreaterThan(0);
};
const settings = async (page: Page) => {
  await page.keyboard.press('Meta+,');
  const dialog = page.getByRole('dialog', { name: 'Settings' });
  await dialog.getByRole('button', { name: 'AI', exact: true }).click();
  return dialog;
};

test('nothing changes until it is turned on, and turning it off takes everything back', async ({ page }) => {
  await open(page, DEMO);
  await expect(page.getByRole('button', { name: 'Catch up' })).toBeVisible();
  await expect(forYou(page)).toHaveCount(0);
  await expect(row(page, 'w-contract')).not.toContainText('Countersign the signed contract');
  const height = (await row(page, 'w-contract').boundingBox())!.height;

  const dialog = await settings(page);
  await expect(dialog.getByText(/^Sends new mail from people to Claude as it arrives/)).toBeVisible();
  await dialog.getByRole('switch', { name: 'Prepare new mail' }).click();
  await expect(dialog.getByText('7 used today')).toBeVisible();
  await dialog.getByRole('combobox', { name: 'Messages a day, at most' }).selectOption('50');
  await page.keyboard.press('Escape');

  await expect(page.getByRole('button', { name: 'Catch up' })).toHaveCount(0);
  await expect(forYou(page)).toHaveText('7');
  const contract = page.getByRole('option', { name: /Jonas Weber.*Countersign the signed contract/ });
  await expect(contract).toBeVisible();
  await expect(contract).toHaveAttribute('data-unread', 'true');
  expect((await contract.boundingBox())!.height).toBe(height);
  // Lists and notifications keep their own words, and so does mail that was read.
  await expect(row(page, 'w-photos')).not.toContainText('Twelve photos picked');

  await settings(page);
  await dialog.getByRole('switch', { name: 'Prepare new mail' }).click();
  await page.keyboard.press('Escape');
  await expect(forYou(page)).toHaveCount(0);
  await expect(row(page, 'w-contract')).not.toContainText('Countersign the signed contract');
});

test('new mail gets its line by itself', async ({ page }) => {
  await open(page, DEMO);
  const dialog = await settings(page);
  await dialog.getByRole('switch', { name: 'Prepare new mail' }).click();
  await expect(dialog.getByText('7 used today')).toBeVisible();
  await page.evaluate(() => {
    window.__siftFixture!.control.advanceClock(1000);
    window.__siftFixture!.control.injectNewMail('work', 'late', 'One more thing');
  });
  await expect(dialog.getByText('7 used today')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(row(page, 'late')).toContainText('The photos from the weekend are online');
});

test('done, archived and answered mail leaves what waits', async ({ page }) => {
  await open(page, `${DEMO}&ready=1`);
  await expect(forYou(page)).toHaveText('10');
  await page.keyboard.press('g');
  await page.keyboard.press('c');
  const items = page.locator('.sift-for-you-item');
  await expect(items).toHaveCount(10);
  const card = (id: string) => page.getByTestId(`for-you-${id}`);
  // The longest first in each part, and last what the user waits for.
  await expect(items.first()).toContainText('Karin Lindqvist');
  await expect(items.last()).toContainText('To Elin');

  await card('w-shelves').getByRole('button').first().click();
  await page.getByRole('button', { name: 'More actions', exact: true }).click();
  await page.getByRole('menuitem', { name: /^Mark as done/ }).click();
  await expect(card('w-shelves')).toHaveCount(0);

  await card('w-invoice').getByRole('button').first().click();
  await page.keyboard.press('e');
  await expect(card('w-invoice')).toHaveCount(0);

  // The reply is there without a request, and sending it is the end of it.
  await card('w-review').getByRole('button').first().click();
  const choices = page.getByRole('group', { name: 'Suggested replies' });
  await expect(choices.getByRole('button')).toHaveCount(2);
  await page.keyboard.press('r');
  const message = page.locator('.sift-editor .ProseMirror');
  await expect(message.locator('.sift-ghost')).toContainText('Thursday at three still works for me');
  expect(await page.evaluate(() => window.__siftFixture!.control.ai.tasks())).toHaveLength(0);
  await expect(message).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(message.locator('.sift-ghost')).toHaveCount(0);
  await page.keyboard.press('Meta+Enter');
  await expect(card('w-review')).toHaveCount(0);
  await expect(forYou(page)).toHaveText('7');

  // The inbox is where it was.
  await page
    .locator('nav[aria-label="Mailbox"]')
    .getByRole('button', { name: /^Inbox/ })
    .click();
  await expect(row(page, 'w-review')).toBeVisible();
});

test('a failure is quiet in the list, and Settings says why and tries again', async ({ page }) => {
  await open(page, DEMO);
  const fail = (message: string | null) =>
    page.evaluate((m) => window.__siftFixture!.control.prepared.fail(m), message);
  await fail('The AI is having problems. Try again in a moment.');
  const dialog = await settings(page);
  await dialog.getByRole('switch', { name: 'Prepare new mail' }).click();
  await expect(dialog.getByText('Paused: The AI is having problems.')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('alert')).toHaveCount(0);
  await expect(forYou(page)).toHaveCount(0);

  await fail(null);
  await settings(page);
  await dialog.getByRole('button', { name: 'Try again' }).click();
  await expect(dialog.getByText('Paused:')).toHaveCount(0);
  await expect(dialog.getByText('7 used today')).toBeVisible();
});

test('the tabs and the lines fit a narrow window', async ({ page }) => {
  await page.setViewportSize({ width: 860, height: 700 });
  await open(page, `${DEMO}&ready=1`);
  const column = (await page.locator('.sift-list-column').boundingBox())!;
  for (const button of await page.locator('.sift-splits button').all()) {
    const box = (await button.boundingBox())!;
    expect(box.x + box.width).toBeLessThanOrEqual(column.x + column.width);
  }
  // Even where both are cut short, most of the room goes to the line.
  const parts = row(page, 'w-contract').locator('.sift-row-text > *');
  const [subject, line] = await Promise.all([parts.nth(0).boundingBox(), parts.nth(1).boundingBox()]);
  expect(line!.width).toBeGreaterThan(subject!.width);

  const dialog = await settings(page);
  await dialog.getByRole('button', { name: 'Appearance', exact: true }).click();
  await dialog.getByText('Compact', { exact: true }).click();
  await page.keyboard.press('Escape');
  await expect(row(page, 'w-contract')).toHaveAttribute('data-density', 'compact');
  await expect(row(page, 'w-contract').locator('.sift-row-date')).toBeVisible();
});
