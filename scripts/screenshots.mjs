// Pictures of the app for the website and README, from the demo mailbox:
//   pnpm e2e:bundle && node scripts/screenshots.mjs
// Chromium draws the same interface as the app, without its window frame.
import { spawn, spawnSync } from 'node:child_process';
import { readFileSync, realpathSync } from 'node:fs';
import { createRequire } from 'node:module';
import { chromium } from '@playwright/test';

// Astro brings sharp; the app itself has no use for it.
const sharp = createRequire(realpathSync('sift-site/node_modules/astro/package.json'))('sharp');

const PORT = 4399;
const URL = `http://127.0.0.1:${PORT}/e2e/fixture/index.e2e.html?scenario=demo&ai=1&ready=1&platform=windows`;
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
  await page.mouse.move(900, 790);
  await page.waitForTimeout(900);
  return page;
}
async function save(page, path) {
  const image = sharp(await page.screenshot({ animations: 'disabled' }));
  await (path.endsWith('.webp') ? image.webp({ quality: 88 }) : image.png({ palette: true })).toFile(path);
}

for (const theme of ['light', 'dark']) {
  const page = await open(theme);
  await page
    .getByRole('option', { name: /Jonas Weber/ })
    .first()
    .click();
  await page.mouse.move(900, 790);
  await page.getByRole('group', { name: 'Suggested replies' }).waitFor();
  await page.waitForTimeout(400);
  await save(page, `sift-site/public/ai-inbox-${theme}.webp`);
  if (theme === 'light') await save(page, 'docs/images/sift-inbox.png');
  await page.keyboard.press('r');
  await page.locator('.sift-ghost').waitFor();
  await page.waitForTimeout(900);
  await save(page, `sift-site/public/ai-reply-${theme}.webp`);
  await page.keyboard.press('Escape');
  await page.keyboard.press('Escape');
  await page.waitForTimeout(400);
  await page.keyboard.press('Control+k');
  await page.keyboard.type('archive the newsletters I never opened');
  await page.keyboard.press('Enter');
  await page.getByRole('list', { name: 'What will change' }).waitFor();
  await page.waitForTimeout(400);
  await save(page, `sift-site/public/ai-do-${theme}.webp`);
  await page.keyboard.press('Escape');
  await page.waitForTimeout(300);
  await page.keyboard.press('/');
  await page.keyboard.type('How long do I have to terminate the contract?');
  await page.keyboard.press('Enter');
  await page.getByText('It can miss things').waitFor();
  await page.locator('.sift-cite').first().click();
  await page.waitForTimeout(700);
  await save(page, `sift-site/public/ai-ask-${theme}.webp`);
  await page.keyboard.press('Escape');
  await page.getByTestId('nav-calendar').click();
  await page.getByRole('button', { name: /Quarter numbers/ }).click();
  await page.getByRole('button', { name: 'Prepare' }).click();
  await page.getByText('It can miss things').waitFor();
  await page.locator('.sift-ai-rows button').last().click();
  await page.mouse.move(900, 790);
  await page.waitForTimeout(700);
  await save(page, `sift-site/public/ai-calendar-${theme}.webp`);
  await page.close();
}
// The picture links to the site show.
const card = await browser.newPage({ viewport: { width: 1200, height: 630 }, deviceScaleFactor: 1 });
const shot = readFileSync('sift-site/public/ai-inbox-light.webp').toString('base64');
const logo = readFileSync('sift-site/public/logo.png').toString('base64');
await card.setContent(`<body style="margin:0;overflow:hidden;background:#fafaf9;color:#1f1f1d;font-family:'Segoe UI Variable Display','Segoe UI',system-ui">
  <div style="display:flex;align-items:center;gap:14px;padding:56px 64px 0;font-size:30px;font-weight:700">
    <img src="data:image/png;base64,${logo}" width="44" style="border-radius:11px">Sift</div>
  <div style="padding:18px 64px 0;font-size:62px;font-weight:700;line-height:1.02;letter-spacing:-.04em">Gmail, without the browser tab.</div>
  <img src="data:image/webp;base64,${shot}" style="display:block;width:1072px;margin:40px 64px 0;border:1px solid #dcdcd8;border-radius:14px;box-shadow:0 24px 48px -16px rgb(31 31 29/.25)">`);
await card.waitForTimeout(300);
await save(card, 'sift-site/public/og.png');
await browser.close();
// On Windows, ending the shell would leave the server running.
if (server && process.platform === 'win32') spawnSync('taskkill', ['/pid', String(server.pid), '/t', '/f']);
else server?.kill();
process.exit(0);
