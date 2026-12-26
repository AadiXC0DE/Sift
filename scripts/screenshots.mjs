// Pictures of the app for the website and README, from the demo mailbox:
//   pnpm e2e:bundle && node scripts/screenshots.mjs
// Chromium draws the same interface as the app, without its window frame.
import { spawn, spawnSync } from 'node:child_process';
import { readFileSync, realpathSync } from 'node:fs';
import { createRequire } from 'node:module';
import { chromium } from '@playwright/test';

// Astro brings sharp; the app itself has no use for it.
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
const browser = await chromium.launch();

async function open(theme) {
  const page = await browser.newPage({
    // As wide as it is on the site, so that nothing jumps when the app takes over.
    viewport: { width: 1200, height: 750 },
    deviceScaleFactor: 2,
    colorScheme: theme,
    timezoneId: 'Europe/Stockholm',
    locale: 'en-GB',
  });
  await page.goto(URL);
  await page.addStyleTag({ content: '.sift-learn-keys { display: none !important }' });
  await page.getByRole('option').first().click();
  await page.mouse.move(900, 740);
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
  await page.mouse.move(900, 740);
  await page.getByRole('group', { name: 'Suggested replies' }).waitFor();
  await page.waitForTimeout(400);
  await save(page, `sift-site/public/ai-inbox-${theme}.webp`);
  if (theme === 'light') await save(page, 'docs/images/sift-inbox.png');
  // On a phone only the list can be read.
  const list = await page.getByRole('listbox').first().boundingBox();
  const clip = { x: list.x, y: 0, width: list.width, height: (list.width * 4) / 3 };
  await sharp(await page.screenshot({ animations: 'disabled', clip }))
    .resize(780, 1040)
    .webp({ quality: 88 })
    .toFile(`sift-site/public/hero-phone${theme === 'dark' ? '-dark' : ''}.webp`);
  await page.close();
}
// The pictures that links to the site show.
const card = await browser.newPage({ viewport: { width: 1200, height: 630 }, deviceScaleFactor: 1 });
const data = (path, type) => `data:${type};base64,${readFileSync(path).toString('base64')}`;
const shot = data('sift-site/public/ai-inbox-light.webp', 'image/webp');
const display = data('sift-site/public/fonts/funnel-display.woff2', 'font/woff2');
const cards = {
  og: 'Mail, sifted.',
  'og-compare': 'How Sift compares',
  'og-download': 'Download Sift',
  'og-connect': 'Connect Gmail',
  'og-privacy': 'There is no server.',
};
for (const [name, words] of Object.entries(cards)) {
  await card.setContent(`<style>
    @font-face { font-family: Funnel; src: url(${display}); font-weight: 300 800 }
    body { margin: 0; overflow: hidden; height: 630px; color: #fff; font-family: Funnel;
      background: #1d53e4 }
    div { display: flex; gap: 13px; align-items: center; padding: 44px 64px 0; font-size: 30px; font-weight: 600; letter-spacing: -.02em }
    h1 { margin: 22px 0 0 59px; font-size: 118px; font-weight: 600; line-height: 1; letter-spacing: -.055em; white-space: nowrap }
    .shot { display: block; width: 1072px; margin: 34px 64px 0; border-radius: 14px; box-shadow: 0 0 0 1px rgb(13 18 32/.12), 0 40px 80px -24px rgb(13 18 32/.5) }
  </style><div><svg viewBox="0 0 100 100" width="44"><path fill="#fff" d="M50 0C89 0 100 11 100 50S89 100 50 100 0 89 0 50 11 0 50 0Z"/><path fill="#1d53e4" d="M14.5 47a27 27 0 0 1 54 0ZM31.5 53a27 27 0 0 0 54 0Z"/></svg>Sift</div><h1>${words}</h1><img class="shot" src="${shot}">`);
  await card.evaluate(() => document.fonts.ready);
  await card.waitForTimeout(300);
  await save(card, `sift-site/public/${name}.png`);
}
await browser.close();
// On Windows, ending the shell would leave the server running.
if (server && process.platform === 'win32') spawnSync('taskkill', ['/pid', String(server.pid), '/t', '/f']);
else server?.kill();
process.exit(0);
