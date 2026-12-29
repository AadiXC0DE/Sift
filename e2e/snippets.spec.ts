import { expect, test } from './fixture/test';
import { drafts, outbox } from './fixture/helpers';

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
  // The subject it brought is saved with the message, not only shown.
  await expect.poll(async () => (await drafts(page))[0]?.subject).toBe('Your quote');
});

test('snippets: a preview shows names filled in, and what was not saved is kept', async ({ page, app }) => {
  await app.gotoApp();
  await app.ready();
  await page.keyboard.press('Meta+,');
  const dialog = page.getByRole('dialog', { name: 'Settings' });
  await dialog.getByRole('button', { name: 'Snippets', exact: true }).click();
  const add = async (name: string, text: string) => {
    await dialog.getByRole('button', { name: 'New snippet' }).click();
    await dialog.getByLabel('Name').fill(name);
    await dialog.getByLabel('Text', { exact: true }).fill(text);
  };
  await add('thanks', 'Thank you ');
  await dialog.getByRole('button', { name: 'First name' }).click();
  await dialog.getByRole('button', { name: 'Gap' }).click();
  await page.keyboard.type('reason');
  await expect(dialog.getByLabel('Text', { exact: true })).toHaveValue('Thank you {first_name}[reason]');
  await expect(dialog.getByRole('region', { name: 'Preview' })).toContainText('Thank you Annareason');
  await dialog.getByRole('button', { name: 'Save snippet' }).click();
  await add('bye', 'See you soon');
  await dialog.getByRole('button', { name: /;thanks/ }).click();
  await expect(dialog.getByLabel('Name')).toHaveValue('thanks');
  await dialog.getByRole('button', { name: /New Not saved/ }).click();
  await expect(dialog.getByLabel('Text', { exact: true })).toHaveValue('See you soon');
  await dialog.getByRole('button', { name: 'Save snippet' }).click();
  await expect(dialog.getByRole('listitem')).toHaveCount(2);
  await dialog.getByRole('button', { name: 'Delete' }).click();
  await expect(dialog.getByRole('listitem')).toHaveCount(1);
});

test('snippets: Escape puts the list away and leaves the message open', async ({ page, app }) => {
  await page.addInitScript(() => {
    if (window.parent === window) {
      localStorage.setItem('fixture:snippets', JSON.stringify([{ name: 'intro', body: 'Hello' }]));
    }
  });
  await app.gotoApp();
  await app.ready();
  await page.keyboard.press('c');
  const editor = page.locator('.ProseMirror');
  await editor.click();
  await page.keyboard.type(';in');
  const list = page.getByRole('listbox', { name: 'Snippets' });
  await expect(list).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(list).toHaveCount(0);
  await page.keyboard.type('t');
  await expect(editor).toContainText(';int');
  await expect(list).toHaveCount(0);
});

test('a link is written under its button, and gets the https it lacks', async ({ page, app }) => {
  await app.gotoApp();
  await app.ready();
  await page.keyboard.press('c');
  const editor = page.locator('.ProseMirror');
  await editor.click();
  await page.keyboard.type('here');
  await page.keyboard.press('Shift+Home');
  await page.getByRole('button', { name: 'Link', exact: true }).click();
  await page.getByLabel('Link URL').fill('example.com/a');
  await page.keyboard.press('Enter');
  await expect(editor.getByRole('link', { name: 'here' })).toHaveAttribute('href', 'https://example.com/a');
  await page.getByRole('button', { name: 'Link', exact: true }).click();
  await expect(page.getByLabel('Link URL')).toHaveValue('https://example.com/a');
  await page.keyboard.press('Escape');
  await expect(page.getByLabel('Link URL')).toHaveCount(0);
  await expect(editor).toBeFocused();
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

test('snippets: a subject with a name nobody filled in does not leave', async ({ page, app }) => {
  await app.gotoApp();
  await app.ready();
  await page.keyboard.press('Meta+,');
  const dialog = page.getByRole('dialog', { name: 'Settings' });
  await dialog.getByRole('button', { name: 'Snippets', exact: true }).click();
  await dialog.getByRole('button', { name: 'New snippet' }).click();
  await dialog.getByLabel('Name').fill('hello');
  await dialog.getByLabel('Subject, for a new message').fill('For {first_name}');
  await dialog.getByLabel('Text', { exact: true }).fill('Good to meet you.');
  await dialog.getByRole('button', { name: 'Save snippet' }).click();
  await dialog.getByRole('button', { name: 'Close' }).click();

  await page.keyboard.press('c');
  // An address without a name.
  await page.getByRole('combobox', { name: 'To' }).fill('bo@example.test');
  await page.keyboard.press('Enter');
  await page.locator('.ProseMirror').click();
  await page.keyboard.type(';hel');
  await expect(page.getByRole('listbox', { name: 'Snippets' })).toBeVisible();
  await page.keyboard.press('Enter');
  await expect(page.getByLabel('Subject')).toHaveValue('For {first_name}');
  await page.keyboard.press('Meta+Enter');
  await expect(page.getByText('Fill in {first_name} in the subject first')).toBeVisible();
  expect(await outbox(page)).toHaveLength(0);
  await page.keyboard.type('Bo');
  await expect(page.getByLabel('Subject')).toHaveValue('For Bo');
  await page.keyboard.press('Meta+Enter');
  await expect.poll(async () => (await outbox(page)).map((o) => o.subject)).toEqual(['For Bo']);
});
