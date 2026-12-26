import { call } from '../../app/ipc/commands';
import type { GestureTarget, InboxTab } from '../../app/ipc/types';
import type { AiProvider } from '../ai/ipc';

export interface SortingStatus {
  /** Messages sorted today, and the most there can be. */
  used: number;
  limit: number;
  /** Why nothing is sorted at the moment. */
  paused: string | null;
  /** Whose AI the user agreed to. */
  with: AiProvider | null;
  /** Whether that is the one that is connected. */
  agreed: boolean;
}

/** A conversation a description was tried on. */
export interface Looked {
  accountId: string;
  threadId: string;
  messageId: string;
  from: string;
  subject: string;
  at: number;
  belongs: boolean;
  reason: string;
  /** The user said so, and not the AI. */
  byUser: boolean;
}

/** Mirrors `src-tauri/src/commands/sorting.rs`. */
export const sorting = {
  status: () => call<SortingStatus>('sorting_status'),
  /** Let the AI that is connected now sort new mail. */
  agree: () => call<SortingStatus>('sorting_agree'),
  retry: () => call<SortingStatus>('sorting_retry'),
  /** `ai.cancel(id)` stops it. */
  try: (id: string, tab: InboxTab, said: Looked[]) => call<Looked[]>('sorting_try', { id, tab, said }),
  save: (tab: InboxTab, looked: Looked[]) => call<InboxTab[]>('sorting_save', { tab, looked }),
  /** Returns what `undo` needs. `null` takes it out of the tab it is in. */
  move: (target: GestureTarget, tab: string | null) => call<unknown>('sorting_move', { target, tab }),
  undo: (target: GestureTarget, before: unknown) => call<void>('sorting_undo', { target, before }),
};
