import { create } from 'zustand';
import { api } from '../app/ipc/commands';
import { on } from '../app/ipc/events';
import type { Label } from '../app/ipc/types';

/**
 * Display names for label ids, indexed by `(accountId, labelId)` (P3.6).
 *
 * Provider label ids (`Label_...`, `imap:...`) are only unique within an
 * account: two accounts can both own a label named "Client Work" with
 * different ids. Indexing by account keeps a row's chip, its label view and its
 * mutation target on the same account, so a name can never resolve to the
 * other account's label.
 */
export function labelKey(accountId: string, labelId: string): string {
  return `${accountId}\u0000${labelId}`;
}

interface LabelsState {
  /** `${accountId}\0${labelId}` -> display name. */
  names: Record<string, string>;
  /** The same index holding the whole label, for the palette. */
  labels: Record<string, Label>;
  /** What a chip needs. Counts change all the time and this does not, so rows
   * that show a label are not drawn again for them. */
  looks: Record<string, Look>;
  /** Index an already-fetched label list for one account. */
  apply: (accountId: string, labels: Label[]) => void;
  /** Fetch and index the labels of accounts that are not loaded yet. */
  ensure: (accountIds: string[]) => void;
  /** Fetch them again: something about them, or their counts, has changed. */
  refresh: (accountIds: string[]) => void;
}

type Look = Pick<Label, 'account_id' | 'name' | 'color_bg'>;

const loaded = new Set<string>();
const inflight = new Set<string>();
/** Changed while they were being fetched, so what comes back can be too old. */
const again = new Set<string>();
let subscribed = false;

/** The old object when nothing in it is different. */
const kept = <T>(old: T, next: T): T => (JSON.stringify(old) === JSON.stringify(next) ? old : next);

/**
 * A label rename or a new label changes the names shown on rows and in the
 * reader. Invalidate that account only, then re-index it once.
 */
function subscribe(): void {
  if (subscribed) return;
  subscribed = true;
  const changed = new Set<string>();
  let timer: ReturnType<typeof setTimeout> | undefined;
  // A sync announces labels in bursts; one look per burst is enough. The number
  // beside Drafts comes with the labels too.
  for (const event of ['store:labels', 'store:drafts'] as const) {
    on<{ account_id?: string }>(event, (payload) => {
      if (payload?.account_id) changed.add(payload.account_id);
      else if (event === 'store:drafts') loaded.forEach((id) => changed.add(id));
      timer ??= setTimeout(() => {
        timer = undefined;
        useLabels.getState().refresh([...changed]);
        changed.clear();
      }, 80);
    }).catch(() => {
      // No event bridge (plain browser): names stay as last fetched.
    });
  }
}

export const useLabels = create<LabelsState>((set) => ({
  names: {},
  labels: {},
  looks: {},
  apply: (accountId, list) =>
    set((s) => {
      const prefix = labelKey(accountId, '');
      const others = <T>(map: Record<string, T>) =>
        Object.fromEntries(Object.entries(map).filter(([key]) => !key.startsWith(prefix)));
      // Replacing the account's entries is what makes a deleted label go away.
      const names = others(s.names);
      const labels = others(s.labels);
      const looks = others(s.looks);
      for (const l of list) {
        names[labelKey(accountId, l.id)] = l.name;
        labels[labelKey(accountId, l.id)] = l;
        looks[labelKey(accountId, l.id)] = { account_id: accountId, name: l.name, color_bg: l.color_bg };
      }
      return { names: kept(s.names, names), labels, looks: kept(s.looks, looks) };
    }),
  ensure: (accountIds) => {
    subscribe();
    for (const id of accountIds) {
      if (!id || loaded.has(id) || inflight.has(id)) continue;
      inflight.add(id);
      void api
        .labels_list(id)
        .then((labels) => {
          loaded.add(id);
          useLabels.getState().apply(id, labels);
        })
        .catch(() => {
          // Offline: the account stays unloaded, so the next ensure retries.
        })
        .finally(() => {
          inflight.delete(id);
          if (again.delete(id)) useLabels.getState().refresh([id]);
        });
    }
  },
  refresh: (accountIds) => {
    for (const id of accountIds) {
      if (inflight.has(id)) again.add(id);
      loaded.delete(id);
    }
    useLabels.getState().ensure(accountIds);
  },
}));

/** Test seam: forget what has been fetched. */
export function resetLabelIndex(): void {
  loaded.clear();
  inflight.clear();
  again.clear();
  useLabels.setState({ names: {}, labels: {}, looks: {} });
}
