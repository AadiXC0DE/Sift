/**
 * A stand-in for the calendar commands. The events are those of the demo
 * mailbox, on the days after the browser's own today.
 *
 * `?scenario=demo` has a calendar; elsewhere `?calendar=1` adds it.
 */
import demo from '../../src-tauri/assets/demo-calendar.json';
import type {
  AgendaEvent,
  Answer,
  CalendarStatus,
  FreeDay,
  Invitation,
  Person,
  Times,
} from '../../src/features/calendar/ipc';
import { emit } from './bus';

const params = new URLSearchParams(typeof window === 'undefined' ? '' : window.location.search);
const connected = params.get('scenario') === 'demo' || params.has('calendar');

interface DemoEvent {
  id?: string;
  version?: number;
  day?: number;
  workday?: number;
  start?: string;
  minutes?: number;
  days?: number;
  zone?: string;
  repeats?: string;
  title: string;
  place?: string;
  link?: string;
  notes?: string;
  tentative?: boolean;
  organizer?: string[];
  people?: string[][];
}

const pad = (n: number) => String(n).padStart(2, '0');
const key = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
const plus = (d: Date, days: number) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + days);
const weekend = (d: Date) => d.getDay() === 0 || d.getDay() === 6;

function dateOf(e: DemoEvent): Date {
  let day = plus(new Date(), e.day ?? 0);
  if (e.workday === undefined) return day;
  for (let left = e.workday; ; day = plus(day, 1)) if (!weekend(day) && left-- === 0) return day;
}

/** The moment of a wall-clock time in a named zone. */
function inZone(day: string, time: string, zone?: string): number {
  if (!zone) return new Date(`${day}T${time}:00`).getTime();
  const utc = new Date(`${day}T${time}:00Z`).getTime();
  const there = new Date(utc).toLocaleString('sv-SE', { timeZone: zone });
  return utc - (new Date(`${there.replace(' ', 'T')}Z`).getTime() - utc);
}

function timesOf(e: DemoEvent, date: Date): Times {
  const firstDay = key(date);
  if (!e.start) {
    const end = plus(date, e.days ?? 1);
    return {
      start: date.getTime(),
      end: end.getTime(),
      allDay: true,
      firstDay,
      lastDay: key(plus(end, -1)),
    };
  }
  const start = inZone(firstDay, e.start, e.zone);
  const end = start + (e.minutes ?? 60) * 60_000;
  return { start, end, allDay: false, firstDay: key(new Date(start)), lastDay: key(new Date(end - 1)) };
}

const person = ([name, email, answer]: string[]): Person => ({
  name,
  email,
  answer: (answer as Answer) ?? 'none',
});
const joinOf = (link?: string) =>
  link ? { url: link, service: link.includes('zoom') ? 'Zoom' : 'Google Meet' } : null;
const ME = 'nora@harborstudio.example';

function eventsFrom(from: number, to: number): AgendaEvent[] {
  const all = (demo.events as DemoEvent[]).flatMap((e, i) => {
    const first = dateOf(e);
    const dates = e.repeats
      ? Array.from({ length: 14 }, (_, n) => plus(first, n)).filter((d) => !weekend(d))
      : [first];
    return dates.map((date) => ({
      ...timesOf(e, date),
      calendarId: 'demo',
      uid: `demo-${i}`,
      title: e.title,
      repeats: e.repeats ? 'Every weekday' : null,
      location: e.place ?? '',
      join: joinOf(e.link),
      description: e.notes ?? '',
      organizer: e.organizer ? person(e.organizer) : null,
      people: (e.people ?? []).map(person),
      tentative: !!e.tentative,
      answer: (e.people ?? []).map(person).find((p) => p.email === ME)?.answer ?? null,
    }));
  });
  return all
    .filter((e) => e.start < to && Math.max(e.end, e.start + 1) > from)
    .sort((a, b) => a.start - b.start || Number(b.allDay) - Number(a.allDay) || a.end - b.end);
}

let status: CalendarStatus = {
  calendars: connected
    ? [{ id: 'demo', name: 'Studio', color: 'violet', fetchedAt: Date.now() - 4 * 60_000, error: null }]
    : [],
  hours: { days: [1, 2, 3, 4, 5], start: 540, end: 1020, length: 30 },
};
const patches: Record<string, Partial<Invitation>> = {};
const answers: Record<string, { answer: Answer; opId: number }> = {};
let failure: { code: string; message: string; retryable: boolean } | null = null;

function throwIfAsked(): void {
  const error = failure;
  failure = null;
  if (error) throw error;
}

