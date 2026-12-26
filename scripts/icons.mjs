// Sift's mark in every size and format, from one drawing:
//   node scripts/icons.mjs
// A disc cut through and its halves moved apart: sorted, and an S.
import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdtempSync, readdirSync, realpathSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const sharp = createRequire(realpathSync('sift-site/node_modules/astro/package.json'))('sharp');

const TILE = 'M50 0C89 0 100 11 100 50S89 100 50 100 0 89 0 50 11 0 50 0Z';
const HALVES = ['M14.5 47a27 27 0 0 1 54 0Z', 'M31.5 53a27 27 0 0 0 54 0Z'];
/** `room` is left free around the tile, as macOS wants it. */
const mark = (room = 0) =>
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${-room} ${-room} ${100 + 2 * room} ${100 + 2 * room}">` +
  `<path fill="#1d53e4" d="${TILE}"/>${HALVES.map((d) => `<path fill="#fff" d="${d}"/>`).join('')}</svg>\n`;
const png = (svg, size, file) =>
  sharp(Buffer.from(svg), { density: 1200 }).resize(size, size).png().toFile(file);

writeFileSync('sift-site/public/favicon.svg', mark());
await png(mark(), 32, 'sift-site/public/favicon-32.png');
await png(mark(), 256, 'sift-site/public/logo.png');
await png(mark(), 256, 'public/logo.png');

// Windows and Linux show the tile edge to edge; the Dock wants room around it.
const work = mkdtempSync(join(tmpdir(), 'sift-icons-'));
const icons = 'src-tauri/icons';
const make = async (room, name, files) => {
  const source = join(work, `${name}.png`);
  const out = join(work, name);
  await png(mark(room), 1024, source);
  const done = spawnSync('pnpm', ['tauri', 'icon', `"${source}"`, '-o', `"${out}"`], {
    shell: true,
    encoding: 'utf8',
  });
  if (done.status) throw new Error(done.stderr || done.stdout);
  for (const file of files) copyFileSync(join(out, file), join(icons, file));
  return out;
};
await make(12, 'mac', ['icon.icns']);
const out = await make(0, 'pc', ['icon.ico', '32x32.png', '128x128.png', '128x128@2x.png']);
await png(mark(), 1024, `${icons}/icon-1024.png`);
console.log(`icons made (${readdirSync(out).length} formats tried)`);
