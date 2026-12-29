import { useEffect } from 'react';
import { create } from 'zustand';
import { on } from '../../app/ipc/events';
import type { ThreadRef } from '../../app/ipc/types';
import { useAi } from '../ai/aiStore';
import { ai, type AiStatus } from '../ai/ipc';
import { useOnTheWay } from '../on-the-way/onTheWay';
import { forYou, type Ready } from './ipc';

export const keyOf = (t: ThreadRef): string => `${t.accountId}:${t.threadId}`;
export const refOf = (item: Ready): ThreadRef => ({ accountId: item.row.accountId, threadId: item.row.id });

interface ForYouState {
  items: Ready[];
  /** Conversations that are still being read. */
  reading: number;
  loaded: boolean;
  /** Dealt with here; the next answer from the backend confirms it. */
  gone: ReadonlySet<string>;
  load: (accountIds: string[]) => Promise<void>;
  drop: (item: Ready) => () => void;
  /** It isn't dealt with after all, whether or not the backend noticed. */
  restore: (item: Ready) => void;
}

let asked = 0;

export const useForYou = create<ForYouState>((set) => ({
  items: [],
  reading: 0,
  loaded: false,
  gone: new Set(),
  load: async (accountIds) => {
    const ask = ++asked;
    const found = await forYou.list(accountIds).catch(() => null);
    if (!found || ask !== asked) return;
    set((s) => ({
      ...found,
      loaded: true,
      // What is no longer in the list needs no mark, so it can come back.
      gone: new Set([...s.gone].filter((key) => found.items.some((i) => keyOf(refOf(i)) === key))),
    }));
  },
  drop: (item) => {
    const key = keyOf(refOf(item));
    set((s) => ({ gone: new Set([...s.gone, key]) }));
    return () => useForYou.getState().restore(item);
  },
  restore: (item) => {
    const key = keyOf(refOf(item));
    set((s) => ({ gone: new Set([...s.gone].filter((k) => k !== key)) }));
  },
}));

/** What is on the list now: not what was answered a moment ago. */
export function useReady(): Ready[] {
  const { items, gone } = useForYou();
  const sent = useOnTheWay((s) => s.rows);
  return items.filter(
    (i) =>
      !gone.has(keyOf(refOf(i))) &&
      !sent.some((r) => r.accountId === i.row.accountId && r.threadId === i.row.id),
  );
}

/** Whether the AI does anything by itself. */
export const helps = (status: AiStatus | null): boolean =>
  status?.provider != null && (status.prepareInbox || status.followUps);

/** The same, or a rule may have something ready. */
const hasReady = (status: AiStatus | null): boolean =>
  helps(status) || (status?.provider != null && status.provider === status.rulesWith);

const COALESCE_MS = 150;

/** Keeps the list, and the number beside its name, current. Mounted once. */
export function useFollowForYou(accountIds: string[]): void {
  const on_ = useAi((s) => hasReady(s.status));
  const key = accountIds.join('\n');
  useEffect(() => {
    if (!on_ || !key) return useForYou.setState({ items: [], reading: 0, loaded: false });
    let timer: ReturnType<typeof setTimeout> | undefined;
    let ended = false;
    const offs: (() => void)[] = [];
    const look = () => {
      clearTimeout(timer);
      timer = setTimeout(() => void useForYou.getState().load(key.split('\n')), COALESCE_MS);
    };
    look();
    for (const event of ['store:threads', 'prepared:changed', 'rules:changed'] as const) {
      void on(event, look)
        .then((off) => (ended ? off() : offs.push(off)))
        .catch(() => {});
    }
    return () => {
      ended = true;
      clearTimeout(timer);
      offs.forEach((off) => off());
    };
  }, [on_, key]);
}

/** Learn how the user writes from what they sent, once, without holding up anything. */
export async function learnStyle(accountIds: string[]): Promise<void> {
  try {
    const { text } = await ai.run(crypto.randomUUID(), { kind: 'style', accountIds }, () => {});
    // Unless they wrote something about it themselves in the meantime.
    if (text && !useAi.getState().status?.style) useAi.getState().apply(await ai.update({ style: text }));
  } catch {
    // Settings has a button for it.
  }
}