function invitationOf(messageId: string, stateOf: Outbox['state']): Invitation | null {
  const all = demo.invitations as Record<string, DemoEvent>;
  const e = connected ? all[messageId] : undefined;
  if (!e) return null;
  const when = timesOf(e, dateOf(e));
  const same = Object.values(all).filter((o) => e.id && o.id === e.id);
  const earlier = same.find((o) => (o.version ?? 0) < (e.version ?? 0));
  const before = earlier && timesOf(earlier, dateOf(earlier));
  const outdated = same.some((o) => (o.version ?? 0) > (e.version ?? 0));
  const day = key(dateOf(e));
  const local = (minutes: number) => {
    const [h, m] = e.start!.split(':').map(Number);
    return `${day}T${pad(h + Math.floor((m + minutes) / 60))}:${pad((m + minutes) % 60)}`;
  };
  const given = answers[e.id ?? messageId];
  const state = given && stateOf(given.opId);
  return {
    kind: 'request',
    changed: !!earlier,
    outdated,
    title: e.title,
    when,
    theirs:
      e.zone && inZone(day, e.start!, e.zone) !== inZone(day, e.start!)
        ? { place: e.zone.split('/')[1], start: local(0), end: local(e.minutes ?? 60) }
        : null,
    repeats: null,
    single: false,
    location: e.place ?? '',
    join: joinOf(e.link),
    organizer: e.organizer ? person(e.organizer) : null,
    mine: false,
    people: (e.people ?? []).map(person),
    others: 0,
    before: before ? { when: before, location: null } : null,
    invited: ME,
    canAnswer: !outdated,
    answer: given?.answer ?? 'none',
    delivery: state === 'pending' ? 'waiting' : state === 'failed' ? 'failed' : null,
    earlier: 'none',
    ...patches[messageId],
  };
}

function freeTime(length: number): FreeDay[] {
  const found: FreeDay[] = [];
  for (let n = 1; found.length < 4; n++) {
    const day = key(plus(new Date(), n));
    if (!status.hours.days.includes(plus(new Date(), n).getDay() || 7)) {
      if (n > 21) break;
      continue;
    }
    const range = (from: string, to: string) => ({ start: inZone(day, from), end: inZone(day, to) });
    const ranges = [
      [range('09:45', '12:00'), range('13:00', '15:00')],
      [range('11:00', '13:00'), range('15:00', '17:00')],
      [range('09:45', '12:00'), range('13:15', '14:15'), range('16:00', '17:00')],
      [range('09:45', '17:00')],
    ][found.length];
    found.push({ day, free: ranges.filter((r) => r.end - r.start >= length * 60_000) });
  }
  return found.filter((d) => d.free.length);
}

/** What the fixture's outbox does for an answer, like for any other message. */
interface Outbox {
  enqueue: (accountId: string, subject: string, to: string) => { opId: number; notBefore: number };
  cancel: (opId: number) => boolean;
  state: (opId: number) => string | undefined;
}

export function calendarCommands(outbox: Outbox) {
  return {
    calendar_status: () => status,
    calendar_add: (args: Record<string, unknown>) => {
      throwIfAsked();
      if (!/^(https|webcal):\/\//i.test(args.address as string)) {
        throw {
          code: 'calendar',
          message: 'Only addresses that start with https:// are safe for a private calendar.',
          retryable: false,
        };
      }
      const row = {
        id: status.calendars.length ? `calendar-${status.calendars.length}` : 'demo',
        name: (args.name as string) || 'Studio',
        color: args.color as string,
        fetchedAt: Date.now(),
        error: null,
      };
      status = { ...status, calendars: [...status.calendars, row] };
      return status;
    },
    calendar_update: ({ id, ...change }: Record<string, unknown>) => {
      status = {
        ...status,
        calendars: status.calendars.map((c) => (c.id === id ? { ...c, ...change } : c)),
      };
      return status;
    },
    calendar_remove: (args: Record<string, unknown>) => {
      status = { ...status, calendars: status.calendars.filter((c) => c.id !== args.id) };
      return status;
    },
    calendar_refresh: () => status,
    calendar_hours_set: (args: Record<string, unknown>) => {
      status = { ...status, hours: args.hours as CalendarStatus['hours'] };
      return status;
    },
    calendar_agenda: (args: Record<string, unknown>) =>
      status.calendars.some((c) => c.id === 'demo') ? eventsFrom(Number(args.from), Number(args.to)) : [],
    calendar_free_time: (args: Record<string, unknown>) => freeTime(Number(args.length)),
    invitation_get: (args: Record<string, unknown>) => invitationOf(String(args.messageId), outbox.state),
    invitation_answer: (args: Record<string, unknown>) => {
      throwIfAsked();
      const messageId = String(args.messageId);
      const event = (demo.invitations as Record<string, DemoEvent>)[messageId];
      const id = event.id ?? messageId;
      if (answers[id]) outbox.cancel(answers[id].opId);
      const send = outbox.enqueue(
        String(args.accountId),
        `${args.answer}: ${event.title}`,
        event.organizer![1],
      );
      answers[id] = { answer: args.answer as Answer, opId: send.opId };
      return { send, invitation: invitationOf(messageId, outbox.state) };
    },
    invitation_undo: (args: Record<string, unknown>) => {
      const opId = Number(args.opId);
      const undone = outbox.cancel(opId);
      if (undone) for (const id in answers) if (answers[id].opId === opId) delete answers[id];
      return undone;
    },
  };
}

export const calendarControl = {
  /** Change what an invitation says, for the states the demo does not have. */
  patchInvitation: (messageId: string, patch: Partial<Invitation>) => {
    patches[messageId] = { ...patches[messageId], ...patch };
  },
  /** The server stopped answering for the first calendar. */
  breakCalendar: (error: string | null) => {
    status = { ...status, calendars: status.calendars.map((c, i) => (i ? c : { ...c, error })) };
    emit('calendar:changed', null);
  },
  failNext: (error: NonNullable<typeof failure>) => {
    failure = error;
  },
};
