import { useEffect, useState } from 'react';
import { toast } from 'sonner';
import { create } from 'zustand';
import { on } from '../../app/ipc/events';
import type { ThreadDetail } from '../../app/ipc/types';
import { startOfDay } from '../calendar/days';
import { atHand, type Card, type Coming, type FreshCode } from './ipc';
import { horizon, spaced } from './words';

interface AtHandState {
  /** Codes that work, newest first. */
  codes: FreshCode[];
  /** From today on. */
  coming: Coming[];
  load: (accountIds: string[]) => Promise<void>;
}

const NONE: never[] = [];
let asked = 0;

export const useAtHand = create<AtHandState>((set) => ({
  codes: NONE,
  coming: NONE,
  load: async (accountIds) => {
    const ask = ++asked;
    const now = Date.now();
    // Without an answer the list and the calendar are what they were before.
    const [codes, coming] = await Promise.all([
      atHand.codes(accountIds).catch(() => null),
      atHand.coming(accountIds, startOfDay(now), horizon(now)).catch(() => null),
    ]);
    if (ask !== asked) return;
    set((s) => ({ codes: codes ?? s.codes, coming: coming ?? s.coming }));
  },
}));

const COALESCE_MS = 150;

/** Keeps codes and what is coming up current. Mounted once. */
export function useFollowAtHand(accountIds: string[]): void {
  const key = accountIds.join('\n');
  useEffect(() => {
    if (!key) return useAtHand.setState({ codes: NONE, coming: NONE });
    let timer: ReturnType<typeof setTimeout> | undefined;
    let ended = false;
    const offs: (() => void)[] = [];
    const look = () => {
      clearTimeout(timer);
      timer = setTimeout(() => void useAtHand.getState().load(key.split('\n')), COALESCE_MS);
    };
    look();
    for (const event of ['store:threads', 'facts:changed'] as const) {
      void on(event, look)
        .then((off) => (ended ? off() : offs.push(off)))
        .catch(() => {});
    }
    window.addEventListener('focus', look);
    return () => {
      ended = true;
      clearTimeout(timer);
      window.removeEventListener('focus', look);
      offs.forEach((off) => off());
    };
  }, [key]);
  // A code disappears by itself when it has done its time.
  const next = useAtHand((s) => Math.min(...s.codes.map((c) => c.until)));
  useEffect(() => {
    if (!Number.isFinite(next)) return;
    const timer = setTimeout(
      () => useAtHand.setState((s) => ({ codes: s.codes.filter((c) => c.until > Date.now()) })),
      Math.max(0, next - Date.now()) + 50,
    );
    return () => clearTimeout(timer);
  }, [next]);
}

/** Put a code on the clipboard. False when that isn't possible. */
export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    toast.error('The clipboard is unavailable');
    return false;
  }
}

export const newestCode = (): FreshCode | undefined =>
  useAtHand.getState().codes.find((c) => c.until > Date.now());

export async function copyNewestCode(): Promise<void> {
  const code = newestCode();
  if (!code) return void toast('No code came in the last few minutes.');
  if (await copyText(code.code)) toast.success(`Copied ${spaced(code.code)} from ${code.from}`);
}

/** The cards of the open conversation, also when its mail is read later. */
export function useCards(detail: Pick<ThreadDetail, 'accountId' | 'id' | 'atHand'> | null): Card[] {
  const [found, setFound] = useState<{ of: typeof detail; cards: Card[] }>({ of: null, cards: NONE });
  const { accountId, id } = detail ?? {};
  useEffect(() => {
    if (!detail || !accountId || !id) return;
    let live = true;
    let off = () => {};
    on('facts:changed', () => {
      atHand.ofThread(accountId, id).then(
        (cards) => live && setFound({ of: detail, cards }),
        () => {},
      );
    })
      .then((stop) => (live ? (off = stop) : stop()))
      .catch(() => {});
    return () => {
      live = false;
      off();
    };
  }, [detail, accountId, id]);
  return found.of === detail && detail ? found.cards : (detail?.atHand ?? NONE);
}

/** The time now, exact at the moments that change what is shown. */
export function useNow(at: number | null): number {
  const [now, setNow] = useState(() => Date.now());
  // A computer that slept doesn't notice that a timer is over.
  useEffect(() => {
    const look = () => setNow(Date.now());
    window.addEventListener('focus', look);
    return () => window.removeEventListener('focus', look);
  }, []);
  useEffect(() => {
    if (at == null || at <= now) return;
    // A timer can't wait longer than this.
    const timer = setTimeout(() => setNow(Date.now()), Math.min(at - now + 20, 2 ** 31 - 1));
    return () => clearTimeout(timer);
  }, [at, now]);
  return now;
}
