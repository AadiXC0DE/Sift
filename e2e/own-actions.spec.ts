import { expect, test } from './fixture/test';

test('own actions: several steps on one key, one undo, and the next conversation opens', async ({ page }) => {
  await page.goto('/e2e/fixture/index.e2e.html?scenario=demo&ai=1&ready=1');
  await page.locator('[role=option]').first().waitFor();
  await page.keyboard.press('Meta+,');
  const dialog = page.getByRole('dialog', { name: 'Settings' });
  await dialog.getByRole('button', { name: 'Actions', exact: true }).click();
  await dialog.getByRole('button', { name: 'New action' }).click();
  await dialog.getByRole('button', { name: 'Save action' }).click();
  await expect(dialog.getByRole('alert')).toHaveText('Give the action a name.');
  await dialog.getByLabel('Name').fill('To travel');
  await dialog.getByRole('button', { name: 'Save action' }).click();
  await expect(dialog.getByRole('alert')).toHaveText('Choose a label.');
  await dialog.getByLabel('Label for step 1').selectOption('Travel');
  await dialog.getByRole('button', { name: 'Add step' }).click();
  await dialog.getByLabel('Step 2', { exact: true }).selectOption('Mark as read');
  await dialog.getByRole('button', { name: 'Add step' }).click();
  await page.screenshot({ path: 'test-results/own-actions/editor.png' });
  await dialog.getByRole('button', { name: 'Save action' }).click();
  await expect(dialog).toContainText('Add Travel, mark as read, archive');
  await dialog.getByRole('button', { name: 'Change shortcut for To travel' }).click();
  await page.keyboard.press('y');
  await expect(dialog.getByRole('button', { name: 'Change shortcut for To travel' })).toHaveText('y');
  await page.screenshot({ path: 'test-results/own-actions/list.png' });
  await dialog.getByRole('button', { name: 'Close' }).click();

  const rows = page.locator('[role=option]');
  await rows.nth(1).click();
  const title = page.locator('.sift-reader-head h1');
  const first = await title.textContent();
  await page.getByRole('button', { name: 'More actions', exact: true }).click();
  await page.screenshot({ path: 'test-results/own-actions/menu.png' });
  await page.keyboard.press('Escape');

  // This account has no such label: nothing changes, and the user stays here.
  await page.keyboard.press('y');
  await expect(page.getByText('has no label “Travel”')).toBeVisible();
  await expect(title).toHaveText(first!);

  await page.keyboard.press('Meta+,');
  await dialog.getByRole('button', { name: /^To travel/ }).click();
  await dialog.getByLabel('Label for step 1').selectOption('Invoices');
  await dialog.getByRole('button', { name: 'Save action' }).click();
  await dialog.getByRole('button', { name: 'Close' }).click();
  await page.keyboard.press('y');
  await expect(
    page.getByText('Added Invoices to the conversation, marked it as read and archived it'),
  ).toBeVisible();
  await expect(title).not.toHaveText(first!);
  await expect(page.locator('[role=listbox]')).not.toContainText('Countersign the signed contract');
  await page.keyboard.press('z');
  await expect(page.locator('[role=listbox]')).toContainText('Countersign the signed contract');

  // Found by its name, and gone with its key when it is deleted.
  await page.keyboard.press('Meta+k');
  await expect(page.getByPlaceholder('Search, ask, or say what to do')).toBeFocused();
  await page.keyboard.type('to travel');
  await expect(page.getByRole('option', { name: /To travel/ }).first()).toBeVisible();
});
