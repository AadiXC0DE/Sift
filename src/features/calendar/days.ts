/** Days and times as text, and which event belongs to which day. */
import type { Answer, FreeDay, Person, Times } from './ipc';

const pad = (n: number) => String(n).padStart(2, '0');
export const dayKey = (d: Date): string => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
/** Noon, so no change of the clocks moves it to another day. */
export const dateOf = (day: string): Date => new Date(`${day}T12:00:00`);

export const startOfDay = (ms: number, plus = 0): number => {
  const d = new Date(ms);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate() + plus).getTime();
};

const CLOCK: Intl.DateTimeFormatOptions = { hour: 'numeric', minute: '2-digit' };
export const clock = (ms: number): string => new Date(ms).toLocaleTimeString(undefined, CLOCK);
/** `9:30–10:15`, or `3:00 – 4:00 PM` where the day has two halves. */
export function clockRange(start: number, end: number): string {
  if (end <= start) return clock(start);
  const format = new Intl.DateTimeFormat(undefined, CLOCK);
  // With 24 hours a range would write 09:30 where a single time is 9:30.
  if (!format.resolvedOptions().hour12) return `${clock(start)}–${clock(end)}`;
  return format.formatRange(new Date(start), new Date(end));
}

function dayName(day: string, now: number, length: 'long' | 'short' = 'long'): string {
  const date = dateOf(day);
  const year = date.getFullYear() === new Date(now).getFullYear() ? undefined : 'numeric';
  return date.toLocaleDateString(undefined, { weekday: length, day: 'numeric', month: length, year });
}

/** “Today” and “Tomorrow” with their date, and other days by their date alone. */
export function dayHeading(day: string, now: number): { name: string; date: string } {
  const date = dayName(day, now);
  if (day === dayKey(new Date(now))) return { name: 'Today', date };
  if (day === dayKey(new Date(startOfDay(now, 1)))) return { name: 'Tomorrow', date };
  return { name: date, date: '' };
}

/** Everything about when, in one line. */
export function whenText(t: Times, now: number): string {
  const [first, last] = [dayName(t.firstDay, now), dayName(t.lastDay, now)];
  if (t.allDay) return first === last ? `${first}, all day` : `${first} to ${last}`;
  if (first === last) return `${first}, ${clockRange(t.start, t.end)}`;
  return `${first}, ${clock(t.start)} to ${last}, ${clock(t.end)}`;
}

/** The organizer's own clock. The day is only named when it is another one. */
export function theirText(theirs: { place: string; start: string; end: string }, when: Times): string {
  const start = new Date(theirs.start).getTime();
  const range = clockRange(start, new Date(theirs.end).getTime());
  const day = theirs.start.slice(0, 10);
  return `${day === when.firstDay ? '' : `${dayName(day, start, 'short')}, `}${range} in ${theirs.place}`;
}

/** The days from today on, each with what touches it. */
export function byDay<T extends Times>(
  events: T[],
  now: number,
  days: number,
): { day: string; events: T[] }[] {
  return Array.from({ length: days }, (_, i) => {
    const day = dayKey(new Date(startOfDay(now, i)));
    return { day, events: events.filter((e) => e.firstDay <= day && e.lastDay >= day) };
  });
}

/** The seven days of the week a day is in, from the day weeks begin with here. */
export function weekOf(day: string): string[] {
  const date = dateOf(day);
  const back = (date.getDay() - (firstWeekday() % 7) + 7) % 7;
  return Array.from({ length: 7 }, (_, i) => dayKey(new Date(startOfDay(date.getTime(), i - back))));
}

type Week = { firstDay: number };
/** 1 is Monday and 7 is Sunday. */
function firstWeekday(): number {
  try {
    const locale = new Intl.Locale(new Intl.DateTimeFormat().resolvedOptions().locale) as Intl.Locale & {
      getWeekInfo?: () => Week;
      weekInfo?: Week;
    };
    return (locale.getWeekInfo?.() ?? locale.weekInfo)?.firstDay ?? 1;
  } catch {
    return 1;
  }
}

/** `45 min`, `1 h` or `1 h 30 min`, begun minutes counted. */
export function lengthText(ms: number): string {
  const minutes = Math.ceil(ms / 60_000);
  const [h, m] = [Math.floor(minutes / 60), minutes % 60];
  return [h && `${h} h`, (m || !h) && `${m} min`].filter(Boolean).join(' ');
}

/** Where the line for now goes: before the first event that is still to come. */
export function nowIndex(events: Times[], now: number): number {
  const next = events.findIndex((e) => !e.allDay && e.start > now);
  return next < 0 ? events.length : next;
}

/** What the time column says about an event on one of its days. */
export function timeOn(e: Times, day: string): string {
  if (e.allDay || (e.firstDay < day && e.lastDay > day)) return 'All day';
  return e.firstDay < day ? `to ${clock(e.end)}` : clock(e.start);
}

export const nameOf = (p: Person): string => p.name || p.email;

const ANSWERS: { answer: Answer; one: string; many: string }[] = [
  { answer: 'accepted', one: 'accepted', many: 'accepted' },
  { answer: 'tentative', one: 'said maybe', many: 'said maybe' },
  { answer: 'declined', one: 'declined', many: 'declined' },
  { answer: 'none', one: 'hasn’t answered', many: 'haven’t answered' },
];

const list = (names: string[]): string =>
  names.length < 2 ? (names[0] ?? '') : `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`;

/** “Priya and Tomás accepted. Leila declined. 9 people haven’t answered.” */
export function guestText(people: Person[]): string {
  return ANSWERS.flatMap(({ answer, one, many }) => {
    const names = people.filter((p) => p.answer === answer).map(nameOf);
    if (!names.length) return [];
    const who = names.length > 4 ? `${names.length} people` : list(names);
    return [`${who} ${names.length === 1 ? one : many}.`];
  }).join(' ');
}

function offset(ms: number): string {
  const minutes = -new Date(ms).getTimezoneOffset();
  const rest = Math.abs(minutes) % 60;
  return `UTC${minutes < 0 ? '−' : '+'}${Math.floor(Math.abs(minutes) / 60)}${rest ? `:${pad(rest)}` : ''}`;
}

/** Free times as plain text for a message, with the zone they are in. */
export function offerText(days: FreeDay[], zone: string): string {
  const lines = days.map(({ day, free }) => {
    const date = dateOf(day).toLocaleDateString(undefined, {
      weekday: 'long',
      day: 'numeric',
      month: 'long',
    });
    return `${date}: ${free.map((f) => clockRange(f.start, f.end)).join(', ')}`;
  });
  // The clocks can change between two of the days: one offset would be wrong.
  const offsets = [...new Set(days.flatMap((d) => d.free.map((f) => offset(f.start))))];
  const place = zone.replace(/_/g, ' ');
  return [...lines, `Time zone: ${place}${offsets.length === 1 ? ` (${offsets[0]})` : ''}`].join('\n');
}
