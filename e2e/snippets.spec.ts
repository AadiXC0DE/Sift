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
  await expect(page.getByText('Nothing left in this tab.')).toBeVisible();
  await splits.getByRole('button', { name: /People/ }).click();
  await expect(page.getByRole('option')).toHaveCount(total);
});

test('snippets: a template fills the subject and does not leave with a gap', async ({ page, app }) => {
  await app.gotoApp();
  await app.ready();
  await page.keyboard.press('Meta+,');
  const dialog = page.getByRole('dialog', { name: 'Settings' });
  await dialog.getByRole('button', { name: 'Snippets', exact: true }).click();
  await dialog.getByRole('button', { name: 'New snippet' }).click();
  await dialog.getByLabel('Name').fill('quote');
  await dialog.getByLabel('Subject, for a new message').fill('Your quote');
  await dialog.getByLabel('Text', { exact: true }).fill('It costs [amount] in total.');
  await page.screenshot({ path: 'test-results/look/snippet.png' });
  await dialog.getByRole('button', { name: 'Save snippet' }).click();
  await dialog.getByRole('button', { name: 'Close' }).click();

  await page.keyboard.press('c');
  await page.getByRole('combobox', { name: 'To' }).fill('bo@example.test');
  await page.keyboard.press('Enter');
  const editor = page.locator('.ProseMirror');
  await editor.click();
  await page.keyboard.type(';quo');
  await expect(page.getByRole('listbox', { name: 'Snippets' })).toBeVisible();
  await page.keyboard.press('Enter');
  await expect(page.getByLabel('Subject')).toHaveValue('Your quote');
  await page.keyboard.press('Meta+Enter');
  await expect(page.getByText('Fill in [amount] first')).toBeVisible();
  await page.keyboard.type('€40');
  await expect(editor).toContainText('It costs €40 in total.');
});

test('a click below the message writes above the signature', async ({ page, app }) => {
  await app.gotoApp();
  await app.ready();
  await page.keyboard.press('c');
  const editor = page.locator('.ProseMirror');
  await expect(editor).toContainText('Ada');
  const box = (await editor.boundingBox())!;
  await page.mouse.click(box.x + box.width / 2, box.y + box.height - 12);
  await page.keyboard.type('Hello there');
  const text = await editor.innerText();
  expect(text.indexOf('Hello there')).toBeGreaterThanOrEqual(0);
  expect(text.indexOf('Hello there')).toBeLessThan(text.indexOf('Ada'));
});
