// The real interface with the made-up mailbox, for the front page of the site:
//   node scripts/site-demo.mjs
// The site is built without the app's packages, so the result is kept in its
// `public` folder. Run it again before a release.
import { cpSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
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
      // In the page the app must not move what is around it, and it gets the
      // focus only once somebody uses it (sift-site/src/scripts/demo.ts).
      const keep = (proto, name) => {
        const own = proto[name];
        proto[name] = function (...given) {
          if (parent !== window && name === 'focus' && !window.awake) return;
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
