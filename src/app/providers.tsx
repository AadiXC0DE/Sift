import React, { useEffect } from 'react';
import { isTauri } from '@tauri-apps/api/core';
import { Toaster } from 'sonner';
import { Tooltip } from '@base-ui/react/tooltip';
import { useTabs } from '../features/tabs/tabsStore';
import { applyTheme, useSettings } from '../stores/settingsStore';
import { useAccounts } from '../stores/accountsStore';
import { useUpdates } from '../features/updates/updatesStore';
import { useKeymapStore } from '../keymap/keymapStore';
import { isMac } from '../lib/platform';

export function Providers({ children }: { children: React.ReactNode }) {
  const load = useSettings((s) => s.load);
  const refresh = useAccounts((s) => s.refresh);
  useEffect(() => {
    void useKeymapStore.getState().load();
    void useTabs.getState().load();
    refresh();
    /*
     * The one automatic update check (P11.1) rides on the settings load rather
     * than racing it: the user's choice is in hand before anything is checked,
     * it happens at most once per launch, and it is skipped while offline. It
     * reads the release manifest and stops there — downloading and installing
     * are the user's, from Settings -> Updates.
     */
    void load().then(() => useUpdates.getState().check({ automatic: true }));
    // matchMedia listener for system theme
    const mq = window.matchMedia('(prefers-color-scheme: dark)');
    const h = () => {
      const st = useSettings.getState().settings;
      if (st.theme === 'system') applyTheme(st);
    };
    mq.addEventListener('change', h);
    return () => mq.removeEventListener('change', h);
  }, [load, refresh]);
  useEffect(() => {
    // Only macOS draws its window buttons over the page.
    if (!isTauri() || !isMac()) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void import('@tauri-apps/api/window')
      .then(async ({ getCurrentWindow }) => {
        const nativeWindow = getCurrentWindow();
        const updateInset = async () => {
          const fullscreen = await nativeWindow.isFullscreen();
          if (!disposed)
            document.documentElement.style.setProperty('--titlebar-h', fullscreen ? '0px' : '30px');
        };
        await updateInset();
        const off = await nativeWindow.onResized(() => {
          void updateInset().catch(() => {});
        });
        if (disposed) off();
        else unlisten = off;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      unlisten?.();
      document.documentElement.style.removeProperty('--titlebar-h');
    };
  }, []);
  return (
    <>
      <Tooltip.Provider>{children}</Tooltip.Provider>
      <Toaster
        position="bottom-right"
        toastOptions={{
          style: {
            background: 'var(--bg-elevated)',
            color: 'var(--fg)',
            border: '1px solid var(--border)',
            fontFamily: 'var(--font-ui)',
          },
        }}
      />
    </>
  );
}
