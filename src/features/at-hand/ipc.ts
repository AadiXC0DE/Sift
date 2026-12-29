import { call } from '../../app/ipc/commands';
import type { Times } from '../calendar/ipc';
import { timezoneName } from '../mail-utilities/time';

/** Mirrors `src-tauri/src/at_hand` and `commands/at_hand.rs`. */
export interface Code {
  kind: 'code';
  code: string;
  until: number;
  /** The mail says how long it works. Otherwise that is a guess. */
  stated: boolean;
}

export interface Parcel {
  kind: 'parcel';
  what: string | null;
  shop: string | null;
  carrier: string | null;
  number: string | null;
  link: string | null;
  /** The day it is expected, `YYYY-MM-DD`. */
  day: string | null;
  window: [string, string] | null;
  state: 'sent' | 'out' | 'pickup' | 'delivered' | 'problem' | 'cancelled' | null;
}

/** A time on the clock of its place: `2027-03-04T09:05`, or only the day. */
export interface Moment {
  local: string;
  at: number | null;
}

export interface Place {
  name: string;
  code: string | null;
  address: string | null;
}

export interface Leg {
  from: Place;
  to: Place | null;
  start: Moment;
  end: Moment | null;
  number: string | null;
  seat: string | null;
  coach: string | null;
  gate: string | null;
  terminal: string | null;
  platform: string | null;
}

export interface Barcode {
  format: 'qr' | 'aztec' | 'pdf417';
  message: string;
}

export interface Trip {
  kind: 'trip';
  mode: 'flight' | 'train' | 'bus' | 'ferry' | 'stay' | 'car';
  by: string | null;
  reference: string | null;
  legs: Leg[];
  cancelled: boolean;
  barcode: Barcode | null;
}

export interface Booking {
  kind: 'booking';
  what: 'table' | 'event' | 'appointment';
  name: string;
  place: string | null;
  start: Moment;
  end: Moment | null;
  people: number | null;
  seat: string | null;
  reference: string | null;
  cancelled: boolean;
  barcode: Barcode | null;
}

export interface Bill {
  kind: 'bill';
  who: string;
  /** A plain number with a currency, or the sum the way the mail writes it. */
  amount: string;
  currency: string | null;
  day: string;
  number: string | null;
  paid: boolean;
}

export type Fact = Code | Parcel | Trip | Booking | Bill;

/** A fact on the message it is shown with. */
export interface Card {
  messageId: string;
  /** The domain it is from. A name can be anybody's. */
  domain: string;
  fact: Fact;
}

export interface FreshCode {
  accountId: string;
  threadId: string;
  messageId: string;
  from: string;
  code: string;
  until: number;
}

/** Something with a day, for the calendar. */
export interface Coming extends Times {
  accountId: string;
  threadId: string;
  messageId: string;
  /** Which part of a trip, and whether this is where it ends. */
  leg: number;
  ends: boolean;
  fact: Exclude<Fact, Code>;
}

export interface OldCode {
  accountId: string;
  threadId: string;
  from: string;
}

export const atHand = {
  codes: (accountIds: string[]) => call<FreshCode[]>('at_hand_codes', { accountIds }),
  ofThread: (accountId: string, threadId: string) =>
    call<Card[]>('at_hand_of_thread', { accountId, threadId }),
  coming: (accountIds: string[], from: number, to: number) =>
    call<Coming[]>('at_hand_coming', { accountIds, from, to, timezone: timezoneName() }),
  oldCodes: (accountIds: string[]) => call<OldCode[]>('at_hand_old_codes', { accountIds }),
  hide: (accountId: string, messageId: string, hidden: boolean) =>
    call<void>('at_hand_hide', { accountId, messageId, hidden }),
};
