/** What a trial shows, and what is different from the one before. */
import type { Tried } from './ipc';

export type Change = 'new' | 'gone';

/** A conversation in the place it has in the list. It stays there while the user says what is wrong. */
export interface Shown {
  tried: Tried;
  /** Among those it fits, or below them. */
  fits: boolean;
  change: Change | null;
}

/** What to show of a trial: what fits, what it just missed, and what fitted the last time. */
export function show(after: Tried[], before: Tried[] | null): Shown[] {
  const fitted = new Map(before?.map((t) => [t.threadId, t.fit === 'yes']));
  return after.flatMap((tried) => {
    const fits = tried.fit === 'yes';
    const was = fitted.get(tried.threadId);
    // What the user said themselves is no news to them.
    const change = tried.byUser || was === undefined || was === fits ? null : fits ? 'new' : 'gone';
    if (!fits && tried.fit !== 'close' && !tried.byUser && !change) return [];
    return [{ tried, fits, change }];
  });
}

/** The user says whether a conversation fits. */
export const say = (all: Shown[], threadId: string, fits: boolean): Shown[] =>
  all.map((s) =>
    s.tried.threadId === threadId
      ? { ...s, change: null, tried: { ...s.tried, fit: fits ? 'yes' : 'no', byUser: true } }
      : s,
  );
