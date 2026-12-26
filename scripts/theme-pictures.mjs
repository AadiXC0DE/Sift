// The app in every theme, for the website:
//   pnpm e2e:bundle && node scripts/theme-pictures.mjs
import { spawn, spawnSync } from 'node:child_process';
import { readdirSync, readFileSync, realpathSync } from 'node:fs';
import { createRequire } from 'node:module';
import { chromium } from '@playwright/test';

const sharp = createRequire(realpathSync('sift-site/node_modules/astro/package.json'))('sharp');
const PORT = Number(process.env.SIFT_E2E_PORT ?? 4399);
const URL = `http://127.0.0.1:${PORT}/e2e/fixture/index.e2e.html?scenario=demo&ai=1&ready=1&platform=windows`;
const up = () =>
  fetch(URL).then(
    (r) => r.ok,
    () => false,
  );
let server;
if (!(await up())) {
  server = spawn('pnpm', ['exec', 'vite', 'preview', '--config', 'e2e/vite.e2e.config.ts', '--bypass-lock'], {
    shell: true,
  });
  while (!(await up())) await new Promise((r) => setTimeout(r, 300));
}
const folder = 'src/features/themes/gallery';
const themes = readdirSync(folder).map((file) => ({
  slug: file.replace('.json', ''),
  name: JSON.parse(readFileSync(`${folder}/${file}`, 'utf8')).name,
}));
// The user's own tabs, as searches the fixture understands.
const tabs = [
  { id: 'clients', name: 'Clients', query: 'from:brightline OR from:mei OR from:samuel' },
  { id: 'bills', name: 'Bills', query: 'from:print works OR from:garden supply' },
  { id: 'family', name: 'Family', query: 'from:karin OR from:anders' },
];
const browser = await chromium.launch();
for (const mode of ['light', 'dark']) {
  const page = await browser.newPage({
    viewport: { width: 1280, height: 800 },
    deviceScaleFactor: 1.5,
    colorScheme: mode,
    timezoneId: 'Europe/Stockholm',
    locale: 'en-GB',
  });
  await page.addInitScript((own) => localStorage.setItem('fixture:tabs', own), JSON.stringify(tabs));
  await page.goto(URL);
  await page.addStyleTag({ content: '.sift-learn-keys { display: none !important }' });
  await page.getByRole('option').first().waitFor();
  const settings = page.getByRole('dialog', { name: 'Settings' });
  const setting = async (tab, ...names) => {
    await page.keyboard.press('Control+,');
    await settings.getByRole('button', { name: tab, exact: true }).click();
    for (const name of names) await settings.getByRole('button', { name, exact: true }).click();
    await settings.getByRole('button', { name: 'Close' }).click();
  };
  await setting('Appearance', 'Own line');
  await page
    .getByRole('group', { name: 'Inbox split' })
    .getByRole('button', { name: /^Clients/ })
    .click();
  await page.getByRole('option').first().click();
  for (const theme of [{ slug: 'sift', name: 'Sift' }, ...themes]) {
    await setting('Appearance', theme.name);
    await page.mouse.move(900, 790);
    await page.waitForTimeout(500);
    await sharp(await page.screenshot({ animations: 'disabled' }))
      .resize(1600)
      .webp({ quality: 84 })
      .toFile(`sift-site/public/theme-${theme.slug}-${mode}.webp`);
  }
  await page.close();
}
await browser.close();
// On Windows, ending the shell would leave the server running.
if (server && process.platform === 'win32') spawnSync('taskkill', ['/pid', String(server.pid), '/t', '/f']);
else server?.kill();
process.exit(0);
