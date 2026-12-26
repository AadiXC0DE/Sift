/**
 * A theme is four colours for light, for dark, or for both. Everything else is
 * worked out here, and moved until it can be read, so a theme somebody pasted
 * can be ugly but never unreadable. It is data only: colours are parsed, and
 * nothing of the text reaches a stylesheet.
 */
import { contrast, luminance, mix as blend, parseHex, toHex, type Rgb } from '../../lib/color';

export interface Palette {
  background: string;
  text: string;
  sidebar: string;
  accent: string;
}

export interface Theme {
  name: string;
  author?: string;
  light?: Palette;
  dark?: Palette;
}

export const PARTS = ['background', 'text', 'sidebar', 'accent'] as const satisfies (keyof Palette)[];

/** Rounded to what is painted, because rounding can cost a little contrast. */
const mix = (a: Rgb, b: Rgb, share: number): Rgb => parseHex(toHex(blend(a, b, share)));

const WHITE: Rgb = [1, 1, 1];
const BLACK: Rgb = [0, 0, 0];
/** What small text needs, and what a mark without text needs (WCAG AA). */
const TEXT = 4.5;
const MARK = 3;

/** Move a colour towards black or white until it stands out on all of `on`. */
function readable(color: Rgb, on: Rgb[], toward: Rgb, ratio: number): Rgb {
  for (let share = 1; share > 0; share -= 0.02) {
    const moved = mix(color, toward, share);
    if (on.every((bg) => contrast(moved, bg) >= ratio)) return moved;
  }
  return toward;
}

/** The design tokens of `tokens.css` that a theme replaces. */
export function tokens(palette: Palette, dark: boolean): Record<string, string> {
  const pole = dark ? WHITE : BLACK;
  const background = parseHex(palette.background);
  const wanted = parseHex(palette.text);
  const accent = parseHex(palette.accent);
  // Text has to work on the sidebar as well, so one that is far from the page
  // comes closer to it.
  let sidebar = parseHex(palette.sidebar);
  while (contrast(pole, sidebar) < 7 && contrast(pole, background) >= 7) {
    sidebar = mix(sidebar, background, 0.8);
  }
  // Greys start from the surface that is nearer to the text.
  const base = luminance(sidebar) > luminance(background) === dark ? sidebar : background;
  const toText = (share: number) => mix(wanted, base, share);
  const app = mix(background, sidebar, 0.5);
  const elevated = dark ? toText(0.035) : background;
  const raised = dark ? toText(0.09) : background;
  const selected = mix(accent, background, 0.07);
  const focused = mix(accent, background, 0.12);
  const surfaces = [app, sidebar, background, elevated, raised];
  const rows = [sidebar, selected, focused];

  const text = readable(wanted, [...surfaces, ...rows], pole, TEXT);
  const second = readable(toText(dark ? 0.736 : 0.657), [...surfaces, ...rows], pole, TEXT);
  const third = readable(toText(dark ? 0.557 : 0.589), surfaces, pole, TEXT);
  // White on the accent, unless the accent is too light for that.
  const onAccent = contrast(WHITE, accent) >= MARK ? WHITE : mix(BLACK, accent, 0.88);
  const strong = readable(accent, [onAccent], onAccent === WHITE ? BLACK : WHITE, TEXT);

  const out: Record<string, Rgb> = {
    '--n0': background,
    '--n1': app,
    '--n2': sidebar,
    '--n3': toText(dark ? 0.064 : 0.05),
    '--n4': toText(dark ? 0.129 : 0.11),
    '--n5': toText(dark ? 0.293 : 0.253),
    '--n6': third,
    '--n7': second,
    '--n8': toText(0.87),
    '--n9': text,
    '--n10': mix(text, pole, 0.6),
    '--bg-elevated': elevated,
    '--bg-raised': raised,
    '--bg-segment': dark ? toText(0.16) : background,
    '--bg-row-selected': selected,
    '--bg-row-focus': focused,
    '--accent': readable(accent, [background, sidebar], pole, MARK),
    '--accent-strong': strong,
    '--accent-hover': mix(strong, onAccent === WHITE ? BLACK : WHITE, 0.9),
    '--accent-text': readable(accent, [...surfaces, selected], pole, TEXT),
    '--accent-soft': focused,
    '--fg-on-accent': onAccent,
    '--danger-text': readable(parseHex(dark ? RED.dark : RED.light), surfaces, pole, TEXT),
    '--warning-text': readable(parseHex(dark ? AMBER.dark : AMBER.light), surfaces, pole, TEXT),
  };
  return Object.fromEntries(Object.entries(out).map(([name, color]) => [name, toHex(color)]));
}

