import { call } from '../../app/ipc/commands';
import type { Times } from '../calendar/ipc';
import { timezoneName } from '../mail-utilities/time';

/** Mirrors `src-tauri/src/people` and `commands/people.rs`. */

/** A message, and where to find it. */
export interface Place {
  accountId: string;
  threadId: string;
  messageId: string;
  at: number;
}

export interface Meeting extends Times {
  calendarId: string;
  uid: string;
  title: string;
}

/** What the mail on this computer says about a person. */
export interface Person {
  email: string;
  /** Other addresses that are surely theirs. */
  others: string[];
  first: Place | null;
  theyWrote: Place | null;
  youWrote: Place | null;
  /** Newest first. */
  conversations: (Place & { subject: string })[];
  /** Whether there are more conversations than these. */
  more: boolean;
  files: (Place & { name: string })[];
  /** What the user wrote down. */
  note: string;
  meeting: Meeting | null;
}

export const LONGEST_NOTE = 4000;

export const people = {
  get: (email: string) => call<Person>('person_get', { email, timezone: timezoneName() }),
  setNote: (addresses: string[], note: string) => call<void>('person_note_set', { addresses, note }),
};
