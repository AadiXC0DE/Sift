/** What the cards and the calendar say, as text. */
import { clock, clockRange, dateOf, dayKey, startOfDay } from '../calendar/days';
import type { AgendaEvent } from '../calendar/ipc';
import type { Bill, Booking, Code, Coming, Leg, Moment, Parcel, Trip } from './ipc';

const DAY = 86_400_000;

/** In groups, so it can be read and typed: `482 913`. */
export function spaced(code: string): string {
  if (!/^\d+$/.test(code)) return code;
  const size = code.length === 6 ? 3 : code.length === 8 ? 4 : code.length;
  return code.match(new RegExp(`.{1,${size}}`, 'g'))!.join(' ');
}

/** The time of a moment on the clock of its place, or nothing. */
export function clockThere(m: Moment | null): string {
  if (!m || m.local.length < 16) return '';
  // Read as if it were here, but away from the hours the clocks skip.
  return new Date(`${m.local}:00Z`).toLocaleTimeString(undefined, {
    hour: 'numeric',
    minute: '2-digit',
    timeZone: 'UTC',
  });
}

export const dayOf = (m: Moment): string => m.local.slice(0, 10);

/** How many days from today on. */
const daysAhead = (day: string, now: number): number =>
  Math.round((dateOf(day).getTime() - dateOf(dayKey(new Date(now))).getTime()) / DAY);

export function longDay(day: string, now: number): string {
  const date = dateOf(day);
  const year = date.getFullYear() === new Date(now).getFullYear() ? undefined : 'numeric';
  // The next months are near, also in another year.
  const near = Math.abs(daysAhead(day, now)) < 180;
  return date.toLocaleDateString(undefined, {
    weekday: 'long',
    day: 'numeric',
    month: 'long',
    year: near ? undefined : year,
  });
}

export const shortDay = (day: string): string =>
  dateOf(day).toLocaleDateString(undefined, { day: 'numeric', month: 'short' });

/** “today”, “tomorrow”, “on Friday” or “on 14 January”. */
export function whichDay(day: string, now: number): string {
  const ahead = daysAhead(day, now);
  if (ahead === 0) return 'today';
  if (ahead === 1) return 'tomorrow';
  if (ahead === -1) return 'yesterday';
  const near = Math.abs(ahead) < 7;
  return `on ${dateOf(day).toLocaleDateString(undefined, near ? { weekday: 'long' } : { day: 'numeric', month: 'long' })}`;
}

export function codeStanding(c: Code, now: number): string {
  const sameDay = dayKey(new Date(c.until)) === dayKey(new Date(now));
  const at = `at ${clock(c.until)}`;
  if (c.until > now) {
    if (!c.stated) return 'Such codes work for a few minutes.';
    return sameDay ? `Works until ${clock(c.until)}.` : `Works until tomorrow ${at}.`;
  }
  if (!c.stated) return 'It has probably expired.';
  return sameDay ? `It expired ${at}.` : `It expired ${whichDay(dayKey(new Date(c.until)), now)}.`;
}

/** The one thing about a parcel: when it comes, or where it is. */
export function parcelHeadline(p: Parcel, now: number): string {
  switch (p.state) {
    case 'delivered':
      return 'Delivered';
    case 'cancelled':
      return 'Cancelled';
    case 'pickup':
      return 'Ready to pick up';
    case 'problem':
      return 'Held up on its way';
  }
  if (p.day) {
    const ahead = daysAhead(p.day, now);
    if (ahead < 0) return `Was expected ${whichDay(p.day, now)}`;
    if (p.state === 'out' && ahead === 0) return 'Out for delivery';
    return `Arrives ${whichDay(p.day, now)}`;
  }
  return p.state === 'out' ? 'Out for delivery' : 'On its way';
}

/** What the headline leaves out: the date or the weekday, and the hours. */
export function parcelWhen(p: Parcel, now: number): string {
  const done = p.state === 'delivered' || p.state === 'cancelled' || p.state === 'pickup';
  if (!p.day || done) return '';
  const [from, to] = (p.window ?? []).map((t) => new Date(`${p.day}T${t}`).getTime());
  const hours = from == null ? '' : clockRange(from, to);
  const near = daysAhead(p.day, now) < 7;
  const day = near ? longDay(p.day, now) : dateOf(p.day).toLocaleDateString(undefined, { weekday: 'long' });
  return [day, hours].filter(Boolean).join(', ');
}

export function billStanding(b: Bill, now: number): string {
  const ahead = daysAhead(b.day, now);
  const day = longDay(b.day, now);
  if (ahead === 0) return 'Due today';
  if (ahead === 1) return `Due tomorrow, ${day}`;
  if (ahead === -1) return `Was due yesterday, ${day}`;
  if (ahead < 0) return `Was due on ${day}`;
  return ahead < 15 ? `Due in ${ahead} days, on ${day}` : `Due on ${day}`;
}

export function money(b: Bill): string {
  if (!b.currency) return b.amount;
  try {
    return new Intl.NumberFormat(undefined, { style: 'currency', currency: b.currency }).format(
      Number(b.amount),
    );
  } catch {
    return `${b.amount} ${b.currency}`;
  }
}

const VEHICLE = { flight: 'Flight', train: 'Train', bus: 'Bus', ferry: 'Ferry' } as const;

