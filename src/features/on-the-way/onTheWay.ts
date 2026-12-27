import { useEffect } from 'react';
import { create } from 'zustand';
import { toast } from 'sonner';
import { api } from '../../app/ipc/commands';
import { on } from '../../app/ipc/events';
import type { OnTheWay } from '../../app/ipc/types';
import { readSiftError } from '../../lib/siftError';
import { useUi } from '../../stores/uiStore';
import { useView } from '../../stores/viewStore';

/**
 * Messages between Send and the copy in Gmail's Sent. Gmail files that copy
 * itself, some seconds later; until then the message is shown from its draft,
 * in Sent and in its conversation.
 */
interface OnTheWayState {
  rows: OnTheWay[];
  load: (accountIds: string[]) => Promise<void>;
}

const PREFIX = 'on-the-way:';
/** What the reader opens for a message that is in no conversation yet. */
export const readerId = (localId: string): string => PREFIX + localId;
export const isOnTheWay = (threadId: string | undefined): boolean => !!threadId?.startsWith(PREFIX);

/** One toast follows a message from Send to sent. */
export const sendToast = (opId: number): string => `send-${opId}`;

let asked = 0;

export const useOnTheWay = create<OnTheWayState>((set, get) => ({
  rows: [],
  load: async (accountIds) => {
    const ask = ++asked;
    const all = await api.on_the_way_list({ accountIds }).catch(() => null);
    if (!all || ask !== asked) return;
    const { openThread, setOpenThread } = useView.getState();
    for (const row of all) {
      // The copy takes the place of what stood in for it, also in the reader.
      if (row.arrivedIn && openThread?.threadId === readerId(row.localId)) {
        setOpenThread({ accountId: row.accountId, threadId: row.arrivedIn });
      }
      const before = get().rows.find((r) => r.opId === row.opId);
      if (row.state === 'sent' && before && before.state !== 'sent') {
        toast('Sent', { id: sendToast(row.opId), action: undefined, duration: 3000 });
      }
    }
    const rows = all.filter((r) => !r.arrivedIn);
    if (rows.length || get().rows.length) set({ rows });
  },
}));

/** Take a message back while that is possible, and go on writing it. */
export async function undoSend(opId: number): Promise<void> {
  try {
    const draft = await api.send_cancel({ opId });
    toast.dismiss(sendToast(opId));
    useUi.getState().setCompose({ mode: draft.mode || 'new', draftId: draft.localId });
  } catch (e) {
    toast.error(readSiftError(e).message);
  }
}

const COALESCE_MS = 60;

/** Keeps the list current; mounted once. */
export function useFollowSends(accountIds: string[]): void {
  const key = accountIds.join('\n');
  useEffect(() => {
    const ids = key ? key.split('\n') : [];
    let timer: ReturnType<typeof setTimeout> | undefined;
    let ended = false;
    const offs: (() => void)[] = [];
    const look = () => {
      clearTimeout(timer);
      timer = setTimeout(() => void useOnTheWay.getState().load(ids), COALESCE_MS);
    };
    look();
    for (const event of ['store:drafts', 'outbox:state', 'store:threads'] as const) {
      void on(event, look)
        .then((off) => (ended ? off() : offs.push(off)))
        .catch(() => {});
    }
    return () => {
      ended = true;
      clearTimeout(timer);
      offs.forEach((off) => off());
    };
  }, [key]);
}
