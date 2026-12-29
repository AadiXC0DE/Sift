import { describe, expect, it } from 'vitest';
import { dateHeadings, headingsUpTo } from './dateGroups';

const at = (y: number, m: number, d: number, h = 12) => ({
  lastMessageAt: new Date(y, m - 1, d, h).getTime(),
});
// A Thursday.
const now = new Date(2026, 0, 15, 14);

describe('the headings of a list', () => {
  it('names days, weeks and then months, each once', () => {
    const rows = [
      at(2026, 1, 15, 13),
      at(2026, 1, 15, 0),
      at(2026, 1, 14, 23),
      at(2026, 1, 13),
      at(2026, 1, 12, 0),
      at(2026, 1, 11, 23),
      at(2026, 1, 5, 0),
      at(2026, 1, 4),
      at(2026, 1, 1),
      at(2025, 12, 31),
      at(2025, 12, 1),
      at(2024, 12, 1),
    ];
    expect([...dateHeadings(rows, now)]).toEqual([
      [0, 'Today'],
      [2, 'Yesterday'],
      [3, 'Earlier this week'],
      [5, 'Last week'],
      [7, 'January'],
      [9, 'December 2025'],
      [11, 'December 2024'],
    ]);
  });

  it('has no “earlier this week” on a Monday or a Tuesday', () => {
    const tuesday = new Date(2026, 0, 13, 9);
    const rows = [at(2026, 1, 13, 8), at(2026, 1, 12), at(2026, 1, 11)];
    expect([...dateHeadings(rows, tuesday).values()]).toEqual(['Today', 'Yesterday', 'Last week']);
    const monday = new Date(2026, 0, 12, 9);
    expect([...dateHeadings([at(2026, 1, 11), at(2026, 1, 10)], monday).values()]).toEqual([
      'Yesterday',
      'Last week',
    ]);
  });

  it('keeps mail from a wrong clock, and rows out of order, where they stand', () => {
    const rows = [at(2027, 5, 1), at(2026, 1, 14), at(2026, 1, 15), at(2026, 1, 14)];
    expect([...dateHeadings(rows, now)]).toEqual([
      [0, 'Today'],
      [1, 'Yesterday'],
    ]);
  });

  it('counts the headings above a row', () => {
    const headings = new Map([
      [0, 'Today'],
      [4, 'Yesterday'],
    ]);
    expect([0, 3, 4, 9].map((i) => headingsUpTo(headings, i))).toEqual([1, 1, 2, 2]);
    expect(headingsUpTo(new Map(), 5)).toBe(0);
  });
});
