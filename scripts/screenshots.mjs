// Pictures of the app for the website and README, from the demo mailbox:
//   pnpm e2e:bundle && node scripts/screenshots.mjs
// Chromium draws the same interface as the app, without its window frame.
import { spawn } from 'node:child_process';
import { chromium } from '@playwright/test';

const PORT = 4399;
const URL = `http://127.0.0.1:${PORT}/e2e/fixture/index.e2e.html?scenario=demo&ai=1&platform=windows`;
const up = () =>
  fetch(URL).then(
    (r) => r.ok,
    () => false,
  );

let server;
if (!(await up())) {
  server = spawn('pnpm', ['exec', 'vite', 'preview', '--config', 'e2e/vite.e2e.config.ts'], { shell: true });
  while (!(await up())) await new Promise((r) => setTimeout(r, 300));
}
const browser = await chromium.launch();

async function open(theme) {
  const page = await browser.newPage({
    viewport: { width: 1280, height: 800 },
    deviceScaleFactor: 2,
    colorScheme: theme,
    timezoneId: 'Europe/Stockholm',
    locale: 'en-GB',
  });
  await page.goto(URL);
  await page.addStyleTag({ content: '.sift-learn-keys { display: none !important }' });
  await page.getByRole('option').first().click();
  await page.waitForTimeout(900);
  return page;
}
const save = (page, path, type = 'png') => page.screenshot({ path, type, animations: 'disabled' });

for (const theme of ['light', 'dark']) {
  const page = await open(theme);
  await save(page, `sift-site/public/app-${theme}.png`);
  if (theme === 'light') await save(page, 'docs/images/sift-inbox.png');
  await page.keyboard.press('m');
  await page.getByText('It can miss things').waitFor();
  await save(page, `sift-site/public/ai-summary-${theme}.png`);
  await page.keyboard.press('Control+j');
  await page.getByLabel('Question').fill('What needs my signature?');
  await page.keyboard.press('Enter');
  await page.locator('.sift-ai-rows button').first().click();
  await page.waitForTimeout(700);
  await save(page, `sift-site/public/ai-ask-${theme}.png`);
  await page.close();
}
await browser.close();
server?.kill();
process.exit(0);
