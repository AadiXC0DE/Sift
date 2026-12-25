import { expect, test } from './fixture/test';

test('snippets: written in Settings, completed with ; and filled in', async ({ page, app }) => {
  await app.gotoApp();
  await app.ready();
  await page.keyboard.press('Meta+,');
  const dialog = page.getByRole('dialog', { name: 'Settings' });
  await dialog.getByRole('button', { name: 'Snippets', exact: true }).click();
  await dialog.getByRole('button', { name: 'New snippet' }).click();
  await dialog.getByLabel('Name').fill('intro');
  await dialog.getByLabel('Text').fill('Hello from {my_name}.\n\nSecond paragraph <b>as typed</b>.');
  await dialog.getByRole('button', { name: 'Save snippet' }).click();
  await expect(dialog.getByText(';intro')).toBeVisible();
  await dialog.getByRole('button', { name: 'Close' }).click();
  await expect(dialog).toBeHidden();

  await page.keyboard.press('c');
  const editor = page.locator('.ProseMirror');
  await editor.click();
  await page.keyboard.type(';int');
  const list = page.getByRole('listbox', { name: 'Snippets' });
  await expect(list).toBeVisible();
  const line = (await editor.getByText(';int').boundingBox())!;
  const gap = (await list.boundingBox())!.y - (line.y + line.height);
  expect(Math.abs(gap), 'the list opens under the line being typed').toBeLessThan(20);
  await page.keyboard.press('Enter');
  await expect(editor).toContainText('Hello from Ada');
  await expect(editor).toContainText('Second paragraph <b>as typed</b>.');
  await expect(editor).not.toContainText(';int');
});

test('split inbox: tabs filter the list and turn off again', async ({ page, app }) => {
  await app.gotoApp();
  await app.ready();
  const total = await page.getByRole('option').count();
  await page.keyboard.press('Meta+k');
  await expect(page.getByPlaceholder('Type a command or search mail…')).toBeFocused();
  await page.keyboard.type('split');
  await page.keyboard.press('Enter');
  const splits = page.getByRole('group', { name: 'Inbox split' });
  await expect(splits.getByRole('button', { name: /People/ })).toHaveAttribute('aria-pressed', 'true');
  await splits.getByRole('button', { name: /Newsletters/ }).click();
  await expect(page.getByRole('option')).toHaveCount(0);
  await expect(page.getByText('Nothing left in this split.')).toBeVisible();
  await splits.getByRole('button', { name: /People/ }).click();
  await expect(page.getByRole('option')).toHaveCount(total);
});
