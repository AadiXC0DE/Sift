// Does mail look the way its sender made it? Draws every message of a folder
// twice, as it was written and as Sift shows it, and reports what differs.
//
//   node scripts/mail-render-check.mjs <written> <cleaned> <report>
//
// <cleaned> comes from src-tauri/tests/render_corpus.rs. Nothing is loaded from
// the network: every picture is replaced by one of the size its tag asks for.
import * as engines from '@playwright/test';
import fs from 'node:fs';
import path from 'node:path';

const [written, cleaned, report] = process.argv.slice(2);
const read = (p) => fs.readFileSync(new URL(p, import.meta.url), 'utf8');
const css = read('../src/styles/mail-frame.css');
const shim = read('../src/features/thread-view/mail-shim.js');
fs.mkdirSync(report, { recursive: true });

const picture = `<svg xmlns="http://www.w3.org/2000/svg" width="600" height="300"><rect width="600" height="300" fill="#9ab"/><circle cx="300" cy="150" r="140" fill="#357"/></svg>`;
const frame = (html) =>
  `<!doctype html><html><head><meta name="viewport" content="width=device-width, initial-scale=1"><style>${css}</style></head><body class="sift-mail sift-mail-light">${html}<script data-token="t">${shim}</script></body></html>`;
// The same starting point, so that only the cleaning and the script can differ.
const original = (html) => {
  // The mode nearly all mail is written for, whatever its first line says.
  const doctype =
    '<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.0 Transitional//EN" "http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd">';
  const rest = html
    .replace(/<!doctype[^>]*>/i, '')
    .replace(/<script[\s\S]*?<\/script>/gi, '')
    .replace(/<body([^>]*)class="/i, '<body$1class="sift-mail sift-mail-light ')
    .replace(/<body(?![^>]*class=)/i, '<body class="sift-mail sift-mail-light"');
  const body = /<body/i.test(rest) ? rest : `<body class="sift-mail sift-mail-light">${rest}`;
  return `${doctype}<meta name="viewport" content="width=device-width"><style>${css}</style>${body}`;
};

// WebKit is what the Mac app uses: SIFT_ENGINE=webkit.
const browser = await engines[process.env.SIFT_ENGINE ?? 'chromium'].launch();
const context = await browser.newContext({ deviceScaleFactor: 1 });
await context.route('**/*', (route) => {
  const url = route.request().url();
  if (url.startsWith('about:') || url.startsWith('data:')) return route.continue();
  if (route.request().resourceType() === 'image')
    return route.fulfill({ contentType: 'image/svg+xml', body: picture });
  return route.abort();
});
const page = await context.newPage();
const canvas = await context.newPage();
await canvas.setContent('<canvas></canvas>');

const draw = async (html, width) => {
  await page.setViewportSize({ width, height: 900 });
  await page.setContent(html, { waitUntil: 'load' });
  await page.waitForTimeout(60);
  const facts = await page.evaluate(() => {
    const squashed = [...document.images].filter((i) => {
      const [w, h] = [i.getAttribute('width'), i.getAttribute('height')].map(Number);
      const box = i.getBoundingClientRect();
      if (!(w > 20 && h > 20) || box.width < 20 || box.height < 5) return false;
      // Neither the shape its tag asks for nor the one it has.
      const shape = box.width / box.height;
      return [w / h, i.naturalWidth / i.naturalHeight].every((s) => Math.abs(shape / s - 1) > 0.05);
    }).length;
    return {
      height: Math.round(document.body.getBoundingClientRect().height),
      wide: document.documentElement.scrollWidth - window.innerWidth,
      scale: Number(/scale\((.*)\)/.exec(document.body.style.transform)?.[1] ?? 1),
      words: (document.body.innerText || '').split(/\s+/).filter(Boolean).length,
      squashed,
    };
  });
  return { ...facts, shot: await page.screenshot({ fullPage: true }) };
};

/** The part of the picture, in tiles, that is not the same. */
const difference = (a, b) =>
  canvas.evaluate(
    async ([one, two]) => {
      const load = (src) =>
        new Promise((done) => {
          const i = new Image();
          i.onload = () => done(i);
          i.src = 'data:image/png;base64,' + src;
        });
      const [x, y] = [await load(one), await load(two)];
      const [w, h] = [Math.max(x.width, y.width), Math.min(6000, Math.max(x.height, y.height))];
      const pixels = (i) => {
        const c = Object.assign(document.createElement('canvas'), { width: w, height: h });
        const g = c.getContext('2d');
        g.fillStyle = '#fff';
        g.fillRect(0, 0, w, h);
        g.drawImage(i, 0, 0);
        return g.getImageData(0, 0, w, h).data;
      };
      const [p, q] = [pixels(x), pixels(y)];
      let off = 0;
      for (let i = 0; i < p.length; i += 4)
        if (Math.abs(p[i] - q[i]) + Math.abs(p[i + 1] - q[i + 1]) + Math.abs(p[i + 2] - q[i + 2]) > 60) off++;
      return off / (w * h);
    },
    [a.toString('base64'), b.toString('base64')],
  );

const rows = [];
for (const name of fs.readdirSync(written).filter((f) => f.endsWith('.html'))) {
  const raw = fs.readFileSync(path.join(written, name), 'utf8');
  const clean = fs.readFileSync(path.join(cleaned, name), 'utf8');
  const [a, b] = [await draw(original(raw), 720), await draw(frame(clean), 720)];
  const narrow = await draw(frame(clean), 420);
  const off = await difference(a.shot, b.shot);
  rows.push({
    name,
    off,
    words: b.words - a.words,
    taller: b.height - a.height,
    wide: b.wide,
    narrow: narrow.wide,
    scale: narrow.scale,
    squashed: narrow.squashed,
    height: b.height,
  });
  if (off > 0.02 || narrow.wide > 0 || narrow.squashed || Math.abs(b.words - a.words) > 3) {
    const at = path.join(report, name.replace(/\.html$/, ''));
    fs.writeFileSync(`${at}.1-written.png`, a.shot);
    fs.writeFileSync(`${at}.2-sift.png`, b.shot);
    fs.writeFileSync(`${at}.3-narrow.png`, narrow.shot);
  }
}
await browser.close();
rows.sort((x, y) => y.off - x.off);
fs.writeFileSync(path.join(report, 'rows.json'), JSON.stringify(rows, null, 1));
const count = (test) => rows.filter(test).length;
console.log(`${rows.length} messages`);
console.log(`look different from what was written: ${count((r) => r.off > 0.02)}`);
console.log(`words missing or added: ${count((r) => Math.abs(r.words) > 3)}`);
console.log(`too wide at 720 px: ${count((r) => r.wide > 0)}, at 420 px: ${count((r) => r.narrow > 0)}`);
console.log(`squashed pictures at 420 px: ${count((r) => r.squashed)}`);
for (const r of rows.slice(0, 45))
  console.log(
    `${(r.off * 100).toFixed(1).padStart(5)}%  words ${r.words}  taller ${r.taller}  wide ${r.wide}/${r.narrow}  scale ${r.scale.toFixed(2)}  squashed ${r.squashed}  ${r.name}`,
  );
