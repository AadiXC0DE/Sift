import { describe, expect, it } from 'vitest';
import { matchPieces } from './match';

const marked = (name: string, query: string) =>
  matchPieces(name, query)
    .map((p) => (p.hit ? `[${p.text}]` : p.text))
    .join('');

describe('matchPieces', () => {
  it('marks what was typed, first where a word starts', () => {
    expect(marked('Go to Sent', 'se')).toBe('Go to [Se]nt');
    expect(marked('Unstar or star', 'star')).toBe('Unstar or [star]');
    expect(marked('Archive', 'chi')).toBe('Ar[chi]ve');
  });
  it('marks single letters when that is how it was found', () => {
    expect(marked('Go to Inbox', 'gin')).toBe('[G]o to [In]box');
  });
  it('marks nothing without a match', () => {
    expect(marked('Archive', '')).toBe('Archive');
    expect(marked('Archive', 'zz')).toBe('Archive');
    expect(marked('İstanbul', 'stan')).toBe('İstanbul');
  });
});
