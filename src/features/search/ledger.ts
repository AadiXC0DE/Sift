import { format } from 'date-fns';
import { dateOf } from '../calendar/days';
import type { LedgerLine } from '../ai/ipc';

export function money(hundredths: number, currency: string): string {
  try {
    return new Intl.NumberFormat(undefined, { style: 'currency', currency }).format(hundredths / 100);
  } catch {
    return `${(hundredths / 100).toFixed(2)} ${currency}`;
  }
}

/** The sums of what is left in, one for each currency, the largest number of lines first. */
export function sums(lines: LedgerLine[]): { currency: string; total: number; lines: number }[] {
  const all = new Map<string, { currency: string; total: number; lines: number }>();
  for (const { amount, currency } of lines) {
    if (amount === undefined || !currency) continue;
    const sum = all.get(currency) ?? { currency, total: 0, lines: 0 };
    all.set(currency, { currency, total: sum.total + amount, lines: sum.lines + 1 });
  }
  return [...all.values()].sort((a, b) => b.lines - a.lines);
}

export function dayText(day: string, now = Date.now()): string {
  const date = dateOf(day);
  if (Number.isNaN(date.getTime())) return '';
  return format(date, date.getFullYear() === new Date(now).getFullYear() ? 'd MMM' : 'd MMM yyyy');
}

/** For a spreadsheet: pasted, each value gets a cell of its own. */
export function asCells(lines: LedgerLine[]): string {
  const plain = (text: string) => {
    const one = text.replace(/\s+/g, ' ').trim();
    // A cell that begins like this would be run as a formula, and mail is written by strangers.
    return /^[=+\-@]/.test(one) ? `'${one}` : one;
  };
  const rows = lines.map((l) => [
    l.day,
    plain(l.what),
    plain(l.who),
    l.amount === undefined ? '' : (l.amount / 100).toFixed(2),
    l.currency ?? '',
  ]);
  return [['Date', 'What', 'Who', 'Amount', 'Currency'], ...rows].map((r) => r.join('\t')).join('\n');
}
