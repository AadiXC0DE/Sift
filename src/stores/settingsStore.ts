import { create } from 'zustand';
import { applyUiFont } from '../lib/fonts';
import { api } from '../app/ipc/commands';
import { defaultSettings, type Settings } from '../app/ipc/types';
import { accentHex } from '../lib/colors';
import { paintTheme, readTheme } from '../features/themes/theme';
import { useView, type PaneLayout } from './viewStore';
// The body cache owns the privacy generation its keys carry (P9.2): a policy
// change has to invalidate every cached body, so the settings store is where
// that generation is bumped. The cache module is a leaf (types only), so this
// is not a cycle.
import { bumpPrivacyGeneration } from '../features/thread-view/bodyCache';

interface S {
  settings: Settings;
  loaded: boolean;
  load: () => Promise<void>;
  set: (p: Partial<Settings>) => Promise<void>;
  setLocal: (p: Partial<Settings>) => void;
}

function applyTheme(s: Settings) {
  const root = document.documentElement;
  const dark =
    s.theme === 'dark' || (s.theme === 'system' && window.matchMedia('(prefers-color-scheme: dark)').matches);
  root.dataset.theme = dark ? 'dark' : 'light';
  root.dataset.accent = s.accent;
  const theme = readTheme(s.colorTheme);
  paintTheme(root, theme, dark, s.accent === 'theme' ? undefined : accentHex(s.accent));
  try {
    // For the first moment of the next launch; see index.html.
    const page = (dark ? theme?.dark : theme?.light)?.background;
    if (page) localStorage.setItem(`sift:page-${dark ? 'dark' : 'light'}`, page);
    else localStorage.removeItem(`sift:page-${dark ? 'dark' : 'light'}`);
  } catch {
    // Without storage the launch starts in Sift's own colour.
  }
  root.dataset.density = s.density;
  // What the user writes is as large as what they read.
  root.style.setProperty('--fs-message', `${s.messageFontSize}px`);
  applyUiFont(s.uiFont);
}

function applyPane(s: Settings) {
  const pane: PaneLayout = s.readingPane === 'bottom' || s.readingPane === 'off' ? s.readingPane : 'right';
  useView.getState().setPane(pane);
}

export const useSettings = create<S>((set, get) => ({
  settings: defaultSettings,
  loaded: false,
  load: async () => {
    try {
      const settings = await api.settings_get();
      set({ settings, loaded: true });
      applyTheme(settings);
      applyPane(settings);
    } catch {
      set({ settings: defaultSettings, loaded: true });
      applyPane(defaultSettings);
    }
  },
  set: async (p) => {
    const prev = get().settings;
    const next = { ...prev, ...p };
    set({ settings: next });
    applyTheme(next);
    if (p.readingPane) applyPane(next);
    if (p.interfaceScale) void api.window_scale(p.interfaceScale).catch(() => {});
    // A body rendered under one privacy policy must not survive a change to it.
    if (remotePolicyChanged(prev, next)) bumpPrivacyGeneration();
    try {
      await api.settings_set(p);
    } catch {
      /* offline: keep local */
    }
  },
  setLocal: (p) => {
    const prev = get().settings;
    const next = { ...prev, ...p };
    set({ settings: next });
    applyTheme(next);
    if (remotePolicyChanged(prev, next)) bumpPrivacyGeneration();
  },
}));

/** Whether two settings objects render the same message differently. */
export function remotePolicyChanged(prev: Settings, next: Settings): boolean {
  return prev.remoteContentMode !== next.remoteContentMode || prev.stripTrackers !== next.stripTrackers;
}

export { applyTheme };
