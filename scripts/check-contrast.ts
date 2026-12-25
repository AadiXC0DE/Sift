/**
 * WCAG AA for the design tokens. Every text token is checked on every surface
 * it is used on, in both themes and for every accent, using the values that
 * tokens.css actually ships (including its color-mix() formulas).
 */
import { readFileSync } from 'node:fs';

type Rgb = [number, number, number];
const css = readFileSync('src/styles/tokens.css', 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');

const toLinear = (c: number) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
const toGamma = (c: number) => (c <= 0.0031308 ? c * 12.92 : 1.055 * c ** (1 / 2.4) - 0.055);
const parseHex = (hex: string): Rgb => {
  const h = hex.length === 4 ? [...hex.slice(1)].map((c) => c + c).join('') : hex.slice(1);
  return [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16) / 255) as Rgb;
};
const luminance = (c: Rgb) => {
  const [r, g, b] = c.map(toLinear);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const contrast = (a: Rgb, b: Rgb) => {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
};
const toOklab = (c: Rgb): Rgb => {
  const [r, g, b] = c.map(toLinear);
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return [
    0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
  ];
};
const fromOklab = ([L, a, b]: Rgb): Rgb => {
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
  const rgb = [
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
  ];
  return rgb.map((c) => toGamma(Math.min(1, Math.max(0, c)))) as Rgb;
};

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
    const [a, b] = [evaluate(mix[1], vars), evaluate(mix[3], vars)].map(toOklab);
    const p = Number(mix[2]) / 100;
    return fromOklab(a.map((x, i) => x * p + b[i] * (1 - p)) as Rgb);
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
