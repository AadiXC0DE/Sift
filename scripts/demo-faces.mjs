/**
 * Draws the logos of the made-up companies in the demo mailbox, as Sift would
 * keep them: 96 pixels square, with a word on what goes behind them.
 *
 *   node scripts/demo-faces.mjs
 *
 * `src-tauri/assets/demo-faces.json` is read by the demo mailbox and by the
 * browser fixture, which also runs on the website.
 */
import { writeFileSync } from 'node:fs';
import { chromium } from '@playwright/test';
import { format } from 'prettier';

const fill = (color, inside) => `<rect width="96" height="96" fill="${color}"/>${inside}`;
const line = (color, width, d, more = '') =>
  `<path d="${d}" fill="none" stroke="${color}" stroke-width="${width}" stroke-linecap="round" stroke-linejoin="round" ${more}/>`;

/** `look` is one of `picture::Look`. */
const LOGOS = {
  // The mark printers put in a corner to line up their colours.
  'printworks.example': [
    'light',
    `<g fill="none" stroke="#16181d" stroke-width="6.5"><circle cx="48" cy="48" r="20"/>
     <path d="M48 15v66M15 48h66"/></g><circle cx="48" cy="48" r="8.5" fill="#16181d"/>`,
  ],
  // A house that stands on the water.
  'harborproperties.example': [
    'full',
    fill(
      '#17365c',
      `<path d="M48 20 72 42v14H24V42Z" fill="#fff"/><path d="M42 56V44h12v12Z" fill="#17365c"/>
       ${line('#7fb4e6', 5.5, 'M20 67q7-6 14 0t14 0 14 0 14 0')}`,
    ),
  ],
  'typeweekly.example': [
    'pale',
    fill('#fbf6ec', `<path d="M69 21H43a18 18 0 0 0 0 36h4v20h7.5V28.5H61V77h7.5V28.5H69Z" fill="#d23b2a"/>`),
  ],
  'deploy.example': [
    'deep',
    fill(
      '#0c1016',
      `${line('#3ddc97', 9, 'M27 49 48 28l21 21')}${line('#3ddc97', 9, 'M27 69 48 48l21 21', 'opacity=".45"')}`,
    ),
  ],
  'storage.example': [
    'any',
    `<path d="M31 70a16 16 0 0 1-2-31.900A21 21 0 0 1 69.500 43 13.700 13.700 0 0 1 68 70Z" fill="#2f86f0"/>`,
  ],
  // Rails that meet far away.
  'railtickets.example': [
    'full',
    fill(
      '#cf2233',
      `<g stroke="#fff" fill="none" stroke-linecap="round"><path d="M41 20 27 76M55 20l14 56" stroke-width="7"/>
       <path d="M40 34h16M36 49h24M32 65h32" stroke-width="5.500"/></g>`,
    ),
  ],
  'gardensupply.example': [
    'any',
    `<path d="M48 80V46" stroke="#2f9e55" stroke-width="7" stroke-linecap="round"/>
     <path d="M47 53C24 54 16 41 16 24c20 0 32 9 31 29Z" fill="#2f9e55"/>
     <path d="M49 44c0-17 11-26 31-26 0 17-10 28-31 26Z" fill="#63c57f"/>`,
  ],
  // The Slow Letter: a snail.
  'slowletter.example': [
    'full',
    fill(
      '#f0b63f',
      `${line('#3a2412', 6.5, 'M17 70h50q9 0 9-10V41')}
       <circle cx="43" cy="47" r="20" fill="#3a2412"/>
       ${line('#f0b63f', 4.5, 'M43 47a4 4 0 0 1 4 4 8 8 0 0 1-15-4 12 12 0 0 1 24 0')}
       ${line('#3a2412', 5, 'M76 41l-5-10M76 41l6-9')}`,
    ),
  ],
  'bergdental.example': [
    'full',
    fill(
      '#159a9c',
      `<path d="M33 24c7-3 10 2 15 2s8-5 15-2c10 4 11 17 7 28-4 10-4 22-9 22-6 0-4-18-13-18s-7 18-13 18c-5 0-5-12-9-22-4-11-3-24 7-28Z" fill="#fff"/>`,
    ),
  ],
  // White on nothing, as many sites have it.
  'meridianhotels.example': [
    'dark',
    `<g fill="none" stroke="#fff" stroke-width="5"><circle cx="48" cy="48" r="30"/>
     <ellipse cx="48" cy="48" rx="12.500" ry="30"/><path d="M18 48h60"/></g>`,
  ],
  'plotline.example': [
    'any',
    `${line('#8257e6', 9, 'M18 66 37 42l15 13 21-26')}<circle cx="75" cy="27" r="9" fill="#f2668b"/>`,
  ],
  'framework.example': [
    'pale',
    fill(
      '#ffffff',
      `<g fill="none" stroke="#1b1d22" stroke-width="8"><path d="M38 22H22v52h16M58 22h16v52H58"/></g>
       <rect x="40" y="40" width="16" height="16" fill="#ff6b2c"/>`,
    ),
  ],
  'cedarco.example': [
    'full',
    fill(
      '#1f4a3d',
      `<path d="m48 15 15 20h-8l13 17h-9l14 18H52v11h-8V70H23l14-18h-9l13-17h-8Z" fill="#f1e6cf"/>`,
    ),
  ],
  'kettle.example': [
    'deep',
    fill(
      '#141414',
      `<g fill="none" stroke="#4b4b4b" stroke-width="2"><circle cx="48" cy="48" r="36"/><circle cx="48" cy="48" r="28.500"/></g>
       <circle cx="48" cy="48" r="20" fill="#ff7a3d"/><circle cx="48" cy="48" r="5" fill="#141414"/>`,
    ),
  ],
  // Two walls of rock and the water between them.
  'fjordbank.example': [
    'full',
    fill(
      '#0f5fa8',
      `<path d="M0 26 40 66 0 96Z" fill="#5fa8e2"/><path d="M96 10 44 66l52 30Z" fill="#d9ecfb"/>`,
    ),
  ],
  // A needle that points north.
  'halden.example': [
    'light',
    `<circle cx="48" cy="48" r="31" fill="none" stroke="#1d1f1b" stroke-width="6"/>
     <path d="M62 27 55 55 41 41Z" fill="#e4572e"/><path d="M34 69l7-28 14 14Z" fill="#1d1f1b"/>`,
  ],
  'lumenlamps.example': [
    'full',
    fill(
      '#ffd440',
      `<path d="M48 14v14" stroke="#23201a" stroke-width="6"/><path d="M20 58a28 28 0 0 1 56 0Z" fill="#23201a"/>
       <path d="M36 66a12 12 0 0 0 24 0Z" fill="#fff"/>`,
    ),
  ],
  // The tail of a plane, going up.
  'aerolane.example': [
    'full',
    fill(
      '#1b2f6e',
      `<path d="M20 70 58 24h16L62 70H48l5-22-17 22Z" fill="#fff"/><path d="M66 54h12l-4 16H62Z" fill="#ff8a5c"/>`,
    ),
  ],
  'hearthloom.example': [
    'pale',
    fill(
      '#f7ece2',
      `<path d="M22 76V46a26 26 0 0 1 52 0v30H60V48a12 12 0 0 0-24 0v28Z" fill="#b4532a"/>
       <path d="M48 56c7 7 8 11 8 14a8 8 0 0 1-16 0c0-3 1-7 8-14Z" fill="#e8963c"/>`,
    ),
  ],
  // A set table, from above.
  'tavolo.example': [
    'light',
    `<circle cx="48" cy="48" r="22" fill="none" stroke="#5c1a33" stroke-width="7"/><circle cx="48" cy="48" r="8" fill="#5c1a33"/>
     <path d="M14 24v48M82 24v48" stroke="#5c1a33" stroke-width="7" stroke-linecap="round"/>`,
  ],
  'quillo.example': [
    'full',
    fill(
      '#6a4be0',
      `<path d="M73 22C43 23 27 40 29 66c26 0 43-14 44-44Z" fill="#fff"/>${line('#6a4be0', 4.5, 'M58 38 24 73')}${line('#fff', 5, 'M29 67l-8 9')}`,
    ),
  ],
  'nordhamn.example': [
    'any',
    `<path d="M20 74V26l56 48V22" fill="none" stroke="#1e9a8a" stroke-width="13" stroke-linejoin="bevel"/>`,
  ],
};

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 96, height: 96 } });
const faces = [];
for (const [domain, [look, inside]] of Object.entries(LOGOS)) {
  await page.setContent(
    `<style>body{margin:0}svg{display:block}</style>
     <svg xmlns="http://www.w3.org/2000/svg" width="96" height="96">${inside}</svg>`,
  );
  const png = await page.screenshot({ omitBackground: true });
  faces.push({ domain, look, png: png.toString('base64') });
}
await browser.close();
const out = 'src-tauri/assets/demo-faces.json';
const text = await format(JSON.stringify(faces), { parser: 'json' });
writeFileSync(out, text);
console.log(`${faces.length} logos, ${Math.round(text.length / 1024)} KB`);
