import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { applyUiFont, fontName, isInstalled } from './fonts';

it('selects a family the stylesheet defines and falls back to the system font', () => {
  const css = readFileSync('src/styles/tokens.css', 'utf8');
  for (const font of ['inter', 'geist']) {
    applyUiFont(font);
    expect(document.documentElement.dataset.font).toBe(font);
    expect(css).toContain(`:root[data-font='${font}']`);
  }
  applyUiFont('comic');
  expect(document.documentElement.dataset.font).toBe('system');
});

it('takes the name of a font only when nothing in it can end the style', () => {
  expect(fontName('  Segoe   UI ')).toBe('Segoe UI');
  expect(fontName('游ゴシック')).toBe('游ゴシック');
  expect(fontName('Source-Sans 3')).toBe('Source-Sans 3');
  expect(fontName('GEIST')).toBe('geist');
  for (const bad of ['', '  ', '3', "a'; color: red", 'a,b', 'a}', 'a\\', 'url(x)', 'x'.repeat(61)]) {
    expect(fontName(bad), bad).toBeNull();
  }

  const style = document.documentElement.style;
  applyUiFont('Segoe UI');
  expect(style.getPropertyValue('--font-ui')).toBe("'Segoe UI', var(--font-system)");
  // From a file somebody shared.
  applyUiFont("x', url(https://example.com)");
  expect(style.getPropertyValue('--font-ui')).toBe('');
  applyUiFont('Segoe UI');
  applyUiFont('inter');
  expect(style.getPropertyValue('--font-ui')).toBe('');
});

it('knows an installed font by its width', () => {
  // The stand-ins have widths of their own; only this one is a font.
  const width = (family: string) =>
    family.startsWith("'Georgia'")
      ? 70
      : { monospace: 60, serif: 70, 'sans-serif': 80 }[family.split(', ').at(-1)!]!;
  expect(isInstalled('Georgia', width)).toBe(true);
  expect(isInstalled('Georgio', width)).toBe(false);
});
