/** What a rule did, in words. */
import type { Did, LogEntry } from './ipc';
import { formatWhen } from '../snooze/when';

const DONE: Record<Did['kind'], (d: Did, now: Date) => string> = {
  addLabel: (d) => `added ${d.label ?? 'a label'}`,
  draftReply: () => 'wrote a reply',
  star: () => 'starred it',
  markRead: () => 'marked it as read',
  archive: () => 'archived it',
  snooze: (d, now) => (d.until ? `snoozed it until ${formatWhen(d.until, now)}` : 'snoozed it'),
  remind: (d, now) => (d.until ? `set a reminder for ${formatWhen(d.until, now)}` : 'set a reminder'),
  notify: () => 'told you',
  junk: () => 'moved it to Junk',
};
const NOT: Record<Did['kind'], string> = {
  addLabel: 'No label',
  draftReply: 'No reply',
  star: 'Not starred',
  markRead: 'Not marked as read',
  archive: 'Not archived',
  snooze: 'Not snoozed',
  remind: 'No reminder',
  notify: 'Not told',
  junk: 'Not moved to Junk',
};

/** “added Invoices and archived it”. Empty when it did nothing. */
export function describeDone(did: Did[], now = new Date()): string {
  const parts = did.filter((d) => !d.not).map((d) => DONE[d.kind](d, now));
  const last = parts.pop() ?? '';
  return parts.length ? `${parts.join(', ')} and ${last}` : last;
}

/** “Not snoozed: “News” had archived it”, for everything it left alone. */
export const describeNot = (did: Did[]): string[] =>
  did.filter((d) => d.not).map((d) => `${NOT[d.kind]}: ${d.not}`);

/** A line of the log: what it did and didn't, and why. */
export function describeEntry(entry: LogEntry, now = new Date()): string {
  const done = describeDone(entry.did, now);
  const said = [done && done.charAt(0).toUpperCase() + done.slice(1), ...describeNot(entry.did)];
  return said.filter(Boolean).join('. ');
}

export const canUndo = (entry: LogEntry): boolean => !entry.undone && entry.stays === null;
