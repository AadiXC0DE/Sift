import { expect, it } from 'vitest';
import { dueText } from './due';

it('says a day the way people do', () => {
  // A Thursday, late in the evening.
  const now = new Date(2026, 0, 15, 23, 30).getTime();
  const said = (due: string) => dueText(due, now);
  expect(said('2026-01-15')).toEqual({ text: 'Today', late: false });
  expect(said('2026-01-16')).toEqual({ text: 'Tomorrow', late: false });
  expect(said('2026-01-21')).toEqual({ text: 'By Wednesday', late: false });
  expect(said('2026-01-22')).toEqual({ text: 'By 22 Jan', late: false });
  expect(said('2027-01-02')).toEqual({ text: 'By 2 Jan 2027', late: false });
  expect(said('2026-01-14')).toEqual({ text: 'Since yesterday', late: true });
  expect(said('2026-01-12')).toEqual({ text: 'Since Monday', late: true });
  expect(said('2025-12-20')).toEqual({ text: 'Since 20 Dec 2025', late: true });
});
