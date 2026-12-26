// The real interface with the made-up mailbox, for the front page of the site:
//   node scripts/site-demo.mjs
// The site is built without the app's packages, so the result is kept in its
// `public` folder. Run it again before a release.
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { extname, join } from 'node:path';
import { chromium } from '@playwright/test';
import {
  cpSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  realpathSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import { build } from 'vite';

const work = 'node_modules/.site-demo';
const out = 'sift-site/public/demo';
const SCRIPTS = [
  'cyrillic',
  'cyrillic-ext',
  'greek',
  'greek-ext',
  'vietnamese',
  'math',
  'symbols',
  'latin-ext',
];
rmSync(work, { recursive: true, force: true });
await build({
  configFile: 'e2e/vite.e2e.config.ts',
  base: '/demo/',
  logLevel: 'warn',
  build: { outDir: work, sourcemap: false },
});
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
cpSync(`${work}/assets`, `${out}/assets`, {
  recursive: true,
  // The page shows English; other scripts of the optional fonts aren't needed.
  filter: (file) => !(file.endsWith('.woff2') && SCRIPTS.some((name) => file.includes(`-${name}-`))),
});
const html = readFileSync(`${work}/e2e/fixture/index.e2e.html`, 'utf8')
  .replace(/<title>.*?<\/title>/, '<title>Sift with a made-up mailbox</title>')
  .replace(
    '<head>',
    `<head>
    <meta name="robots" content="noindex" />
    <script>
      // Every visit starts with the same mailbox.
      for (const key of Object.keys(localStorage)) if (/^(fixture:|sift:)/.test(key)) localStorage.removeItem(key);
      // The picture of the app on the page was taken at this time, in English.
      const Own = Date;
      const ahead = new Own(2026, 11, 17, 17, 30) - Own.now();
      window.Date = class Date extends Own {
        constructor(...given) {
          super(...(given.length ? given : [Own.now() + ahead]));
        }
        static now() {
          return Own.now() + ahead;
        }
      };
      for (const name of ['toLocaleString', 'toLocaleDateString', 'toLocaleTimeString']) {
        const own = Own.prototype[name];
        Own.prototype[name] = function (language, options) {
          return own.call(this, language ?? 'en-US', options);
        };
      }
      const Format = Intl.DateTimeFormat;
      Intl.DateTimeFormat = Object.assign(
        function (language, options) {
          return new Format(language ?? 'en-US', options);
        },
        { supportedLocalesOf: Format.supportedLocalesOf, prototype: Format.prototype },
      );
      // In the page the app must not move what is around it, and it gets the
      // focus only once somebody uses it (sift-site/src/scripts/demo.ts).
      const keep = (proto, name) => {
        const own = proto[name];
        proto[name] = function (...given) {
          if (name === 'focus' && !window.awake) return;
          const { scrollX: left, scrollY: top } = parent;
          own.apply(this, given);
          // The page scrolls smoothly, so it only begins to move here.
          if (parent !== window) parent.scrollTo({ left, top, behavior: 'instant' });
        };
      };
      keep(HTMLElement.prototype, 'focus');
      keep(Element.prototype, 'scrollIntoView');
    </script>`,
  );
writeFileSync(`${out}/index.html`, html);
rmSync(work, { recursive: true, force: true });
let bytes = 0;
for (const file of readdirSync(`${out}/assets`)) bytes += statSync(`${out}/assets/${file}`).size;
console.log(`demo: ${(bytes / 1024 / 1024).toFixed(1)} MB in ${readdirSync(`${out}/assets`).length} files`);

// The pictures that are there before the app is: of this very page, in the same
// state and size as on the site, so that nobody sees one take the other's place.
const sharp = createRequire(realpathSync('sift-site/node_modules/astro/package.json'))('sharp');
const TYPES = {
  '.html': 'text/html',
  '.js': 'text/javascript',
  '.css': 'text/css',
  '.woff2': 'font/woff2',
  '.png': 'image/png',
};
const server = createServer((request, answer) => {
  const file = join('sift-site/public', new URL(request.url, 'http://x').pathname);
  try {
    const body = readFileSync(file);
    answer.writeHead(200, { 'content-type': TYPES[extname(file)] ?? 'application/octet-stream' }).end(body);
  } catch {
    answer.writeHead(404).end();
  }
}).listen(0);
const browser = await chromium.launch();
for (const mode of ['light', 'dark']) {
  const page = await browser.newPage({
    viewport: { width: 1200, height: 750 },
    deviceScaleFactor: 2,
    colorScheme: mode,
  });
  await page.goto(
    `http://localhost:${server.address().port}/demo/index.html?scenario=demo&ai=1&ready=1&platform=windows`,
  );
  await page.addStyleTag({ content: '.sift-learn-keys { display: none !important }' });
  await page.locator('[data-testid="row-w-contract"]').evaluate((row) => row.click());
  await page.getByRole('group', { name: 'Suggested replies' }).waitFor();
  await page.waitForTimeout(900);
  const shot = await page.screenshot({ animations: 'disabled' });
  await sharp(shot).webp({ quality: 88 }).toFile(`sift-site/public/ai-inbox-${mode}.webp`);
  // On a phone only the list can be read.
  const list = await page.getByRole('listbox').first().boundingBox();
  const clip = { x: list.x, y: 0, width: list.width, height: (list.width * 4) / 3 };
  await sharp(await page.screenshot({ animations: 'disabled', clip }))
    .resize(780, 1040)
    .webp({ quality: 88 })
    .toFile(`sift-site/public/hero-phone${mode === 'dark' ? '-dark' : ''}.webp`);
}
await browser.close();
server.close();
process.exit(0);
