import { create } from 'zustand';
import { api } from '../../app/ipc/commands';
import type { InboxSplit, InboxTab } from '../../app/ipc/types';
import { useSettings } from '../../stores/settingsStore';
import { useUi } from '../../stores/uiStore';
import { useView } from '../../stores/viewStore';
import { prepares } from '../prepared/state';

/** What is in no tab, when the inbox isn't split into people and the rest. */
export const REST = 'rest';

/** A part of the inbox: one of Sift's own, a tab of the user, or the rest. */
export interface Place {
  /** `null` is the whole inbox. */
  id: string | null;
  label: string;
}

interface TabsState {
  tabs: InboxTab[];
  loaded: boolean;
  /** The part that was looked at last. */
  shown: string | null;
  /** One that is about to be made, for the settings to open with. */
  draft: InboxTab | null;
  load: () => Promise<void>;
  save: (tabs: InboxTab[]) => Promise<void>;
}

export const useTabs = create<TabsState>((set) => ({
  tabs: [],
  loaded: false,
  shown: null,
  draft: null,
  load: async () => {
    try {
      set({ tabs: await api.tabs_get(), loaded: true });
    } catch {
      // Without them the inbox is one list, and nothing in it is missing.
      set({ loaded: true });
    }
  },
  save: async (tabs) => set({ tabs: await api.tabs_set(tabs) }),
}));

/** The tabs over the inbox, in order. A conversation is in exactly one. */
export function places(split: boolean, tabs: InboxTab[]): Place[] {
  const own = tabs.map((t) => ({ id: t.id, label: t.name }));
  if (split) {
    return [
      { id: 'people', label: 'People' },
      ...own,
      { id: 'notifications', label: 'Notifications' },
      { id: 'newsletters', label: 'Newsletters' },
    ];
  }
  return own.length ? [...own, { id: REST, label: 'Everything else' }] : [{ id: null, label: 'Inbox' }];
}

/** The part to show: the last one, as long as it is still there. */
export const current = (all: Place[], shown: string | null): Place =>
  all.find((p) => p.id === shown) ?? all[0];

/** How a part is asked for: Sift's own by `split`, the others by `tab`. */
export function asQuery(id: string | null): { split: InboxSplit | null; tab: string | null } {
  if (id === 'people' || id === 'notifications' || id === 'newsletters') return { split: id, tab: null };
  return { split: null, tab: id };
}

export function showPlace(id: string | null): void {
  useTabs.setState({ shown: id });
  useUi.getState().setUtility(null);
  useView.getState().setView({ kind: 'inbox' });
}

/** Start a tab from the search that is open. */
export function tabFromSearch(): void {
  const { view } = useView.getState();
  if (view.kind !== 'search') return;
  useTabs.setState({ draft: { id: '', name: '', query: view.q } });
  useUi.getState().openSettings('Inbox');
}

/** Go one tab further, or back, and around at the end. */
export function stepPlace(by: 1 | -1): void {
  const { view } = useView.getState();
  const { tabs, shown } = useTabs.getState();
  const all = places(useSettings.getState().settings.splitInbox, tabs);
  if (view.kind !== 'inbox') return showPlace(all[0].id);
  // “Waiting for you” stands at the end, after the parts of the inbox.
  const stops = [...all.map((p) => p.id), ...(prepares() ? ['waiting'] : [])];
  const at = stops.indexOf(view.waiting ? 'waiting' : current(all, shown).id);
  const next = stops[(at + by + stops.length) % stops.length];
  if (next === 'waiting') useView.getState().setView({ kind: 'inbox', waiting: true });
  else showPlace(next);
}
