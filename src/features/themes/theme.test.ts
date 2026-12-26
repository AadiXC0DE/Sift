import { describe, expect, it } from 'vitest';
import { contrast, parseHex } from '../../lib/color';
import { gallery } from './gallery';
import { paintTheme, parseTheme, readTheme, shareTheme, tokens, type Palette } from './theme';

const SURFACES = ['--n1', '--n2', '--n0', '--bg-elevated', '--bg-raised'];
const ROWS = ['--n2', '--bg-row-selected', '--bg-row-focus'];
/** The same pairs that scripts/check-contrast.ts checks for Sift's own colours. */
const PAIRS: [string, string[]][] = [
  ['--n9', [...SURFACES, ...ROWS]],
  ['--n7', [...SURFACES, ...ROWS]],
  ['--n6', SURFACES],
  ['--accent-text', SURFACES],
  ['--danger-text', SURFACES],
  ['--warning-text', SURFACES],
  ['--fg-on-accent', ['--accent-strong']],
];

function unreadable(palette: Palette, dark: boolean): string[] {
  const t = tokens(palette, dark);
  return PAIRS.flatMap(([fg, backgrounds]) =>
    backgrounds
      .filter((bg) => contrast(parseHex(t[fg]), parseHex(t[bg])) < 4.5)
      .map((bg) => `${fg} on ${bg}`),
  );
}

describe('themes', () => {
  it('every theme in the gallery can be read, in light and in dark', () => {
    expect(gallery.length).toBeGreaterThanOrEqual(10);
    for (const theme of gallery) {
      expect(theme.light && unreadable(theme.light, false), theme.name).toEqual([]);
      expect(theme.dark && unreadable(theme.dark, true), theme.name).toEqual([]);
    }
  });

  it('a careless theme is moved until it can be read', () => {
    const grey = { background: '#eeeeee', text: '#cccccc', sidebar: '#222222', accent: '#ffff00' };
    expect(unreadable(grey, false)).toEqual([]);
    const night = { background: '#101010', text: '#303030', sidebar: '#ffffff', accent: '#000080' };
    expect(unreadable(night, true)).toEqual([]);
  });

  it('a shared line comes back as the same theme', () => {
    for (const theme of gallery) {
      expect(parseTheme(shareTheme(theme))).toEqual({
        name: theme.name,
        light: theme.light,
        dark: theme.dark,
      });
    }
  });

  it('reads four colours, a file, and nothing else', () => {
    const four = parseTheme('Night owl: #011627, #d6deeb, #01111d, #82aaff');
    expect(four).toEqual({
      name: 'Night owl',
      light: undefined,
      dark: { background: '#011627', text: '#d6deeb', sidebar: '#01111d', accent: '#82aaff' },
    });
    expect(parseTheme('#fff #000 #eee #00f')?.light?.accent).toBe('#0000ff');
    expect(parseTheme(JSON.stringify({ format: 'sift-theme', version: 1, ...gallery[0] }))).toEqual(
      gallery[0],
    );
    for (const bad of ['', 'hello', '#fff #000', '{', '{"light":{"background":"url(https://x.example)"}}']) {
      expect(parseTheme(bad), bad).toBeNull();
    }
    const evil = { background: '#fff;}', text: '#000', sidebar: '#eee', accent: 'var(--x)' };
    expect(readTheme({ name: 'x', light: evil })).toBeNull();
  });

  it('Sift’s own colours come back when a theme has none for the mode', () => {
    const root = document.createElement('div');
    const dark = gallery[0].dark!;
    paintTheme(root, { name: 'Only dark', dark }, true);
    expect(root.style.getPropertyValue('--n0')).toBe(dark.background);
    paintTheme(root, { name: 'Only dark', dark }, false);
    expect(root.getAttribute('style') ?? '').toBe('');
    expect(root.dataset.colors).toBe('');
  });
});
