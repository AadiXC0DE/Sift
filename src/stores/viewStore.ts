import { create } from 'zustand';
import { labelKey, useLabels } from './labelsStore';
import type { ThreadRef, View } from '../app/ipc/types';

export type PaneLayout = 'right' | 'bottom' | 'off';

interface ViewState {
  accountScope: string | 'all';
  view: View;
  /**
   * The open conversation, qualified by account (P3.2). Provider thread IDs are
   * only unique within an account, so a bare id cannot identify a row.
   */
  openThread: ThreadRef | null;
  paneLayout: PaneLayout;
  /**
   * The user backed out of the reader on purpose. The list normally opens its
   * focused conversation when the reader is empty; this keeps it empty.
   */
  readerDismissed: boolean;
  closeReader: () => void;
  setView: (v: View) => void;
  setScope: (s: string | 'all') => void;
  setOpenThread: (ref: ThreadRef | null) => void;
  cyclePane: () => void;
  setPane: (p: PaneLayout) => void;
}

/**
 * Whether the label on screen exists in another account too. Ids are only
 * unique within one: over the Gmail API "Label_7" is a different label in each.
 */
function hasLabel(labelId: string, from: string | 'all', to: string): boolean {
  const { names } = useLabels.getState();
  const name = names[labelKey(to, labelId)];
  return name !== undefined && (from === 'all' || names[labelKey(from, labelId)] === name);
}

const order: PaneLayout[] = ['right', 'bottom', 'off'];

export const useView = create<ViewState>((set, get) => ({
  accountScope: 'all',
  view: { kind: 'inbox' },
  openThread: null,
  paneLayout: 'right',
  readerDismissed: false,
  closeReader: () => set({ openThread: null, readerDismissed: true }),
  setView: (view) => set({ view, openThread: null, readerDismissed: false }),
  // Narrowing the scope clears a reader that belongs to another account; the
  // list's auto-open effect restores a thread inside the new scope.
  // A label of the account that is left is not a mailbox of the new one.
  setScope: (accountScope) =>
    set((s) => ({
      accountScope,
      ...(s.view.kind === 'label' &&
      accountScope !== 'all' &&
      accountScope !== s.accountScope &&
      !hasLabel(s.view.labelId, s.accountScope, accountScope)
        ? { view: { kind: 'inbox' } }
        : {}),
      openThread:
        s.openThread && accountScope !== 'all' && s.openThread.accountId !== accountScope
          ? null
          : s.openThread,
    })),
  setOpenThread: (openThread) => set({ openThread, readerDismissed: false }),
  cyclePane: () => {
    const cur = get().paneLayout;
    set({ paneLayout: order[(order.indexOf(cur) + 1) % order.length] });
  },
  setPane: (paneLayout) => set({ paneLayout }),
}));

export function viewKey(view: View, scope: string | 'all'): string {
  return `${scope}:${JSON.stringify(view)}`;
}
