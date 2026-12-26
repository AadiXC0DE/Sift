/**
 * WCAG AA for the design tokens. Every text token is checked on every surface
 * it is used on, in both themes and for every accent, using the values that
 * tokens.css actually ships (including its color-mix() formulas).
 */
import { readFileSync } from 'node:fs';
import { contrast, mix as blend, parseHex, type Rgb } from '../src/lib/color';

const css = readFileSync('src/styles/tokens.css', 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');

/** Custom properties of every rule whose selector list contains `selector`. */
function block(selector: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [, sel, body] of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    if (sel.trim() !== selector) continue;
    for (const [, name, value] of body.matchAll(/(--[\w-]+):\s*([^;]+);/g))
      out[name] = value.replace(/\s+/g, ' ').replace(/\( /g, '(').replace(/ \)/g, ')').trim();
  }
  return out;
}

function evaluate(value: string, vars: Record<string, string>): Rgb {
  let v = value.replace(/\s+/g, ' ').replace(/\( /g, '(').replace(/ \)/g, ')');
  for (let i = 0; i < 20 && v.includes('var('); i++) {
    v = v.replace(/var\((--[\w-]+)(?:,\s*([^()]+))?\)/g, (_, name, fallback) => vars[name] ?? fallback ?? '');
  }
  const mix = /^color-mix\(in oklab,\s*(.+?)\s+([\d.]+)%,\s*(.+)\)$/.exec(v);
  if (mix) {
    return blend(evaluate(mix[1], vars), evaluate(mix[3], vars), Number(mix[2]) / 100);
  }
  if (v.startsWith('#')) return parseHex(v);
  if (v === 'black') return [0, 0, 0];
  if (v === 'white') return [1, 1, 1];
  throw new Error(`cannot evaluate ${value} (${v})`);
}

const surfaces = ['--bg-app', '--bg-sidebar', '--bg-list', '--bg-pane', '--bg-elevated'];
const rows = ['--bg-row-hover', '--bg-row-selected', '--bg-row-focus'];
const pairs: [string, string[]][] = [
  ['--fg', [...surfaces, ...rows]],
  ['--fg-2', surfaces],
  ['--fg-3', surfaces],
  ['--fg-row-meta', ['--bg-list', ...rows]],
  ['--accent-text', surfaces],
  ['--warning-text', ['--bg-sidebar', '--bg-elevated']],
  ['--danger-text', surfaces],
  ['--fg-on-accent', ['--accent-strong', '--danger-strong']],
];

const accents = [...css.matchAll(/:root\[data-accent='(\w+)'\]/g)].map((m) => m[1]);
const failures = new Set<string>();
let checked = 0;
for (const theme of ['light', 'dark']) {
  for (const accent of accents) {
    const vars = {
      ...block(':root'),
      ...(theme === 'dark' ? block(":root[data-theme='dark']") : {}),
      ...block(`:root[data-accent='${accent}']`),
    };
    for (const [fg, backgrounds] of pairs) {
      for (const bg of backgrounds) {
        const ratio = contrast(evaluate(`var(${fg})`, vars), evaluate(`var(${bg})`, vars));
        checked++;
        if (ratio < 4.5) failures.add(`${theme}/${accent}: ${fg} on ${bg} is ${ratio.toFixed(2)}:1`);
      }
    }
  }
}
if (failures.size) {
  console.error([...failures].join('\n'));
  process.exit(1);
}
console.log(`contrast ok (${checked} pairs)`);
