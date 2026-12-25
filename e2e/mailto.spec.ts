import { expect, test } from './fixture/test';

test('mailto: a waiting link opens a filled-in message and is taken once', async ({ page, app }) => {
  await page.addInitScript(() => {
    if (window.top !== window || sessionStorage.getItem('seeded')) return;
    sessionStorage.setItem('seeded', '1');
    localStorage.setItem(
      'fixture:mailto',
      JSON.stringify({
        to: ['grace@example.com'],
        cc: ['ada@example.test'],
        bcc: [],
        subject: 'Hello there',
        body: ['First line', '', 'Second <b>line</b>'].join(String.fromCharCode(10)),
      }),
    );
  });
  await app.gotoApp();
  await expect(page.getByLabel('Subject')).toHaveValue('Hello there');
  await expect(page.getByText('grace@example.com')).toBeVisible();
  const editor = page.locator('.ProseMirror');
  await expect(editor).toContainText('First line');
  await expect(editor).toContainText('Second <b>line</b>');
  await page.reload();
  await app.ready();
  await expect(page.getByLabel('Subject')).toHaveCount(0);
});