/** What a part of a trip is called: `Flight AE 1166`. */
export function legName(t: Trip, leg: Leg): string {
  if (t.mode === 'stay') return 'Stay';
  if (t.mode === 'car') return 'Rental car';
  const name = VEHICLE[t.mode];
  if (!leg.number) return t.by ? `${name} with ${t.by}` : name;
  return leg.number.toLowerCase().includes(name.toLowerCase()) ? leg.number : `${name} ${leg.number}`;
}

/** How long it takes, when both clocks are known. */
export function duration(leg: Leg): string {
  const [from, to] = [leg.start.at, leg.end?.at];
  if (from == null || to == null || leg.start.local.length < 16 || to <= from) return '';
  const minutes = Math.round((to - from) / 60_000);
  const [h, m] = [Math.floor(minutes / 60), minutes % 60];
  return [h && `${h} h`, m && `${m} min`].filter(Boolean).join(' ');
}

export function nights(leg: Leg): string {
  if (!leg.end) return '';
  const n = Math.round((dateOf(dayOf(leg.end)).getTime() - dateOf(dayOf(leg.start)).getTime()) / DAY);
  return n > 0 ? `${n} ${n === 1 ? 'night' : 'nights'}` : '';
}

/** Without the zone of the place only another day says so. */
export const isOver = (m: Moment, now: number): boolean =>
  m.at != null ? m.at < now : dayOf(m) < dayKey(new Date(now));

/** The part that is still to come, or the last one. */
export function nextLeg(t: Trip, now: number): number {
  const next = t.legs.findIndex((leg) => !isOver(leg.end ?? leg.start, now));
  return next < 0 ? t.legs.length - 1 : next;
}

const small = ['no', 'one', 'two', 'three', 'four', 'five', 'six', 'seven', 'eight', 'nine', 'ten'];
export function bookingName(b: Booking): string {
  if (b.what === 'event') return 'Event';
  if (b.what === 'appointment') return 'Appointment';
  return b.people ? `Table for ${small[b.people] ?? b.people}` : 'Table';
}

/** “Friday, 1 January, 7:30 PM”, or how near it is. */
export function bookingWhen(b: Booking, now: number): string {
  const day = dayOf(b.start);
  const ahead = daysAhead(day, now);
  const name = ahead === 0 ? 'Today' : ahead === 1 ? 'Tomorrow' : longDay(day, now);
  return [name, clockThere(b.start)].filter(Boolean).join(', ');
}

/** A row of the calendar: what it is, and what else there is to know. */
export function comingRow(c: Coming, day: string): { title: string; note: string } {
  const { fact: f } = c;
  switch (f.kind) {
    case 'parcel':
      return {
        title: f.what ?? (f.shop ? `Parcel from ${f.shop}` : 'Parcel'),
        note: [f.what && f.shop ? `Parcel from ${f.shop}` : '', f.carrier].filter(Boolean).join(' · '),
      };
    case 'bill':
      return { title: f.who, note: `${money(f)} to pay` };
    case 'booking':
      return {
        title: f.name,
        note: [f.what === 'table' ? bookingName(f) : '', f.seat && `Seat ${f.seat}`, f.place]
          .filter(Boolean)
          .join(' · '),
      };
    case 'trip':
      return tripRow(c, f, day);
  }
}

function tripRow(c: Coming, t: Trip, day: string): { title: string; note: string } {
  const leg = t.legs[c.leg];
  if (t.mode === 'stay') {
    const step = c.firstDay === day ? 'Check in' : c.lastDay === day ? 'Check out' : '';
    return { title: leg.from.name, note: [step, leg.from.address].filter(Boolean).join(' · ') };
  }
  if (t.mode === 'car') {
    const place = (c.ends && leg.to) || leg.from;
    return { title: c.ends ? 'Bring back the car' : 'Pick up the car', note: place.name };
  }
  // Somewhere else the clock says something else.
  const there = clockThere(leg.start);
  const local = there && there !== clock(c.start) ? `${there} local time` : '';
  return {
    title: `${leg.from.name} → ${leg.to?.name ?? ''}`,
    note: [local, legName(t, leg), leg.seat && `Seat ${leg.seat}`, leg.gate && `Gate ${leg.gate}`]
      .filter(Boolean)
      .join(' · '),
  };
}

const bare = (s: string) => s.toLowerCase().replace(/[^\p{L}\p{N}]/gu, '');

/** Google puts flights from mail into its calendar too. One row is enough. */
export function inCalendar(c: Coming, events: AgendaEvent[]): boolean {
  const { fact: f } = c;
  if (f.kind !== 'trip' && f.kind !== 'booking') return false;
  const names =
    f.kind === 'trip'
      ? [t(f.reference), t(f.legs[c.leg].number), t(f.legs[c.leg].to?.name), t(f.legs[c.leg].from.name)]
      : [t(f.reference), t(f.name)];
  const signs = names.filter((n) => n.length > 3);
  return events.some((e) => {
    if (e.firstDay !== c.firstDay || (!e.allDay && !c.allDay && Math.abs(e.start - c.start) > 45 * 60_000))
      return false;
    const said = bare(`${e.title} ${e.location} ${e.description}`);
    return signs.some((s) => said.includes(s));
  });
  function t(s: string | null | undefined): string {
    return bare(s ?? '');
  }
}

/** The end of the last day that is looked at: half a year. */
export const horizon = (now: number): number => startOfDay(now, 183);
