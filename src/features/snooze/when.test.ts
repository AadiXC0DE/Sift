import { describe, expect, it } from 'vitest';
import { parseWhen, snoozePresets } from './when';

// Wednesday 2026-03-11, 10:20 local time.
const wed = new Date(2026, 2, 11, 10, 20);
const local = (...a: [number, number, number, number, number?]) =>
  new Date(a[0], a[1] - 1, a[2], a[3], a[4] ?? 0).getTime();
const labels = (d: Date) => snoozePresets(d).map((p) => p.label);

describe('snoozePresets', () => {
  it('offers only future times that match their name', () => {
    expect(labels(wed)).toEqual(['Later today', 'This evening', 'Tomorrow', 'This weekend', 'Next week']);
    expect(snoozePresets(wed).at(-1)?.at).toBe(local(2026, 3, 16, 8));
    for (let day = 8; day < 15; day++) {
      for (const hour of [0, 9, 16, 19, 23]) {
        const now = new Date(2026, 2, day, hour, 30);
        const list = snoozePresets(now);
        expect(list.every((p) => p.at > now.getTime())).toBe(true);
        expect(new Set(list.map((p) => p.at)).size).toBe(list.length);
      }
    }
  });
  it('drops "today" choices at night', () => {
    expect(labels(new Date(2026, 2, 11, 21))).toEqual(['Tomorrow', 'This weekend', 'Next week']);
  });
});

describe('parseWhen', () => {
  it.each([
    ['2h', wed.getTime() + 7_200_000],
    ['in 45 min', wed.getTime() + 2_700_000],
    ['in 3 days', local(2026, 3, 14, 8)],
    ['tomorrow', local(2026, 3, 12, 8)],
    ['tomorrow 3pm', local(2026, 3, 12, 15)],
    ['fri at 9:30am', local(2026, 3, 13, 9, 30)],
    ['wed', local(2026, 3, 18, 8)],
    ['next week', local(2026, 3, 16, 8)],
    ['17:00', local(2026, 3, 11, 17)],
    ['9am', local(2026, 3, 12, 9)],
    ['jan 5', local(2027, 1, 5, 8)],
    ['5 apr noon', local(2026, 4, 5, 12)],
    ['12am sat', local(2026, 3, 14, 0)],
  ])('%s', (text, expected) => expect(parseWhen(text, wed)).toBe(expected));

  it.each(['', 'soon', 'feb 31', 'today', 'today 9am', '25:00', '13pm', '0h', 'fri banana'])(
    'rejects %j',
    (text) => expect(parseWhen(text, wed)).toBeNull(),
  );
});
