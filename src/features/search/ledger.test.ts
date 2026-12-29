import { expect, it } from 'vitest';
import type { LedgerLine } from '../ai/ipc';
import { asCells, dayText, sums } from './ledger';

const line = (what: string, amount?: number, currency?: string): LedgerLine => ({
  what,
  who: 'Print Works',
  day: '2026-01-16',
  amount,
  currency,
  sure: true,
  source: { n: 1, accountId: 'a', threadId: 't', messageId: 'm', from: 'x', subject: 's', at: 0 },
});

it('adds up exactly, and never across currencies', () => {
  const lines = [
    line('a', 10, 'EUR'),
    line('b', 20, 'EUR'),
    line('c', 59500, 'SEK'),
    line('d'),
    line('e', -5, 'EUR'),
  ];
  expect(sums(lines)).toEqual([
    { currency: 'EUR', total: 25, lines: 3 },
    { currency: 'SEK', total: 59500, lines: 1 },
  ]);
  expect(sums([])).toEqual([]);
});

it('gives a spreadsheet cells, and no formulas from mail', () => {
  expect(asCells([line('=HYPERLINK("https://x.example")', 184000, 'EUR'), line('Two\nlines')])).toBe(
    [
      'Date\tWhat\tWho\tAmount\tCurrency',
      '2026-01-16\t\'=HYPERLINK("https://x.example")\tPrint Works\t1840.00\tEUR',
      '2026-01-16\tTwo lines\tPrint Works\t\t',
    ].join('\n'),
  );
});

it('says the year only when it is another one', () => {
  const now = new Date(2026, 5, 1).getTime();
  expect([dayText('2026-01-16', now), dayText('2025-12-03', now), dayText('soon', now)]).toEqual([
    '16 Jan',
    '3 Dec 2025',
    '',
  ]);
});
