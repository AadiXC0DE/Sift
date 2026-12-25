import { expect, test } from './fixture/test';

type Page = import('@playwright/test').Page;

const DEMO = '/e2e/fixture/index.e2e.html?ai=1&scenario=demo';
const rows = (page: Page) => page.locator('[role=option]');
const row = (page: Page, id: string) => page.getByTestId(`row-${id}`);
const waiting = (page: Page) => page.getByRole('button', { name: /^Waiting for you/ });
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
  await expect(waiting(page)).toHaveCount(0);
  await expect(row(page, 'w-contract')).not.toContainText('Countersign the signed contract');
  const height = (await row(page, 'w-contract').boundingBox())!.height;

  const dialog = await settings(page);
  await expect(dialog.getByText(/^Sends new mail from people to Claude as it arrives/)).toBeVisible();
  await dialog.getByRole('switch', { name: 'Prepare new mail' }).click();
  await expect(dialog.getByText('6 used today')).toBeVisible();
  await dialog.getByRole('combobox', { name: 'Messages a day, at most' }).selectOption('50');
  await page.keyboard.press('Escape');

  await expect(page.getByRole('button', { name: 'Catch up' })).toHaveCount(0);
  await expect(waiting(page)).toHaveText('Waiting for you6');
  const contract = page.getByRole('option', { name: /Jonas Weber.*Countersign the signed contract/ });
  await expect(contract).toBeVisible();
  await expect(contract).toHaveAttribute('data-unread', 'true');
  expect((await contract.boundingBox())!.height).toBe(height);
  // Lists and notifications keep their own words, and so does mail that was read.
  await expect(row(page, 'w-photos')).not.toContainText('Twelve photos picked');

  await settings(page);
  await dialog.getByRole('switch', { name: 'Prepare new mail' }).click();
  await page.keyboard.press('Escape');
  await expect(waiting(page)).toHaveCount(0);
  await expect(row(page, 'w-contract')).not.toContainText('Countersign the signed contract');
});

test('new mail gets its line by itself', async ({ page }) => {
  await open(page, DEMO);
  const dialog = await settings(page);
  await dialog.getByRole('switch', { name: 'Prepare new mail' }).click();
  await expect(dialog.getByText('6 used today')).toBeVisible();
  await page.evaluate(() => {
    window.__siftFixture!.control.advanceClock(1000);
    window.__siftFixture!.control.injectNewMail('work', 'late', 'One more thing');
  });
  await expect(dialog.getByText('7 used today')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(row(page, 'late')).toContainText('Is Friday at three still fine?');
});

test('what waits is one key away, and done, archived and answered mail leaves it', async ({ page }) => {
  await open(page, `${DEMO}&ready=1`);
  await page.keyboard.press('g');
  await page.keyboard.press('c');
  await expect(waiting(page)).toHaveAttribute('aria-pressed', 'true');
  await expect(waiting(page)).toHaveText('Waiting for you7');
  // The longest first, and last what the user waits for.
  await expect(rows(page).first()).toContainText('Print Works');
  await expect(rows(page)).toHaveCount(8);
  await expect(page.getByRole('option', { name: /No answer yet: .*To Elin/ })).toBeVisible();
  await expect(page.locator('.sift-no-answer')).toHaveText('No answer yet');

  // Done, and back.
  await rows(page).first().click();
  await page.keyboard.press('d');
  await expect(rows(page).first()).toContainText('Karin Lindqvist');
  await expect(page.locator('.sift-reader-head h1')).toHaveText('Sunday lunch?');
  await expect(waiting(page)).toHaveText('Waiting for you6');
  await page.keyboard.press('z');
  await expect(rows(page).first()).toContainText('Print Works');
  await row(page, 'w-shelves').click();
  await page.getByRole('button', { name: 'More actions', exact: true }).click();
  await page.getByRole('menuitem', { name: /^Mark as done/ }).click();
  await expect(page.locator('.sift-no-answer')).toHaveCount(0);

  await row(page, 'w-invoice').click();
  await page.keyboard.press('e');
  await expect(row(page, 'w-invoice')).toHaveCount(0);

  // The reply is there without a request, and sending it is the end of it.
  await row(page, 'w-review').click();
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
  await expect(row(page, 'w-review')).toHaveCount(0);
  await expect(waiting(page)).toHaveText('Waiting for you5');

  // The rest of the inbox is where it was.
  await page.getByRole('button', { name: /^People/ }).click();
  await expect(waiting(page)).toHaveAttribute('aria-pressed', 'false');
  await expect(row(page, 'w-review')).toBeVisible();
});

test('without the split inbox what waits still has its place', async ({ page }) => {
  await open(page, '/e2e/fixture/index.e2e.html?ai=1&ready=1');
  await expect(page.getByRole('button', { name: 'Inbox', exact: true }).last()).toHaveAttribute(
    'aria-pressed',
    'true',
  );
  await waiting(page).click();
  await expect(rows(page).first()).toContainText(/still fine|due on the 14th/);
  await page.keyboard.press('g');
  await page.keyboard.press('i');
  await expect(waiting(page)).toHaveAttribute('aria-pressed', 'false');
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
  await expect(waiting(page)).toHaveText('Waiting for you');

  await fail(null);
  await settings(page);
  await dialog.getByRole('button', { name: 'Try again' }).click();
  await expect(dialog.getByText('Paused:')).toHaveCount(0);
  await expect(dialog.getByText('6 used today')).toBeVisible();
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
