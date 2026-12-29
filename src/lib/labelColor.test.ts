import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { contrast, mix, parseHex } from './color';
import { LABEL_COLORS, colorKey, labelColor } from './labelColor';

const label = (name: string, color_bg: string | null = null) => ({ account_id: 'a', name, color_bg });

describe('the color of a label', () => {
  it('is what was chosen, else Gmail’s, else one that follows from the name', () => {
    const gmail = label('Receipts', '#16a766');
    expect(labelColor(gmail)).toBe('green');
    expect(labelColor(gmail, { [colorKey(gmail)]: 'plum' })).toBe('plum');
    expect(labelColor(gmail, { [colorKey(gmail)]: 'no such color' })).toBe('green');
    expect(labelColor(label('Receipts'))).toBe(labelColor(label('Receipts')));
    const names = ['Receipts', 'Travel', 'Clients', 'Family', 'Work', 'School', 'Taxes', 'Home', 'Music'];
    expect(new Set(names.map((n) => labelColor(label(n)))).size).toBeGreaterThan(3);
  });

  it('finds the nearest of ours to one of Gmail’s', () => {
    const of = (hex: string) => labelColor(label('x', hex));
    expect(of('#fb4c2f')).toBe('rose');
    expect(of('#4a86e8')).toBe('blue');
    expect(of('#a479e2')).toBe('violet');
    expect(of('#f691b3')).toBe('rose');
    expect(of('#666666')).toBe('slate');
  });

  it('can be read on its tint, on every row, light and dark', () => {
    const css = readFileSync('src/styles/labels.css', 'utf8');
    const tokens = readFileSync('src/styles/tokens.css', 'utf8');
    const accent = parseHex('#2f6df6');
    for (const dark of [false, true]) {
      const block = (text: string) =>
        text.slice(dark ? text.indexOf("[data-theme='dark']") : text.indexOf(':root {'));
      const value = (text: string, name: string) =>
        parseHex(new RegExp(`--${name}: (#[0-9a-f]{6})`).exec(block(text))![1]);
      const [n0, n2] = [value(tokens, 'n0'), value(tokens, 'n2')];
      const rows = { plain: n0, hover: n2, chosen: mix(accent, n0, 0.07), focus: mix(accent, n0, 0.12) };
      for (const color of LABEL_COLORS) {
        const ink = value(css, `label-${color}`);
        for (const [row, under] of Object.entries(rows)) {
          const ratio = contrast(ink, mix(ink, under, 0.12));
          expect(ratio, `${color}, ${row}, ${dark ? 'dark' : 'light'}`).toBeGreaterThan(4.5);
        }
        const mark = value(css, `mark-${color}`);
        for (const under of [n0, n2, value(tokens, 'n3')]) expect(contrast(mark, under)).toBeGreaterThan(3);
      }
    }
  });
});
