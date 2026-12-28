import { describe, expect, it } from 'vitest';
import { describeEntry } from './did';
import type { LogEntry, Tried } from './ipc';
import { say, show } from './trial';

const tried = (threadId: string, fit: Tried['fit'], byUser = false): Tried => ({
  threadId,
  messageId: threadId,
  from: 'Ada',
  subject: threadId,
  at: 0,
  fit,
  reason: '',
  byUser,
});
const lines = (all: ReturnType<typeof show>) =>
  all.map((s) => `${s.tried.threadId} ${s.fits ? 'fits' : 'near'}${s.change ? ` ${s.change}` : ''}`);

describe('trying a rule', () => {
  it('shows what fits and what it just missed', () => {
    const first = [tried('a', 'yes'), tried('b', 'close'), tried('c', 'no')];
    expect(lines(show(first, null))).toEqual(['a fits', 'b near']);
  });

  it('shows what is different from the last time', () => {
    const before = [tried('a', 'yes'), tried('b', 'close'), tried('c', 'yes'), tried('d', 'no')];
    const after = [
      tried('a', 'no'),
      tried('b', 'yes'),
      tried('c', 'yes'),
      tried('d', 'no'),
      tried('e', 'yes'),
    ];
    expect(lines(show(after, before))).toEqual(['a near gone', 'b fits new', 'c fits', 'e fits']);
  });

  it('leaves a conversation in its place while the user says what is wrong', () => {
    const first = show([tried('a', 'yes'), tried('b', 'close')], null);
    const said = say(say(first, 'a', false), 'b', true);
    expect(lines(said)).toEqual(['a fits', 'b near']);
    expect(said.map((s) => [s.tried.fit, s.tried.byUser])).toEqual([
      ['no', true],
      ['yes', true],
    ]);
    // Next time it is where it belongs, and no news to the one who said it.
    const again = show(
      said.map((s) => s.tried),
      [tried('a', 'yes'), tried('b', 'close')],
    );
    expect(lines(again)).toEqual(['a near', 'b fits']);
  });
});

describe('what a rule did', () => {
  const now = new Date(2026, 2, 2, 9);
  const entry = (did: LogEntry['did']) => describeEntry({ did } as LogEntry, now);
  it('says what it did, and what it left alone', () => {
    expect(entry([{ kind: 'addLabel', label: 'Invoices' }, { kind: 'markRead' }, { kind: 'archive' }])).toBe(
      'Added Invoices, marked it as read and archived it',
    );
    expect(entry([{ kind: 'star' }, { kind: 'snooze', not: '“News” had archived it' }])).toBe(
      'Starred it. Not snoozed: “News” had archived it',
    );
    expect(entry([{ kind: 'archive', not: 'you had opened it' }])).toBe('Not archived: you had opened it');
    const until = new Date(2026, 2, 3, 8).getTime();
    expect(entry([{ kind: 'snooze', until }])).toMatch(/^Snoozed it until tomorrow, 8:00/);
  });
});
