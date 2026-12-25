/** Optional interface fonts. Bundled, but only loaded once one is chosen. */
const loaders: Record<string, () => Promise<unknown>> = {
  inter: () => import('@fontsource-variable/inter/index.css'),
  geist: () => import('@fontsource-variable/geist/index.css'),
};

export function applyUiFont(font: string): void {
  // The stylesheet names the family only while this attribute is set, so an
  // unknown value simply means the system font.
  document.documentElement.dataset.font = font in loaders ? font : 'system';
  void loaders[font]?.().catch(() => {});
}
