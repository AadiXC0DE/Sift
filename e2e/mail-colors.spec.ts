import type { Page } from '@playwright/test';
import { expect, test } from './fixture/test';

const DEMO = '/e2e/fixture/index.e2e.html?scenario=demo&ai=1&ready=1&platform=windows';

/** Half done for dark mode, as many newsletters are: the words turn white and the page doesn't. */
const HALF = `<style data-body="night" data-body-id=""></style>
  <style>.t{color:#222}.night .deep{background:#101828;color:#fff}
  :root{color-scheme:light dark}
  @media (prefers-color-scheme: dark){.t{color:#f2f2f2 !important}}</style>
  <p class="t">Your order is on its way</p><p class="deep">Free returns</p>`;

async function openWith(page: Page, html: string) {
  await page.goto(DEMO);
  await page.getByRole('option').first().waitFor();
  await page.evaluate((body) => {
    for (const key of Object.keys(localStorage)) {
      const saved = localStorage.getItem(key)!;
      if (!saved.includes('"messages"')) continue;
      const db = JSON.parse(saved);
      for (const m of db.messages) m.html = body;
      localStorage.setItem(key, JSON.stringify(db));
    }
  }, html);
  await page.reload();
  await page
    .getByRole('option', { name: /Jonas Weber/ })
    .first()
    .click();
  return page.frameLocator('iframe[title="Email"]').first();
}

for (const colorScheme of ['light', 'dark'] as const) {
  test(`mail colors: a message on a white page keeps the colors for it, app in ${colorScheme}`, async ({
    page,
  }) => {
    await page.emulateMedia({ colorScheme });
    const mail = await openWith(page, HALF);
    await expect(mail.locator('body')).toHaveCSS('background-color', 'rgb(255, 255, 255)');
    await expect(mail.locator('.t')).toHaveCSS('color', 'rgb(34, 34, 34)');
    // A style about the page's own class still finds it.
    await expect(mail.locator('.deep')).toHaveCSS('background-color', 'rgb(16, 24, 40)');
  });
}

const BLOCKED = 'data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7';

test('mail colors: white words stay readable without the picture behind them', async ({ page }) => {
  const mail = await openWith(
    page,
    `<style>html{color:#222}</style><div class="gone" style="background:url(${BLOCKED})"><p style="color:#fff">Summer sale</p></div>
     <div class="fine" style="background:url(${BLOCKED})"><p style="color:#222">Dark words</p></div>`,
  );
  await expect(mail.locator('.gone')).toHaveCSS('background-color', 'rgb(75, 85, 99)');
  await expect(mail.locator('.fine')).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
});

test('mail colors: a message that colors only the root keeps its dark page', async ({ page }) => {
  const mail = await openWith(page, '<style>html{background:#101828}p{color:#fff}</style><p>Night</p>');
  await expect(mail.locator('body')).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
  await expect(mail.locator('html')).toHaveCSS('background-color', 'rgb(16, 24, 40)');
});
