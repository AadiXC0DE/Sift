import { useAi } from '../features/ai/aiStore';
import { useEffect } from 'react';
import { undoLast } from '../features/actions/dispatch';
import { copyNewestCode } from '../features/at-hand/store';
import { changeScale } from '../lib/scale';
import { stepPlace } from '../features/tabs/tabsStore';
import { showsForYou } from '../features/prepared/state';
import { engine } from '../keymap/engine';
import { activeKeyScopes } from '../keymap/scopes';
import { useAccounts } from '../stores/accountsStore';
import { useUi } from '../stores/uiStore';
import { useView } from '../stores/viewStore';
import { handleEscape, hasBlockingSurface } from '../ui/overlayStack';
import { api } from './ipc/commands';

/** Focus the search field; the field itself lives in the list toolbar. */
export function focusSearch(): void {
  document.dispatchEvent(new CustomEvent('sift:focus-search'));
}

/** Every global action, by the name used in the keymap and the palette. */
export function runGlobalAction(action: string): void {
  const view = useView.getState();
  const ui = useUi.getState();
  const account = /^account(\d)$/.exec(action);
  if (account) {
    const target = useAccounts.getState().accounts[Number(account[1]) - 1];
    if (target) view.setScope(target.id);
    return;
  }
  switch (action) {
    case 'goInbox':
      return view.setView({ kind: 'inbox' });
    case 'nextTab':
      return stepPlace(1);
    case 'prevTab':
      return stepPlace(-1);
    case 'goStarred':
      return view.setView({ kind: 'starred' });
    case 'goSnoozed':
      return view.setView({ kind: 'snoozed' });
    case 'goSent':
      return view.setView({ kind: 'sent' });
    case 'goDrafts':
      return view.setView({ kind: 'drafts' });
    case 'goArchive':
      return view.setView({ kind: 'archive' });
    case 'goAllMail':
      return view.setView({ kind: 'all_mail' });
    case 'accountAll':
      return view.setScope('all');
    case 'search':
      return focusSearch();
    case 'compose':
      return ui.setCompose({ mode: 'new' });
    case 'ask':
      // Asking happens in the search field.
      return useAi.getState().status?.provider ? focusSearch() : ui.openSettings('AI');
    case 'catchUp':
      return ui.setUtility(showsForYou() ? 'for_you' : 'catch_up');
    case 'goCalendar':
      return ui.setUtility('calendar');
    case 'goFiles':
      return ui.setUtility('files');
    case 'cleanUp':
      return ui.setUtility('clean_up');
    case 'palette':
      return ui.setPalette(true);
    case 'settings':
      return ui.openSettings();
    case 'help':
      return ui.setHelp(true);
    case 'toggleSidebar':
      return ui.toggleSidebar();
    case 'larger':
      return changeScale(1);
    case 'smaller':
      return changeScale(-1);
    case 'cyclePane':
      return view.cyclePane();
    case 'syncNow':
      return void api.sync_now().catch(() => {});
    case 'undo':
      return void undoLast();
    case 'copyCode':
      return void copyNewestCode();
  }
}

/** The app's one keydown owner. Features receive action names, never keys. */
export function useGlobalShortcuts(): void {
  useEffect(() => {
    engine.onAction = runGlobalAction;

    const onKey = (e: KeyboardEvent) => {
      // An open menu, popover or dialog owns the keyboard.
      if (hasBlockingSurface()) return;
      const { openThread, paneLayout, setOpenThread } = useView.getState();
      const scopes = activeKeyScopes({ threadOpen: openThread != null });
      if (engine.handle(e, scopes)) return;
      // Escape backs out of a full-width conversation.
      const t = e.target as HTMLElement | null;
      const typing = !!t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.isContentEditable);
      if (e.key === 'Escape' && !typing && paneLayout === 'off' && openThread) {
        e.preventDefault();
        setOpenThread(null);
      }
    };
    // Escape closes exactly the topmost surface, before the WebView sees it.
    const onEscape = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      const result = handleEscape();
      if (result === 'none') return;
      e.preventDefault();
      if (result === 'handled') e.stopPropagation();
    };
    window.addEventListener('keydown', onEscape, true);
    window.addEventListener('keydown', onKey, true);
    return () => {
      window.removeEventListener('keydown', onEscape, true);
      window.removeEventListener('keydown', onKey, true);
    };
  }, []);
}