/** Where warnings start from, in both modes. The same as in tokens.css. */
const RED = { light: '#b82626', dark: '#f28b82' }; // color-ok
const AMBER = { light: '#8a5200', dark: '#e5a54b' }; // color-ok

const HEX = /^#(?:[0-9a-f]{3}|[0-9a-f]{6})$/i;

function readPalette(value: unknown): Palette | undefined {
  if (!value || typeof value !== 'object') return undefined;
  const given = value as Record<string, unknown>;
  const read = PARTS.map((part) => given[part]);
  if (!read.every((c): c is string => typeof c === 'string' && HEX.test(c))) return undefined;
  const [background, text, sidebar, accent] = read.map((c) => toHex(parseHex(c)));
  return { background, text, sidebar, accent };
}

/** A stored or shared theme, or null when it isn't one. */
export function readTheme(value: unknown): Theme | null {
  if (!value || typeof value !== 'object') return null;
  const given = value as Record<string, unknown>;
  const light = readPalette(given.light);
  const dark = readPalette(given.dark);
  if (!light && !dark) return null;
  const words = (v: unknown, max: number) =>
    typeof v === 'string' ? v.replace(/\s+/g, ' ').trim().slice(0, max) : '';
  const author = words(given.author, 60);
  return { name: words(given.name, 40) || 'My theme', ...(author && { author }), light, dark };
}

const line = (p: Palette) => PARTS.map((part) => p[part]).join(' ');

/** One line that can be sent to somebody: “Nord light #… #… #… #… dark #…”. */
export function shareTheme(theme: Theme): string {
  return [theme.name, theme.light && `light ${line(theme.light)}`, theme.dark && `dark ${line(theme.dark)}`]
    .filter(Boolean)
    .join(' ');
}

/** Read what somebody pasted: that line, a theme file, or just four colours. */
export function parseTheme(text: string): Theme | null {
  const pasted = text.trim().slice(0, 4000);
  if (pasted.startsWith('{')) {
    try {
      return readTheme(JSON.parse(pasted));
    } catch {
      return null;
    }
  }
  const colors = [...pasted.matchAll(/#(?:[0-9a-f]{6}|[0-9a-f]{3})\b/gi)];
  if (colors.length !== 4 && colors.length !== 8) return null;
  const palette = (from: number) => {
    const [background, text, sidebar, accent] = colors.slice(from, from + 4).map((m) => m[0]);
    return { background, text, sidebar, accent };
  };
  const groups = colors.length === 8 ? [palette(0), palette(4)] : [palette(0)];
  // Which is which shows in the colours themselves.
  const isDark = (p: Palette) => luminance(parseHex(p.background)) < luminance(parseHex(p.text));
  const name = pasted.slice(0, colors[0].index).replace(/\b(?:light|dark)\s*:?\s*$/i, '');
  return readTheme({
    name: name.replace(/[:\-–—\s]+$/, ''),
    light: groups.find((p) => !isDark(p)),
    dark: groups.find(isDark),
  });
}

/**
 * Paint the app with a theme, or with Sift's own colours when it has none for
 * this mode. `accent` is a colour the user chose over the theme's.
 */
export function paintTheme(root: HTMLElement, theme: Theme | null, dark: boolean, accent?: string): void {
  const palette = theme?.[dark ? 'dark' : 'light'];
  const next = palette ? tokens(accent ? { ...palette, accent } : palette, dark) : {};
  for (const name of painted) if (!(name in next)) root.style.removeProperty(name);
  for (const [name, value] of Object.entries(next)) root.style.setProperty(name, value);
  painted = Object.keys(next);
  // Tells message frames, which can't see these tokens, to look again.
  root.dataset.colors = palette ? Object.values(next).join('') : '';
}
let painted: string[] = [];
