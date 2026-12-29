/** Optional interface fonts. Bundled, but only loaded once one is chosen. */
const loaders: Record<string, () => Promise<unknown>> = {
  inter: () => import('@fontsource-variable/inter/index.css'),
  geist: () => import('@fontsource-variable/geist/index.css'),
};
const BUILT_IN = ['system', ...Object.keys(loaders)];

export const isBuiltIn = (font: string): boolean => BUILT_IN.includes(font);

/**
 * A name as it may stand in a style, or `null`. It can also come from a file
 * with somebody's setup, so it is checked again whenever it is used.
 */
export function fontName(text: string): string | null {
  const name = text.trim().replace(/\s+/g, ' ');
  if (isBuiltIn(name.toLowerCase())) return name.toLowerCase();
  return /^(?=.*\p{L})[\p{L}\p{M}\p{N} -]{1,60}$/u.test(name) ? name : null;
}

export function applyUiFont(font: string): void {
  const root = document.documentElement;
  // The stylesheet names the family only while this attribute is set, so an
  // unknown value simply means the system font.
  root.dataset.font = font in loaders ? font : 'system';
  void loaders[font]?.().catch(() => {});
  const own = isBuiltIn(font) ? null : fontName(font);
  if (own) root.style.setProperty('--font-ui', `'${own}', var(--font-system)`);
  else root.style.removeProperty('--font-ui');
}

/** Wide and narrow letters, which hardly two fonts set equally wide. */
const SAMPLE = 'mmmWWWiiillll 0123456789 Rag&';

/**
 * Whether a font is installed. A web view doesn't say, but text in a font that
 * isn't there is exactly as wide as in the one that stands in for it.
 */
export function isInstalled(
  name: string,
  width: (family: string) => number = measure(document.createElement('canvas')),
): boolean {
  return ['monospace', 'serif', 'sans-serif'].some((other) => width(`'${name}', ${other}`) !== width(other));
}

function measure(canvas: HTMLCanvasElement): (family: string) => number {
  const context = canvas.getContext('2d');
  return (family) => {
    if (!context) return 0;
    context.font = `72px ${family}`;
    return context.measureText(SAMPLE).width;
  };
}
