import { describe, expect, it } from 'vitest';
import type { AgendaEvent } from '../calendar/ipc';
import type { Bill, Code, Coming, Leg, Parcel, Trip } from './ipc';
import {
  billStanding,
  codeStanding,
  duration,
  inCalendar,
  money,
  nextLeg,
  nights,
  parcelHeadline,
  parcelWhen,
  spaced,
} from './words';

/** A Thursday, at noon. */
const now = new Date(2026, 0, 15, 12, 0).getTime();
const parcel = (p: Partial<Parcel>): Parcel => ({
  kind: 'parcel',
  what: null,
  shop: null,
  carrier: null,
  number: null,
  link: null,
  day: null,
  window: null,
  state: null,
  ...p,
});
const bill = (b: Partial<Bill>): Bill => ({
  kind: 'bill',
  who: 'Halden Energy',
  amount: '84.20',
  currency: 'EUR',
  day: '2026-01-18',
  number: null,
  paid: false,
  ...b,
});
const leg = (l: Partial<Leg>): Leg => ({
  from: { name: 'Stockholm Arlanda', code: 'ARN', address: null },
  to: { name: 'Lisbon', code: 'LIS', address: null },
  start: { local: '2026-01-20T09:05', at: Date.UTC(2026, 0, 20, 8, 5) },
  end: { local: '2026-01-20T12:25', at: Date.UTC(2026, 0, 20, 12, 25) },
  number: 'AE 1166',
  seat: null,
  coach: null,
  gate: null,
  terminal: null,
  platform: null,
  ...l,
});

it('codes are in groups that can be read', () => {
  expect(['482913', '48291377', '4829', '48291', 'AB12-CD34', 'G-482913'].map(spaced)).toEqual([
    '482 913',
    '4829 1377',
    '4829',
    '48291',
    'AB12-CD34',
    'G-482913',
  ]);
});

it('a code says whether it still works, and whether that is a guess', () => {
  const code = (minutes: number, stated: boolean): Code => ({
    kind: 'code',
    code: '1',
    until: now + minutes * 60_000,
    stated,
  });
  expect(codeStanding(code(9, true), now)).toMatch(/^Works until 12:09/);
  expect(codeStanding(code(9, false), now)).toBe('Such codes work for a few minutes.');
  expect(codeStanding(code(-9, true), now)).toMatch(/^It expired at 11:51/);
  expect(codeStanding(code(-9, false), now)).toBe('It has probably expired.');
  expect(codeStanding(code(-3 * 24 * 60, true), now)).toBe('It expired on Monday.');
});

describe('a parcel', () => {
  it.each([
    [{ day: '2026-01-15' }, 'Arrives today'],
    [{ day: '2026-01-16', state: 'sent' }, 'Arrives tomorrow'],
    [{ day: '2026-01-19' }, 'Arrives on Monday'],
    [{ day: '2026-01-15', state: 'out' }, 'Out for delivery'],
    [{ day: '2026-01-13' }, 'Was expected on Tuesday'],
    [{ day: '2026-01-16', state: 'delivered' }, 'Delivered'],
    [{ state: 'pickup' }, 'Ready to pick up'],
    [{}, 'On its way'],
  ] as const)('%o', (p, headline) => {
    expect(parcelHeadline(parcel(p), now)).toBe(headline);
  });

  it('gives the hours with the day, and neither when it is here', () => {
    const window: [string, string] = ['13:00', '15:00'];
    expect(parcelWhen(parcel({ day: '2026-01-16', window }), now)).toMatch(
      /Friday.*(1:00.*3:00|13:00–15:00)/,
    );
    expect(parcelWhen(parcel({ day: '2026-01-16', window, state: 'delivered' }), now)).toBe('');
  });
});

it('a bill counts the days', () => {
  const says = (day: string) => billStanding(bill({ day }), now);
  expect(says('2026-01-15')).toBe('Due today');
  expect(says('2026-01-16')).toMatch(/^Due tomorrow, Friday/);
  expect(says('2026-01-18')).toMatch(/^Due in 3 days, on Sunday/);
  expect(says('2026-02-20')).toMatch(/^Due on Friday/);
  expect(says('2026-01-12')).toMatch(/^Was due on Monday/);
});

it('money is written like here, or the way the mail wrote it', () => {
  expect(money(bill({}))).toMatch(/84.20/);
  expect(money(bill({ amount: '84,20 €', currency: null }))).toBe('84,20 €');
});

it('a flight takes as long as it does, whatever the clocks say', () => {
  expect(duration(leg({}))).toBe('4 h 20 min');
  expect(duration(leg({ end: { local: '2026-01-20T12:25', at: null } }))).toBe('');
  expect(nights(leg({ end: { local: '2026-01-24', at: null } }))).toBe('4 nights');
});

it('a trip shows the part that is still to come', () => {
  const back = leg({ start: { local: '2026-01-24T13:15', at: null }, end: null });
  const trip = { legs: [leg({}), back] } as Trip;
  expect(nextLeg(trip, now)).toBe(0);
  expect(nextLeg(trip, Date.UTC(2026, 0, 21))).toBe(1);
  expect(nextLeg(trip, Date.UTC(2026, 5, 1))).toBe(1);
});

it('what a calendar has already is not said twice', () => {
  const flight = {
    start: now,
    end: now,
    allDay: false,
    firstDay: '2026-01-15',
    lastDay: '2026-01-15',
    leg: 0,
    fact: { kind: 'trip', reference: 'K7PWQX', legs: [leg({})] } as Partial<Trip>,
  } as Coming;
  const event = (e: Partial<AgendaEvent>) =>
    [
      { start: now, allDay: false, firstDay: '2026-01-15', title: '', location: '', description: '', ...e },
    ] as AgendaEvent[];
  expect(inCalendar(flight, event({ title: 'Flight to Lisbon (AE1166)' }))).toBe(true);
  expect(inCalendar(flight, event({ title: 'Lunch' }))).toBe(false);
  expect(inCalendar(flight, event({ title: 'Lisbon offsite', start: now + 5 * 3_600_000 }))).toBe(false);
});
