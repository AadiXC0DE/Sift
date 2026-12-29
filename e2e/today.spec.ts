import { expect, test } from './fixture/test';

const DEMO = '/e2e/fixture/index.e2e.html?scenario=demo&ai=1&ready=1&platform=windows';

test('today: shows the day while nothing is open, and opens what waits', async ({ page }) => {
  await page.goto(DEMO);
  await page.getByRole('option').first().waitFor();
  await page.getByTestId('nav-today').click();
  await expect(page.getByRole('heading', { level: 1, name: /Thursday/ })).toBeVisible();
  await expect(page.getByRole('heading', { name: /Waiting for you/ })).toBeVisible();
  // The list stays where it was.
  await expect(page.getByRole('button', { name: /^Inbox/ })).toHaveAttribute('aria-current', 'page');
  await page.getByRole('button', { name: /Karin Lindqvist.*Reply ready/ }).click();
  await expect(page.getByRole('heading', { level: 1, name: 'Sunday lunch?' })).toBeVisible();
});

test('row menu: a right click acts on that row, or on everything chosen', async ({ page }) => {
  await page.goto(DEMO);
  const row = (name: RegExp) => page.getByRole('option', { name }).first();
  await row(/Mei Tanaka/).click({ button: 'right' });
  const menu = page.getByRole('menu', { name: 'Conversation with Mei Tanaka' });
  await expect(menu).toBeVisible();
  await menu.getByRole('menuitem', { name: /^Star/ }).click();
  await expect(menu).toBeHidden();
  await expect(row(/Mei Tanaka/).getByTestId('star-affordance')).toBeVisible();

  await row(/Mei Tanaka/).click({ button: 'right' });
  await page.getByRole('menuitem', { name: /^Reply(?! all)/ }).click();
  const close = page.getByRole('button', { name: 'Close composer' });
  await expect(close).toBeVisible();
  await close.click();
  await expect(close).toBeHidden();

  await row(/Jonas Weber/).click();
  await page.keyboard.press('x');
  await page.keyboard.press('j');
  await page.keyboard.press('x');
  await expect(page.getByRole('heading', { name: '2 conversations selected' })).toBeVisible();
  await row(/Jonas Weber/).click({ button: 'right' });
  await expect(page.getByRole('menu', { name: '2 conversations' })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('menu')).toHaveCount(0);
  await page.getByRole('button', { name: /^Leave out Jonas Weber/ }).click();
  await expect(page.getByRole('heading', { name: '2 conversations selected' })).toHaveCount(0);
});

test('pause: notifications can be paused from Ctrl+K and resumed in the sidebar', async ({ page }) => {
  await page.goto(DEMO);
  await page.getByRole('option').first().waitFor();
  await page.keyboard.press('Control+k');
  await page.getByRole('combobox', { name: 'Command palette' }).fill('pause notifications');
  await page.getByRole('option', { name: 'Pause notifications for an hour' }).click();
  const quiet = page.getByRole('status').filter({ hasText: /^Quiet until/ });
  await expect(quiet).toBeVisible();
  await quiet.getByRole('button', { name: 'Resume' }).click();
  await expect(quiet).toHaveCount(0);
});

test('news: what is new is said once after an update, and never to somebody who just started', async ({
  page,
}) => {
  await page.goto(`${DEMO}&news=1`);
  const card = page.getByRole('region', { name: 'New in 2.5' });
  await card.getByRole('button', { name: 'Every file in one place' }).click();
  await expect(page.getByRole('heading', { name: 'Files' })).toBeVisible();
  await card.getByRole('button', { name: 'Close what is new' }).click();
  await expect(card).toHaveCount(0);
  await page.reload();
  await page.getByRole('option').first().waitFor();
  await expect(card).toHaveCount(0);
});
