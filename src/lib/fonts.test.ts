import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { applyUiFont } from './fonts';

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
