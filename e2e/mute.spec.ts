import { expect, test } from './fixture/test';
import { pressList, sidebarView } from './fixture/helpers';

const DEMO = '/e2e/fixture/index.e2e.html?scenario=demo&ai=1&ready=1&platform=windows';

test('a conversation is muted from its menu, says so, and is unmuted where it is read', async ({ page }) => {
  await page.goto(DEMO);
  const row = page.getByRole('option').first();
  const id = (await row.getAttribute('data-testid'))!;
  await row.click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Mute' }).click();
  await expect(page.getByText('Muted', { exact: true })).toBeVisible();
  await expect(page.getByTestId(id)).toHaveCount(0);

  await sidebarView(page, 'All Mail');
  const muted = page.getByTestId(id);
  await expect(muted.getByTestId('muted-mark')).toBeVisible();
  await muted.click();
  const note = page.getByText('Muted. New messages skip your inbox.');
  await expect(note).toBeVisible();
  await page.getByRole('button', { name: 'Unmute' }).click();
  await expect(note).toHaveCount(0);
  await expect(muted.getByTestId('muted-mark')).toHaveCount(0);
});

test('the key mutes, and undo brings the conversation back unmuted', async ({ page }) => {
  await page.goto(DEMO);
  const id = (await page.getByRole('option').first().getAttribute('data-testid'))!;
  await pressList(page, 'j');
  await pressList(page, 'k');
  await pressList(page, 'Shift+M');
  await expect(page.getByTestId(id)).toHaveCount(0);
  await page.getByRole('button', { name: 'Undo (z)' }).click();
  await expect(page.getByTestId(id)).toBeVisible();
  await expect(page.getByTestId(id).getByTestId('muted-mark')).toHaveCount(0);
});
