import { describe, expect, it } from 'vitest';
import {
  byDay,
  dayHeading,
  guestText,
  lengthText,
  nowIndex,
  offerText,
  theirText,
  timeOn,
  weekOf,
  whenText,
} from './days';
import type { Answer, Times } from './ipc';

const at = (text: string): number => new Date(text).getTime();
const NOW = at('2026-01-15T12:00');

function times(start: string, end: string): Times {
  return {
    start: at(start),
    end: at(end),
    allDay: false,
    firstDay: start.slice(0, 10),
    lastDay: end.slice(0, 10),
  };
}
const day = (firstDay: string, lastDay = firstDay): Times => ({
  start: at(`${firstDay}T00:00`),
  end: at(`${lastDay}T00:00`) + 86_400_000,
  allDay: true,
  firstDay,
  lastDay,
});

describe('the agenda', () => {
  it('lists an event over several days on each of them', () => {
    const trip = day('2026-01-14', '2026-01-16');
    const night = times('2026-01-15T22:00', '2026-01-16T01:00');
    const days = byDay([trip, night], NOW, 3);
    expect(days.map((d) => d.day)).toEqual(['2026-01-15', '2026-01-16', '2026-01-17']);
    expect(days.map((d) => d.events.length)).toEqual([2, 2, 0]);
    expect(timeOn(trip, '2026-01-15')).toBe('All day');
    expect(timeOn(night, '2026-01-16')).toMatch(/^to 1/);
  });

  it('puts the line for now before the next event, and after the last one', () => {
    const events = [
      day('2026-01-15'),
      times('2026-01-15T11:30', '2026-01-15T12:30'),
      times('2026-01-15T14:00', '2026-01-15T15:00'),
    ];
    expect(nowIndex(events, NOW)).toBe(2);
    expect(nowIndex(events, at('2026-01-15T16:00'))).toBe(3);
    expect(nowIndex([], NOW)).toBe(0);
  });

  it('names today and tomorrow', () => {
    expect(dayHeading('2026-01-15', NOW)).toMatchObject({ name: 'Today' });
    expect(dayHeading('2026-01-16', NOW)).toMatchObject({ name: 'Tomorrow' });
    expect(dayHeading('2026-01-17', NOW)).toMatchObject({ name: expect.stringContaining('17'), date: '' });
  });
});

describe('an invitation in words', () => {
  it('says when, with one day named once', () => {
    expect(whenText(times('2026-01-20T10:00', '2026-01-20T11:00'), NOW).match(/20/g)).toHaveLength(1);
    expect(whenText(day('2026-01-20'), NOW)).toMatch(/, all day$/);
    expect(whenText(day('2026-01-20', '2026-01-22'), NOW)).toMatch(/20.* to .*22/);
    expect(whenText(times('2027-01-20T10:00', '2027-01-20T11:00'), NOW)).toContain('2027');
  });

  it('names the day where the organizer is only when it is another one', () => {
    const when = times('2026-01-20T10:00', '2026-01-20T11:00');
    const london = { place: 'London', start: '2026-01-20T09:00', end: '2026-01-20T10:00' };
    expect(theirText(london, when)).toMatch(/^9.* in London$/);
    const tokyo = { place: 'Tokyo', start: '2026-01-21T01:00', end: '2026-01-21T02:00' };
    expect(theirText(tokyo, when)).toMatch(/21/);
  });

  it('says who comes without listing a crowd', () => {
    const people = (answer: Answer, ...names: string[]) =>
      names.map((name) => ({ name, email: `${name}@x.example`, answer }));
    expect(guestText([...people('accepted', 'Ann', 'Bo'), ...people('none', 'Cy')])).toBe(
      'Ann and Bo accepted. Cy hasn’t answered.',
    );
    expect(guestText(people('none', '1', '2', '3', '4', '5'))).toBe('5 people haven’t answered.');
    expect(guestText([])).toBe('');
  });
});

it('offers times as plain lines with the zone at the end', () => {
  const free = (start: string, end: string) => ({ start: at(start), end: at(end) });
  const text = offerText(
    [
      { day: '2026-01-20', free: [free('2026-01-20T09:00', '2026-01-20T10:00')] },
      {
        day: '2026-01-21',
        free: [free('2026-01-21T09:00', '2026-01-21T10:00'), free('2026-01-21T13:00', '2026-01-21T15:00')],
      },
    ],
    'America/New_York',
  );
  const lines = text.split('\n');
  expect(lines).toHaveLength(3);
  expect(lines[1].split(', ').length).toBeGreaterThan(1);
  expect(lines[2]).toMatch(/^Time zone: America\/New York \(UTC[+−]\d/);
});

describe('the week and lengths', () => {
  it('has seven days running, with the asked one among them', () => {
    // Over the end of a year, and over a change of the clocks.
    for (const asked of ['2026-01-01', '2026-03-29', '2026-10-25']) {
      const week = weekOf(asked);
      expect(week).toHaveLength(7);
      expect(new Set(week).size).toBe(7);
      expect(week).toContain(asked);
      expect(week.map(weekOf)).toEqual(week.map(() => week));
    }
  });
  it('says how long something takes', () => {
    const minute = 60_000;
    expect([15, 60, 90, 0.2].map((m) => lengthText(m * minute))).toEqual([
      '15 min',
      '1 h',
      '1 h 30 min',
      '1 min',
    ]);
  });
});
