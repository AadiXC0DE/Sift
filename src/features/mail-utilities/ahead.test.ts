import { describe, expect, it } from 'vitest';
import { byWhen, timeUnder } from './ahead';

// A Wednesday.
const now = new Date(2026, 6, 15, 10).getTime();
const at = (month: number, day: number, hour = 8) => new Date(2026, month, day, hour).getTime();
const titles = (...times: number[]) => byWhen(times, (t) => t, now).map((g) => g.title);

describe('what is still to come', () => {
  it('stands under its day, week or month, soonest first', () => {
    expect(
      titles(at(8, 2), at(6, 20), at(6, 26), at(6, 19), at(6, 17), at(6, 16), at(6, 15, 18), at(6, 14)),
    ).toEqual(['Earlier', 'Today', 'Tomorrow', 'Later this week', 'Next week', 'September']);
  });

  it('names the year only when it is another one', () => {
    expect(titles(new Date(2027, 0, 4).getTime())).toEqual(['January 2027']);
  });

  it('knows on a Sunday that tomorrow is not next week', () => {
    const sunday = new Date(2026, 6, 19, 10).getTime();
    const found = byWhen([at(6, 20), at(6, 21)], (t) => t, sunday).map((g) => g.title);
    expect(found).toEqual(['Tomorrow', 'Next week']);
  });

  it('says the day only where the heading does not', () => {
    expect(timeUnder(at(6, 16), now)).not.toMatch(/Thu/);
    expect(timeUnder(at(6, 21), now)).toMatch(/^Tue, /);
    expect(timeUnder(at(8, 2), now)).toMatch(/^2 Sep, /);
  });
});
