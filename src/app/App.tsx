import React, { Suspense, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { Onboarding } from '../features/onboarding/Onboarding';
import { RowMenuHost } from '../features/thread-list/RowMenuHost';
import { Sidebar } from '../features/sidebar/Sidebar';
import { ThreadList } from '../features/thread-list/ThreadList';
import { ThreadView } from '../features/thread-view/ThreadView';
import { useFollowAtHand } from '../features/at-hand/store';
import { useCalendar } from '../features/calendar/calendarStore';
import { useAi } from '../features/ai/aiStore';
import { ConnectivityStrip } from '../features/sync/ConnectivityStrip';
import { LabelPicker } from '../features/actions/lazyLabelPicker';
import { NothingFound, SearchLine, SearchPanel } from '../features/search/lazySearch';
import { useScheduled } from '../features/send-later/scheduledStore';
import { useFollowForYou } from '../features/for-you/store';
import { useFollowSends } from '../features/on-the-way/onTheWay';
import { useReminders } from '../features/reminders/remindersStore';
import { useNotificationBridge } from '../features/notifications/bridge';
import { onIdle } from '../lib/idle';
import { lazyNow } from '../lib/lazyNow';
import { KeepTyping } from '../lib/typeAhead';
import { useAccounts } from '../stores/accountsStore';
import { useSettings } from '../stores/settingsStore';
import { anyOverlayOpen, readsBeside, useUi } from '../stores/uiStore';
import { useView } from '../stores/viewStore';
import { ErrorBoundary } from '../ui/ErrorBoundary';
import { pushSurface } from '../ui/overlayStack';
import { api } from './ipc/commands';
import { PaneDivider } from './PaneDivider';
import { LIST_MAX_W } from './paneSize';
import { LearnKeys, SequenceHint } from './ShortcutHints';
import { useBackendEvents } from './useBackendEvents';
import { useGlobalShortcuts } from './useGlobalShortcuts';
import { usePaneGeometry } from './usePaneGeometry';

// Not needed for the first paint, so each stays out of the startup bundle.
const Palette = lazyNow(() => import('../features/palette/Palette').then((m) => m.Palette));
const CleanUpView = lazyNow(() => import('../features/cleanup/CleanUpView').then((m) => m.CleanUpView));
const ForYouView = lazyNow(() => import('../features/for-you/ForYouView').then((m) => m.ForYouView));
const HandOver = lazyNow(() => import('../features/for-you/HandOver').then((m) => m.HandOver));
const CatchUpView = lazyNow(() => import('../features/ai/CatchUpView').then((m) => m.CatchUpView));
const AgendaView = lazyNow(() => import('../features/calendar/AgendaView').then((m) => m.AgendaView));
const FilesView = lazyNow(() => import('../features/files/FilesView').then((m) => m.FilesView));
const SendLaterView = lazyNow(() =>
  import('../features/send-later/SendLaterView').then((m) => m.SendLaterView),
);
const RemindersView = lazyNow(() =>
  import('../features/reminders/RemindersView').then((m) => m.RemindersView),
);
const ComposerSheet = lazyNow(() => import('../features/compose/ComposerSheet').then((m) => m.ComposerSheet));
const SettingsDialog = React.lazy(() =>
  import('../features/settings/SettingsDialog').then((m) => ({ default: m.SettingsDialog })),
);
const ShortcutHelp = React.lazy(() =>
  import('../features/palette/ShortcutHelp').then((m) => ({ default: m.ShortcutHelp })),
);

export function App() {
  useBackendEvents();
  useGlobalShortcuts();
  usePrefetchedOverlays();

  const paneLayout = useView((s) => s.paneLayout);
  const openThread = useView((s) => s.openThread);
  const setOpenThread = useView((s) => s.setOpenThread);
  const scope = useView((s) => s.accountScope);
  const view = useView((s) => s.view);
  const accounts = useAccounts((s) => s.accounts);
  const included = useAccounts((s) => s.included);
  const utility = useUi((s) => s.utility);
  const sidebarHidden = useUi((s) => s.sidebarHidden);
  const overlayOpen = useUi(anyOverlayOpen);
  const { setUtility, toggleUtility, setCompose, openSettings } = useUi.getState();
  const panes = usePaneGeometry(paneLayout);

  // Send Later and Reminders cover the current scope, minus excluded accounts.
  const scopedIds = useMemo(
    () => (scope === 'all' ? accounts.filter((a) => included[a.id] !== false).map((a) => a.id) : [scope]),
    [scope, accounts, included],
  );
  useEffect(() => {
    void useScheduled.getState().refresh(scopedIds);
    void useReminders.getState().refresh(scopedIds);
  }, [scopedIds]);
  useFollowSends(scopedIds);
  useFollowForYou(scopedIds);
  useFollowAtHand(scopedIds);
  // Choosing any mailbox leaves the panel, including the one already behind it.
  useEffect(() => {
    setUtility(null);
  }, [view, scope, setUtility]);

  const openInScope = (ref: { accountId: string; threadId: string }) => {
    setUtility(null);
    useView.getState().setScope(ref.accountId);
    setOpenThread({ accountId: ref.accountId, threadId: ref.threadId });
  };
  useNotificationBridge({
    onOpenThread: openInScope,
    // Rust owns the count; the only decision here is the user's on/off choice.
    onBadge: (count) => {
      const hidden = useSettings.getState().settings.dockBadge === 'off';
      void api.app_set_badge(hidden ? 0 : count).catch(() => {});
    },
  });

  const stacked = panes.layout === 'bottom';
  const showList = panes.layout !== 'off' || openThread == null;
  const showThread = (!utility || readsBeside(utility)) && (panes.layout !== 'off' || openThread != null);

  return (
    <div className="sift-chrome sift-shell">
      <div className="sift-columns">
        {!sidebarHidden && (
          <Sidebar onSettings={() => openSettings()} utility={utility} onOpenUtility={toggleUtility} />
        )}
        <div className="sift-main">
          <div ref={panes.rowRef} className="sift-panes" data-stacked={stacked || undefined}>
            {showList && (
              <div
                data-tauri-drag-region
                className="sift-list-column"
                style={
                  panes.layout === 'off' || !showThread
                    ? { flex: 1 }
                    : stacked
                      ? { flex: `0 0 ${panes.listHeight}px` }
                      : { flex: `0 0 ${panes.listWidth}px`, maxWidth: LIST_MAX_W }
                }
              >
                <ConnectivityStrip accountIds={scopedIds} onReconnect={() => openSettings('Accounts')} />
                <Suspense fallback={null}>
                  {utility === 'send_later' ? (
                    <SendLaterView
                      accountIds={scopedIds}
                      onEditDraft={(draft) => {
                        setUtility(null);
                        setCompose({ mode: draft.mode || 'new', draftId: draft.localId });
                      }}
                    />
                  ) : utility === 'for_you' ? (
                    <ForYouView accountIds={scopedIds} onClose={() => setUtility(null)} />
                  ) : utility === 'catch_up' ? (
                    <CatchUpView accountIds={scopedIds} onClose={() => setUtility(null)} />
                  ) : utility === 'calendar' ? (
                    <AgendaView accountIds={scopedIds} onClose={() => setUtility(null)} />
                  ) : utility === 'files' ? (
                    <FilesView accountIds={scopedIds} onClose={() => setUtility(null)} />
                  ) : utility === 'clean_up' ? (
                    <CleanUpView accountIds={scopedIds} onClose={() => setUtility(null)} />
                  ) : utility === 'reminders' ? (
                    <RemindersView accountIds={scopedIds} onOpenThread={openInScope} />
                  ) : (
                    <ThreadList
                      onOpenDraft={(draft) =>
                        setCompose({ mode: draft.mode || 'new', draftId: draft.localId })
                      }
                    />
                  )}
                </Suspense>
              </div>
            )}
            {showList && showThread && panes.layout !== 'off' && <PaneDivider panes={panes} />}
            {showThread && (
              <div data-tauri-drag-region className="sift-reader-column">
                <ErrorBoundary
                  what="This conversation"
                  key={openThread?.threadId}
                  onClose={() => useView.getState().closeReader()}
                >
                  <ThreadView
                    obscured={overlayOpen}
                    onReply={(mode, thread, start) => setCompose({ mode, thread, ...start })}
                  />
                </ErrorBoundary>
              </div>
            )}
          </div>
          <LearnKeys />
        </div>
      </div>
      <RowMenuHost />
      <Overlays />
      <SequenceHint />
    </div>
  );
}

/**
 * Load the palette and the composer once the inbox exists and the engine is
 * idle. Both are typed into the moment they are asked for, so keystrokes must
 * not be lost to a chunk that is still loading.
 */
function usePrefetchedOverlays(): void {
  const ready = useAccounts((s) => s.accounts.length > 0);
  const done = useRef(false);
  useEffect(() => {
    if (!ready || done.current) return;
    done.current = true;
    return onIdle(() => {
      Palette.preload();
      ComposerSheet.preload();
      LabelPicker.preload();
      for (const Part of [SearchPanel, SearchLine, NothingFound]) Part.preload();
      for (const View of [
        ForYouView,
        AgendaView,
        FilesView,
        CatchUpView,
        CleanUpView,
        SendLaterView,
        RemindersView,
      ])
        View.preload();
      void useAi.getState().load();
      void useCalendar.getState().load();
    });
  }, [ready]);
}

/** Register an open surface so Escape always closes the topmost one. */
function useSurface(open: boolean, close: () => void): void {
  const latest = useRef(close);
  latest.current = close;
  // Before the effects of what is inside, which puts its own surface on top.
  useLayoutEffect(() => {
    if (!open) return;
    return pushSurface({ kind: 'managed', close: () => latest.current() });
  }, [open]);
}

/** Mount on first open, then stay mounted so close transitions can run. */
function useMountedOnce(open: boolean): boolean {
  const [mounted, setMounted] = useState(open);
  useEffect(() => {
    if (open) setMounted(true);
  }, [open]);
  return mounted || open;
}

/** Once an AI is connected, and never over the settings it was connected in. */
function AskWhatItMayDo() {
  const status = useAi((s) => s.status);
  const asked = useUi((s) => s.handOver);
  const settings = useUi((s) => s.settings);
  const hasMail = useAccounts((s) => s.accounts.length > 0);
  if (!hasMail || !status?.provider || settings || !(asked || status.needsSetup)) return null;
  return (
    <Suspense fallback={null}>
      <HandOver key={status.provider} status={status} />
    </Suspense>
  );
}

function Overlays() {
  const { palette, settings, help, addAccount, compose, composeId, composeSmall } = useUi();
  const ui = useUi.getState();
  useSurface(palette, () => ui.setPalette(false));
  useSurface(compose != null && !composeSmall, () => ui.setCompose(null));
  useSurface(settings, ui.closeSettings);
  useSurface(help, () => ui.setHelp(false));
  useSurface(addAccount, () => ui.setAddAccount(false));
  const settingsMounted = useMountedOnce(settings);
  const helpMounted = useMountedOnce(help);

  return (
    <>
      <Onboarding force={addAccount} onClose={() => ui.setAddAccount(false)} />
      <AskWhatItMayDo />
      <Suspense fallback={<KeepTyping />}>
        {palette && (
          <ErrorBoundary what="The command palette" onClose={() => ui.setPalette(false)}>
            <Palette onClose={() => ui.setPalette(false)} />
          </ErrorBoundary>
        )}
      </Suspense>
      <Suspense fallback={null}>
        {compose && (
          <ErrorBoundary what="This message" onClose={() => ui.setCompose(null)}>
            <ComposerSheet
              key={composeId}
              mode={compose.mode}
              thread={compose.thread}
              draftId={compose.draftId}
              prefill={compose.prefill}
              write={compose.write}
              suggested={compose.suggested}
              chosen={compose.chosen}
              offer={compose.offer}
              schedule={compose.schedule}
              onClose={() => ui.setCompose(null)}
            />
          </ErrorBoundary>
        )}
      </Suspense>
      <Suspense fallback={null}>
        {settingsMounted && (
          <ErrorBoundary what="Settings">
            <SettingsDialog
              open={settings}
              onClose={ui.closeSettings}
              onAddAccount={() => {
                ui.closeSettings();
                ui.setAddAccount(true);
              }}
            />
          </ErrorBoundary>
        )}
      </Suspense>
      <Suspense fallback={null}>
        {helpMounted && <ShortcutHelp open={help} onClose={() => ui.setHelp(false)} />}
      </Suspense>
    </>
  );
}
