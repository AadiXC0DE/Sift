import { create } from 'zustand';
import type { ComposeRequest } from '../features/compose/replyContext';

export type UtilityPanel = 'send_later' | 'reminders' | 'ask' | 'catch_up' | 'clean_up' | 'calendar';
/** Panels whose rows open in the reader, which stays beside them. */
export const readsBeside = (utility: UtilityPanel | null): boolean =>
  utility === 'ask' || utility === 'catch_up' || utility === 'calendar';
export const SETTINGS_TABS = [
  'General',
  'Appearance',
  'Accounts',
  'AI',
  'Calendar',
  'Notifications',
  'VIPs',
  'Rules',
  'Snippets',
  'Shortcuts',
  'Privacy',
  'Storage',
  'Updates',
  'Advanced',
] as const;
export type SettingsTab = (typeof SETTINGS_TABS)[number];

/**
 * Which app-level surface is open. It is a store rather than `App` state so a
 * shortcut, a palette command and a button all open a surface the same way.
 */
interface UiState {
  palette: boolean;
  settings: boolean;
  settingsTab: SettingsTab;
  help: boolean;
  addAccount: boolean;
  compose: ComposeRequest | null;
  /** Send Later and Reminders replace the list column; they are not mailboxes. */
  utility: UtilityPanel | null;
  sidebarHidden: boolean;
  setPalette: (open: boolean) => void;
  openSettings: (tab?: SettingsTab) => void;
  closeSettings: () => void;
  setSettingsTab: (tab: SettingsTab) => void;
  setHelp: (open: boolean) => void;
  setAddAccount: (open: boolean) => void;
  setCompose: (request: ComposeRequest | null) => void;
  setUtility: (utility: UtilityPanel | null) => void;
  toggleUtility: (utility: UtilityPanel) => void;
  toggleSidebar: () => void;
}

export const useUi = create<UiState>((set) => ({
  palette: false,
  settings: false,
  settingsTab: 'General',
  help: false,
  addAccount: false,
  compose: null,
  utility: null,
  sidebarHidden: false,
  setPalette: (palette) => set({ palette }),
  openSettings: (tab) => set((s) => ({ settings: true, settingsTab: tab ?? s.settingsTab })),
  closeSettings: () => set({ settings: false }),
  setSettingsTab: (settingsTab) => set({ settingsTab }),
  setHelp: (help) => set({ help }),
  setAddAccount: (addAccount) => set({ addAccount }),
  setCompose: (compose) => set({ compose }),
  setUtility: (utility) => set({ utility }),
  toggleUtility: (utility) => set((s) => ({ utility: s.utility === utility ? null : utility })),
  toggleSidebar: () => set((s) => ({ sidebarHidden: !s.sidebarHidden })),
}));

/** Any overlay covers the reader: its mark-read timer must not run behind it. */
export const anyOverlayOpen = (s: UiState): boolean =>
  s.palette || s.settings || s.help || s.addAccount || s.compose != null;
