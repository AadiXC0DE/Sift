import { contrast, parseHex } from '../../../src/lib/color';

/** “Rosé Pine” → `rose-pine`, as its files and pictures are called. */
export const slug = (name: string): string =>
  name
    .normalize('NFD')
    .replace(/[^\w\s-]/g, '')
    .trim()
    .replace(/\s+/g, '-')
    .toLowerCase();

/** The site's own names for the app's colors; `null` gives its own back. */
export function siteColors(app: Record<string, string> | null): Record<string, string | undefined> {
  // The site uses one accent for links and for buttons, so it takes the one
  // that can be read, and writes on it in what stands out more.
  const accent = app?.['--accent-text'];
  const on = accent && contrast(parseHex(accent), [1, 1, 1]) >= 4.5 ? '#ffffff' : '#111110';
  return {
    '--bg': app?.['--n0'],
    '--surface': app?.['--bg-raised'],
    '--surface-2': app?.['--n2'],
    '--ink': app?.['--n9'],
    '--muted': app?.['--n7'],
    '--faint': app?.['--n6'],
    '--line': app?.['--n3'],
    '--line-strong': app?.['--n4'],
    '--accent': accent,
    '--accent-ink': accent && on,
    '--accent-soft': app?.['--accent-soft'],
    '--band': accent,
    '--band-ink': accent && on,
    '--slip': accent && on,
    '--ghost': app?.['--n5'],
    '--key-top': app?.['--bg-raised'],
    '--key-side': app?.['--n4'],
  };
}
