import { call } from '../../app/ipc/commands';
import type { SendHandle } from '../../app/ipc/types';
import { timezoneName } from '../mail-utilities/time';

/** Mirrors `src-tauri/src/calendar` and `commands/calendar.rs`. */
export type Answer = 'none' | 'accepted' | 'tentative' | 'declined';

export interface Person {
  name: string;
  email: string;
  answer: Answer;
}

export interface Times {
  start: number;
  end: number;
  allDay: boolean;
  /** The first and the last day it touches, `YYYY-MM-DD`. */
  firstDay: string;
  lastDay: string;
}

export interface Join {
  url: string;
  service: string;
}

export interface AgendaEvent extends Times {
  calendarId: string;
  uid: string;
  title: string;
  repeats: string | null;
  location: string;
  join: Join | null;
  description: string;
  organizer: Person | null;
  people: Person[];
  tentative: boolean;
  /** What the user answered, when they are on the list. */
  answer: Answer | null;
}

export interface Invitation {
  kind: 'request' | 'cancel' | 'reply' | 'counter' | 'event';
  changed: boolean;
  /** A later message changed or cancelled it. */
  outdated: boolean;
  title: string;
  when: Times;
  /** The same time where the organizer is, as local time without a zone. */
  theirs: { place: string; start: string; end: string } | null;
  repeats: string | null;
  /** Only one day of a repeated event. */
  single: boolean;
  location: string;
  join: Join | null;
  organizer: Person | null;
  mine: boolean;
  people: Person[];
  /** Other events in the same file. */
  others: number;
  before: { when: Times | null; location: string | null } | null;
  invited: string | null;
  canAnswer: boolean;
  answer: Answer;
  delivery: 'waiting' | 'failed' | null;
  earlier: Answer;
}

export interface CalendarRow {
  id: string;
  name: string;
  color: string;
  fetchedAt: number | null;
  error: string | null;
}

/** When the user can meet. Minutes after midnight; 1 is Monday. */
export interface Hours {
  days: number[];
  start: number;
  end: number;
  length: number;
}

export interface CalendarStatus {
  calendars: CalendarRow[];
  hours: Hours;
}

export interface FreeDay {
  day: string;
  free: { start: number; end: number }[];
}

export const calendar = {
  status: () => call<CalendarStatus>('calendar_status'),
  add: (address: string, name: string, color: string) =>
    call<CalendarStatus>('calendar_add', { address, name, color }),
  update: (id: string, change: { name?: string; color?: string }) =>
    call<CalendarStatus>('calendar_update', { id, ...change }),
  remove: (id: string) => call<CalendarStatus>('calendar_remove', { id }),
  refresh: () => call<CalendarStatus>('calendar_refresh'),
  setHours: (hours: Hours) => call<CalendarStatus>('calendar_hours_set', { hours }),
  agenda: (from: number, to: number) =>
    call<AgendaEvent[]>('calendar_agenda', { from, to, timezone: timezoneName() }),
  freeTime: (length: number) => call<FreeDay[]>('calendar_free_time', { length, timezone: timezoneName() }),
  invitation: (accountId: string, messageId: string) =>
    call<Invitation | null>('invitation_get', { accountId, messageId, timezone: timezoneName() }),
  answer: (accountId: string, messageId: string, answer: Answer) =>
    call<{ send: SendHandle; invitation: Invitation }>('invitation_answer', {
      accountId,
      messageId,
      answer,
      timezone: timezoneName(),
    }),
  undoAnswer: (opId: number) => call<boolean>('invitation_undo', { opId }),
};
