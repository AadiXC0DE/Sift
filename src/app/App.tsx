import React, { Suspense, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Sidebar } from '../features/sidebar/Sidebar';
import { ThreadList } from '../features/thread-list/ThreadList';
import { ThreadView } from '../features/thread-view/ThreadView';
import { Onboarding } from '../features/onboarding/Onboarding';
import { onIdle } from '../lib/idle';
import { useView } from '../stores/viewStore';
import { useAccounts } from '../stores/accountsStore';
import { api } from './ipc/commands';
import { on } from './ipc/events';
import { useSync } from '../stores/syncStore';
import { useSettings } from '../stores/settingsStore';
import { useOutbox } from '../stores/outboxStore';
import { ConnectivityStrip } from '../features/sync/ConnectivityStrip';
import { SendLaterView } from '../features/send-later/SendLaterView';
import { useScheduled } from '../features/send-later/scheduledStore';
import { RemindersView } from '../features/reminders/RemindersView';
import { useReminders } from '../features/reminders/remindersStore';
import { useNotificationBridge } from '../features/notifications/bridge';
import type { ConnectivityState, SyncStatus } from './ipc/types';
import type { ComposeRequest } from '../features/compose/replyContext';
import { engine } from '../keymap/engine';
import { activeKeyScopes } from '../keymap/scopes';
import { undoLast } from '../features/actions/dispatch';
import { Kbd } from '../ui/Kbd';
import { Button } from '../ui/Button';
import { handleEscape, hasBlockingSurface, pushSurface } from '../ui/overlayStack';
import {
  DEFAULT_PANE_SIZES,
  DIVIDER_SIZE,
  LIST_MAX_W,
  LIST_MIN_H,
  LIST_MIN_W,
  READER_MIN_H,
  READER_MIN_W,
  clampListHeight,
  clampListWidth,
  panesFitSideBySide,
  panesFitStacked,
  readPaneSizes,
  writePaneSizes,
} from './paneSize';
import type { PaneLayout } from '../stores/viewStore';

// Overlays and optional utilities stay out of the startup bundle: TipTap, the
// command palette and the settings panes must not be parsed or downloaded
// before the inbox and reader have painted. `manualChunks` plus a dynamic
// import keeps each in its own lazily requested chunk.
const Palette = React.lazy(() => import('../features/palette/Palette').then((m) => ({ default: m.Palette })));
const ComposerSheet = React.lazy(() =>
  import('../features/compose/ComposerSheet').then((m) => ({ default: m.ComposerSheet })),
);
const SettingsDialog = React.lazy(() =>
  import('../features/settings/SettingsDialog').then((m) => ({ default: m.SettingsDialog })),
);
const ShortcutHelp = React.lazy(() =>
  import('../features/palette/ShortcutHelp').then((m) => ({ default: m.ShortcutHelp })),
);

export function App() {
  const paneLayout = useView((s) => s.paneLayout);
  const cyclePane = useView((s) => s.cyclePane);
  const openThread = useView((s) => s.openThread);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [helpOpen, setHelpOpen] = useState(false);
  const [addAccountOpen, setAddAccountOpen] = useState(false);
  const [composeOpen, setComposeOpen] = useState<ComposeRequest | null>(null);
  /**
   * The two Phase 8 panels that are not mailboxes (P8.1/P8.2). They are App
   * state rather than `View` variants because neither is a provider view: Send
   * Later reads the outbox and Reminders reads a local table, so neither
   * belongs in the mailbox query or in the backend's view enum.
   */
  const [utility, setUtility] = useState<'send_later' | 'reminders' | null>(null);
  const [sidebarHidden, setSidebarHidden] = useState(false);
  // Lazy overlays mount on first open and stay mounted so their close
  // transitions still run; they are never parsed before the user asks.
  const [settingsMounted, setSettingsMounted] = useState(false);
  const [helpMounted, setHelpMounted] = useState(false);
  const prefetchedComposer = useRef(false);
  const accountsReady = useAccounts((s) => s.accounts.length > 0);
  const accounts = useAccounts((s) => s.accounts);
  const included = useAccounts((s) => s.included);
  const scope = useView((s) => s.accountScope);
  const view = useView((s) => s.view);
  /**
   * The accounts the Send Later and Reminders panels cover: the current account
   * scope, minus any account the user excluded from the unified view (P8.1/P8.2).
   */
  const scopedIds = useMemo(
    () => (scope === 'all' ? accounts.filter((a) => included[a.id] !== false).map((a) => a.id) : [scope]),
    [scope, accounts, included],
  );
  const refreshScheduled = useScheduled((s) => s.refresh);
  const refreshReminders = useReminders((s) => s.refresh);
  useEffect(() => {
    void refreshScheduled(scopedIds);
  }, [scopedIds, refreshScheduled]);
  useEffect(() => {
    void refreshReminders(scopedIds);
  }, [scopedIds, refreshReminders]);
  // A mailbox view and a Phase 8 panel are alternatives: picking a mailbox
  // leaves the panel, so the list is never ambiguous about what it shows.
  const mailboxKey = `${view.kind}:${scope}`;
  useEffect(() => {
    setUtility(null);
  }, [mailboxKey]);

  const refreshAccounts = useAccounts((s) => s.refresh);
  const setOpenThread = useView((s) => s.setOpenThread);
  // Any overlay covers the reader: its mark-read timer must not fire behind it.
  const modalOpen = paletteOpen || composeOpen != null || settingsOpen || helpOpen || addAccountOpen;

  useEffect(() => {
    if (settingsOpen) setSettingsMounted(true);
  }, [settingsOpen]);
  useEffect(() => {
    if (helpOpen) setHelpMounted(true);
  }, [helpOpen]);

  /**
   * The app-owned surfaces join the same ordered stack as the Base UI ones
   * (P9.5), so Escape closes the surface the user actually sees on top. Each
   * registration happens when its flag flips, which is also the order the
   * surfaces were opened in. The composer additionally registers itself as a
   * self-dismissing surface once its chunk has mounted, so the stack entry
   * below it only covers the moment before that.
   */
  useEffect(() => {
    if (!paletteOpen) return;
    return pushSurface({ kind: 'managed', close: () => setPaletteOpen(false) });
  }, [paletteOpen]);
  useEffect(() => {
    if (composeOpen == null) return;
    return pushSurface({ kind: 'managed', close: () => setComposeOpen(null) });
  }, [composeOpen]);
  useEffect(() => {
    if (!settingsOpen) return;
    return pushSurface({ kind: 'managed', close: () => setSettingsOpen(false) });
  }, [settingsOpen]);
  useEffect(() => {
    if (!helpOpen) return;
    return pushSurface({ kind: 'managed', close: () => setHelpOpen(false) });
  }, [helpOpen]);
  useEffect(() => {
    if (!addAccountOpen) return;
    return pushSurface({ kind: 'managed', close: () => setAddAccountOpen(false) });
  }, [addAccountOpen]);

  // Warm the composer once the inbox has something to show and the engine is
  // idle, so `c` is instant without paying TipTap's parse cost at launch.
  // First-run onboarding owns the screen instead; it prefetches when the
  // account list arrives.
  useEffect(() => {
    if (!accountsReady || prefetchedComposer.current) return;
    prefetchedComposer.current = true;
    return onIdle(() => {
      void import('../features/compose/ComposerSheet');
    });
  }, [accountsReady]);

  // Engine owns sequences (g i …), go-tos and global undo; single-key
  // shortcuts live with their feature handlers to avoid double dispatch.
  useEffect(() => {
    engine.onAction = (action) => {
      const v = useView.getState();
      if (action === 'goInbox') v.setView({ kind: 'inbox' });
      else if (action === 'goStarred') v.setView({ kind: 'starred' });
      else if (action === 'goSnoozed') v.setView({ kind: 'snoozed' });
      else if (action === 'goSent') v.setView({ kind: 'sent' });
      else if (action === 'goDrafts') v.setView({ kind: 'drafts' });
      else if (action === 'goArchive') v.setView({ kind: 'archive' });
      else if (action === 'goAllMail') v.setView({ kind: 'all_mail' });
      else if (action === 'undo') void undoLast();
    };
  }, []);

  useEffect(() => {
    const unsubs: (() => void)[] = [];
    on<{ account_id: string }>('auth:expired', () => {})
      .then((u) => unsubs.push(u))
      .catch(() => {});
    on('store:threads', () => {})
      .then((u) => unsubs.push(u))
      .catch(() => {});
    // Screenshot-pipeline driver (demo builds only emit demo:goto).
    on<{ scene: string }>('demo:goto', (p) => {
      const scene = (p as unknown as { scene: string }).scene;
      if (scene === 'setup' || scene.startsWith('setup')) {
        const step =
          scene === 'setup-email'
            ? 'email'
            : scene === 'setup-app-password'
              ? 'app-password'
              : scene === 'setup-connecting'
                ? 'connecting'
                : 'welcome';
        import('../stores/setupStore').then(({ useSetup }) =>
          useSetup.setState({
            step: step as 'welcome' | 'email' | 'app-password' | 'connecting',
            email: 'you@gmail.com',
            demoForce: true,
          }),
        );
        return;
      }
      const view = useView.getState();
      if (scene === 'palette') setPaletteOpen(true);
      else if (scene === 'compose') setComposeOpen({ mode: 'new' });
      else if (scene === 'settings') setSettingsOpen(true);
      else if (scene === 'search') view.setView({ kind: 'search', q: 'invoice' });
      else {
        view.setScope('all');
        view.setView({ kind: 'inbox' });
      }
    })
      .then((u) => unsubs.push(u))
      .catch(() => {});
    // Dock badge (P8.4): the Rust runtime computes it once at startup and after
    // each relevant commit, from the same unread-Inbox-thread query that feeds
    // the UI, and announces it as `badge:update`. The frontend only applies the
    // number it is told — recomputing it here from label events was the second
    // source of truth that made the count disagree with the mailbox, and the
    // notification bridge owns the subscription.
    // global keys not in inputs
    const h = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null;
      const typing = !!t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.isContentEditable);
      // A menu, popover or dialog owns the keyboard while it is open: no list
      // shortcut, back-out or compose key may fire from underneath it (P9.5).
      // IME composition is rejected by the engine itself.
      if (hasBlockingSurface() || typing) return;
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setPaletteOpen((v) => !v);
        return;
      }
      // Modal scopes win: while an overlay is open the list/thread scopes are
      // not active, so a keystroke cannot trigger a hidden mail action.
      const scopes = activeKeyScopes({
        paletteOpen,
        modalOpen: composeOpen != null || settingsOpen || helpOpen || addAccountOpen,
        threadOpen: useView.getState().openThread != null,
      });
      // Sequences + scoped bindings first (engine ignores text inputs itself).
      if (engine.handle(e, scopes)) return;
      // Back out of a full-width thread to the list.
      if (
        (e.key === 'Escape' || e.key === 'u') &&
        !paletteOpen &&
        !composeOpen &&
        !settingsOpen &&
        !helpOpen &&
        useView.getState().paneLayout === 'off' &&
        useView.getState().openThread != null
      ) {
        e.preventDefault();
        setOpenThread(null);
        return;
      }
      if (e.key === '?') setHelpOpen(true);
      if ((e.metaKey || e.ctrlKey) && e.key === ',') {
        e.preventDefault();
        setSettingsOpen(true);
      }
      if ((e.metaKey || e.ctrlKey) && e.key === '\\') setSidebarHidden((v) => !v);
      if (e.key === '`') cyclePane();
      if (e.key === 'c' && !e.metaKey && !e.ctrlKey) setComposeOpen({ mode: 'new' });
    };
    // Overlay Escape must beat WKWebView/macOS (which otherwise miniaturizes).
    // The stack decides *which* surface is topmost; exactly one survives each
    // Escape, and a surface that dismisses itself (Base UI dialog/popover/menu,
    // the composer's own Escape layers) gets the key instead of its parent.
    const onEsc = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      const action = handleEscape();
      if (action === 'none') return;
      e.preventDefault();
      if (action === 'pass') return;
      e.stopPropagation();
    };
    window.addEventListener('keydown', onEsc, true);
    // Capture so the list/thread bindings beat in-page typeahead helpers, as
    // the feature-level listeners used to.
    window.addEventListener('keydown', h, true);
    // first paint mark
    requestAnimationFrame(() => {
      api.perf_mark('first-paint').catch(() => {});
      api.perf_mark('webview-loaded').catch(() => {});
    });
    // kitchen sink route
    return () => {
      window.removeEventListener('keydown', onEsc, true);
      window.removeEventListener('keydown', h, true);
      unsubs.forEach((u) => u());
    };
  }, [cyclePane, paletteOpen, composeOpen, settingsOpen, helpOpen, addAccountOpen, setOpenThread]);

  useEffect(() => {
    refreshAccounts();
  }, [refreshAccounts]);

  /**
   * Startup outbox depth per account (P6.6). The event stream only reports
   * transitions, so without this a queue that was already stuck before launch
   * stays invisible until it changes again.
   */
  useEffect(() => {
    const ids = accounts.filter((a) => included[a.id] !== false).map((a) => a.id);
    if (!ids.length) return;
    let cancelled = false;
    void Promise.all(
      ids.map((id) =>
        api
          .outbox_list({ accountIds: [id], limit: 1 })
          .then((page) => ({ id, counts: page.counts }))
          .catch(() => null),
      ),
    ).then((rows) => {
      if (cancelled) return;
      for (const row of rows) {
        if (!row) continue;
        useSync.getState().setOutbox(row.id, {
          pending: row.counts.pending,
          inflight: row.counts.inflight,
          failed: row.counts.failed,
          uncertain: row.counts.uncertain,
          summary: [],
        });
      }
    });
    return () => {
      cancelled = true;
    };
  }, [accounts, included]);

  // Gmail-like freshness: a poll interval alone leaves up to a full period
  // of staleness on screen every time the user comes back. Refetch when the
  // window regains focus instead, debounced so background chatter never
  // stampedes the provider.
  useEffect(() => {
    let lastFocusSync = 0;
    const onFocusSync = () => {
      if (document.visibilityState === 'hidden') return;
      const now = Date.now();
      if (now - lastFocusSync < 15_000) return;
      lastFocusSync = now;
      void api.sync_now().catch(() => {});
    };
    window.addEventListener('focus', onFocusSync);
    document.addEventListener('visibilitychange', onFocusSync);
    return () => {
      window.removeEventListener('focus', onFocusSync);
      document.removeEventListener('visibilitychange', onFocusSync);
    };
  }, []);
  // Sync progress, outbox depth, and connectivity feed the first-run UI and
  // the sidebar status. Without this the mailbox looked empty during the
  // initial download with no feedback.
  useEffect(() => {
    const unsubs: (() => void)[] = [];
    on<SyncStatus>('sync:state', (s) => {
      useSync.getState().setStatus(s);
      if (s.phase === 'done' || s.phase === 'error') void useAccounts.getState().refresh();
    })
      .then((u) => unsubs.push(u))
      .catch(() => {});
    on<{
      account_id: string;
      pending: number;
      inflight?: number;
      failed?: number;
      uncertain?: number;
      summary?: { label: string; count: number }[];
    }>('outbox:state', (p) => {
      const summary = p.summary ?? [];
      useSync.getState().setOutbox(p.account_id, {
        pending: p.pending,
        inflight: p.inflight ?? 0,
        failed: p.failed ?? 0,
        uncertain: p.uncertain ?? 0,
        summary,
      });
      // The panel is a live view of the queue, not a snapshot: a claim, a
      // failure or a completion must be visible without reopening it (P6.6).
      const ids = useAccounts
        .getState()
        .accounts.filter((a) => useAccounts.getState().included[a.id] !== false)
        .map((a) => a.id);
      if (useOutbox.getState().open) void useOutbox.getState().refresh(ids);
      // A scheduled send is an outbox row, so the Send Later list and the
      // sidebar count change with exactly the same event (P8.1).
      void useScheduled.getState().refresh(ids);
    })
      .then((u) => unsubs.push(u))
      .catch(() => {});
    // Reminders change on sync as well as on the user's own edits (P8.2): the
    // thread store event is the one that fires when a conversation or its
    // reminder state moved.
    on('store:threads', () => {
      void useReminders.getState().refresh(
        useAccounts
          .getState()
          .accounts.filter((a) => useAccounts.getState().included[a.id] !== false)
          .map((a) => a.id),
      );
    })
      .then((u) => unsubs.push(u))
      .catch(() => {});
    // Per-account connectivity (P4.6). The startup snapshot is authoritative:
    // the backend's evidence outlives the window, and `navigator.onLine` only
    // says the host has a network, not that Gmail is reachable.
    on<ConnectivityState>('connectivity:state', (s) => {
      useSync.getState().setConnectivity(s);
    })
      .then((u) => unsubs.push(u))
      .catch(() => {});
    api
      .connectivity_state()
      .then((list) => useSync.getState().setConnectivityAll(list))
      .catch(() => {});
    // One hint per transition, plus the value at startup. Recovery itself is
    // the backend's: a successful provider operation clears that account only,
    // so nothing here retries on a timer.
    const networkHint = () => {
      void api.app_network_hint(navigator.onLine).catch(() => {});
    };
    networkHint();
    window.addEventListener('online', networkHint);
    window.addEventListener('offline', networkHint);
    return () => {
      unsubs.forEach((u) => u());
      window.removeEventListener('online', networkHint);
      window.removeEventListener('offline', networkHint);
    };
  }, []);

  /**
   * Pane geometry (P9.5). The columns row is measured rather than the window,
   * so the sidebar (and its hidden state) is already accounted for. Until the
   * first measurement the user's stored layout is trusted — forcing pane-off on
   * a zero-width first paint would flash the wrong layout on every launch.
   */
  const rowRef = useRef<HTMLDivElement>(null);
  const [box, setBox] = useState({ w: 0, h: 0 });
  const [paneSizes, setPaneSizes] = useState(readPaneSizes);
  const paneSizesRef = useRef(paneSizes);
  paneSizesRef.current = paneSizes;
  const [dragAxis, setDragAxis] = useState<'x' | 'y' | null>(null);
  const dragOrigin = useRef({ pointer: 0, size: 0 });
  useEffect(() => {
    const el = rowRef.current;
    if (!el) return;
    const observer = new ResizeObserver((entries) => {
      const rect = entries[0]?.contentRect;
      if (rect) setBox({ w: Math.round(rect.width), h: Math.round(rect.height) });
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  const measured = box.w > 0 && box.h > 0;
  const fits = !measured || (paneLayout === 'bottom' ? panesFitStacked(box.h) : panesFitSideBySide(box.w));
  // Pane-off is a *fallback*, not a rewrite of the preference: the user's
  // choice returns as soon as the window is wide enough again.
  const layout: PaneLayout = paneLayout !== 'off' && !fits ? 'off' : paneLayout;
  const listWidth = clampListWidth(paneSizes.listWidth, box.w || LIST_MAX_W + READER_MIN_W);
  const listHeight = clampListHeight(paneSizes.listHeight, box.h || LIST_MIN_H + READER_MIN_H);

  useEffect(() => {
    if (!dragAxis) return;
    const move = (e: PointerEvent) => {
      const delta = (dragAxis === 'x' ? e.clientX : e.clientY) - dragOrigin.current.pointer;
      setPaneSizes((sizes) =>
        dragAxis === 'x'
          ? { ...sizes, listWidth: clampListWidth(dragOrigin.current.size + delta, box.w) }
          : { ...sizes, listHeight: clampListHeight(dragOrigin.current.size + delta, box.h) },
      );
    };
    const finish = () => {
      setDragAxis(null);
      writePaneSizes(paneSizesRef.current);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', finish, { once: true });
    window.addEventListener('pointercancel', finish, { once: true });
    return () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', finish);
      window.removeEventListener('pointercancel', finish);
    };
  }, [dragAxis, box.w, box.h]);

  const beginResize = (axis: 'x' | 'y') => (e: React.PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    dragOrigin.current = {
      pointer: axis === 'x' ? e.clientX : e.clientY,
      size: axis === 'x' ? paneSizes.listWidth : paneSizes.listHeight,
    };
    setDragAxis(axis);
  };

  const nudgeResize = (axis: 'x' | 'y', delta: number) => {
    setPaneSizes((sizes) => {
      const next =
        axis === 'x'
          ? { ...sizes, listWidth: clampListWidth(sizes.listWidth + delta, box.w) }
          : { ...sizes, listHeight: clampListHeight(sizes.listHeight + delta, box.h) };
      writePaneSizes(next);
      return next;
    });
  };

  const paneOffOpen = layout === 'off' && openThread != null;
  const bottom = layout === 'bottom';
  const utilityOpen = utility != null;
  // A utility panel occupies the list column; the reader is not shown beside
  // it, because neither panel is a conversation list (P8.1/P8.2).
  const showList = !paneOffOpen;
  const showThread = (layout !== 'off' || openThread != null) && !utilityOpen;

  /**
   * The OS notification click (P8.4). The payload is account-qualified, so the
   * scope is set to that account *before* the thread opens: opening a thread
   * whose account is not in scope would show it under the wrong account's
   * header, or drop it entirely.
   */
  useNotificationBridge({
    onOpenThread: (ref) => {
      setUtility(null);
      useView.getState().setScope(ref.accountId);
      useView.getState().setOpenThread({ accountId: ref.accountId, threadId: ref.threadId });
    },
    onBadge: (count) => {
      // The badge itself is Rust's number (P8.4); the only decision left here
      // is the user's own on/off preference, which must stay meaningful.
      const hidden = useSettings.getState().settings.dockBadge === 'off';
      void api.app_set_badge(hidden ? 0 : count).catch(() => {});
    },
  });

  if (window.location.hash === '#/kitchen-sink') {
    return <KitchenSink />;
  }

  return (
    <div
      className="sift-chrome"
      style={{
        display: 'flex',
        flexDirection: 'column',
        height: '100vh',
        background: 'var(--bg-app)',
        overflow: 'hidden',
        minWidth: 0,
      }}
    >
      <div style={{ display: 'flex', flex: 1, minHeight: 0, minWidth: 0, overflow: 'hidden' }}>
        {!sidebarHidden && (
          <Sidebar
            onSettings={() => setSettingsOpen(true)}
            utility={utility}
            onOpenUtility={(kind) => {
              setUtility((cur) => (cur === kind ? null : kind));
            }}
          />
        )}
        <div
          style={{
            display: 'flex',
            flexDirection: 'column',
            flex: 1,
            minWidth: 0,
            minHeight: 0,
            overflow: 'hidden',
          }}
        >
          <div
            ref={rowRef}
            style={{
              display: 'flex',
              flexDirection: bottom ? 'column' : 'row',
              flex: 1,
              minWidth: 0,
              minHeight: 0,
              overflow: 'hidden',
            }}
          >
            {showList && (
              <div
                data-tauri-drag-region
                style={{
                  width: bottom ? 'auto' : listWidth,
                  height: bottom ? listHeight : 'auto',
                  flex: bottom ? `0 0 ${listHeight}px` : `0 0 ${listWidth}px`,
                  minWidth: 0,
                  minHeight: 0,
                  paddingTop: 'var(--titlebar-h)',
                  maxWidth: bottom ? 'none' : LIST_MAX_W,
                  borderRight: bottom ? 'none' : '1px solid var(--border)',
                  borderBottom: bottom ? '1px solid var(--border)' : 'none',
                  display: 'flex',
                  flexDirection: 'column',
                  background: 'var(--bg-list)',
                  overflow: 'hidden',
                }}
              >
                <ConnectivityStrip
                  accountIds={scope === 'all' ? accounts.map((a) => a.id) : [scope]}
                  onReconnect={() => {
                    setSettingsMounted(true);
                    setSettingsOpen(true);
                  }}
                />
                {utility === 'send_later' ? (
                  <SendLaterView
                    accountIds={scopedIds}
                    onEditDraft={(draft) => {
                      setUtility(null);
                      setComposeOpen({ mode: draft.mode || 'new', draftId: draft.localId });
                    }}
                  />
                ) : utility === 'reminders' ? (
                  <RemindersView
                    accountIds={scopedIds}
                    onOpenThread={(ref) => {
                      setUtility(null);
                      useView.getState().setScope(ref.accountId);
                      setOpenThread({ accountId: ref.accountId, threadId: ref.threadId });
                    }}
                  />
                ) : (
                  <ThreadList
                    onCompose={() => setComposeOpen({ mode: 'new' })}
                    onOpenDraft={(draft) =>
                      setComposeOpen({ mode: draft.mode || 'new', draftId: draft.localId })
                    }
                  />
                )}
              </div>
            )}
            {showList && showThread && layout !== 'off' && (
              <div
                role="separator"
                tabIndex={0}
                aria-orientation={bottom ? 'horizontal' : 'vertical'}
                aria-label={bottom ? 'Resize message list' : 'Resize reading pane'}
                aria-valuemin={bottom ? LIST_MIN_H : LIST_MIN_W}
                aria-valuemax={
                  bottom
                    ? Math.max(LIST_MIN_H, box.h - READER_MIN_H)
                    : Math.max(LIST_MIN_W, box.w - READER_MIN_W)
                }
                aria-valuenow={bottom ? listHeight : listWidth}
                data-testid="pane-divider"
                onPointerDown={beginResize(bottom ? 'y' : 'x')}
                onDoubleClick={() => {
                  setPaneSizes({ ...DEFAULT_PANE_SIZES });
                  writePaneSizes(DEFAULT_PANE_SIZES);
                }}
                onKeyDown={(e) => {
                  // The handle is a real control: arrow keys resize it, so the
                  // layout is adjustable without a pointer (P9.5).
                  const axis = bottom ? 'y' : 'x';
                  const decrease = bottom ? 'ArrowUp' : 'ArrowLeft';
                  const increase = bottom ? 'ArrowDown' : 'ArrowRight';
                  if (e.key !== decrease && e.key !== increase) return;
                  e.preventDefault();
                  nudgeResize(axis, e.key === increase ? 16 : -16);
                }}
                className="sift-divider"
                style={{
                  flex: `0 0 ${DIVIDER_SIZE}px`,
                  cursor: bottom ? 'row-resize' : 'col-resize',
                  background: 'transparent',
                  touchAction: 'none',
                  zIndex: 3,
                }}
              />
            )}
            {showThread && (
              <div
                data-tauri-drag-region
                style={{
                  flex: 1,
                  display: 'flex',
                  minWidth: 0,
                  minHeight: 0,
                  paddingTop: 'var(--titlebar-h)',
                  overflow: 'hidden',
                  background: 'var(--bg-pane)',
                }}
              >
                <ThreadView
                  obscured={modalOpen}
                  onReply={(mode, thread) => setComposeOpen({ mode, thread })}
                />
              </div>
            )}
          </div>
          <LearnKeys />
        </div>
      </div>
      <Onboarding force={addAccountOpen} onClose={() => setAddAccountOpen(false)} />
      {paletteOpen && (
        <Suspense fallback={null}>
          <Palette
            onClose={() => setPaletteOpen(false)}
            onCompose={() => setComposeOpen({ mode: 'new' })}
            onSettings={() => setSettingsOpen(true)}
          />
        </Suspense>
      )}
      {composeOpen && (
        <Suspense fallback={null}>
          <ComposerSheet
            mode={composeOpen.mode}
            thread={composeOpen.thread}
            draftId={composeOpen.draftId}
            onClose={() => setComposeOpen(null)}
          />
        </Suspense>
      )}
      {settingsMounted && (
        <Suspense fallback={null}>
          <SettingsDialog
            open={settingsOpen}
            onClose={() => setSettingsOpen(false)}
            onAddAccount={() => {
              setSettingsOpen(false);
              setAddAccountOpen(true);
            }}
          />
        </Suspense>
      )}
      {helpMounted && (
        <Suspense fallback={null}>
          <ShortcutHelp open={helpOpen} onClose={() => setHelpOpen(false)} />
        </Suspense>
      )}
      <SeqHint />
    </div>
  );
}

function SeqHint() {
  const [seq, setSeq] = useState<string | null>(null);
  useEffect(() => {
    import('../keymap/engine').then(({ engine }) => {
      engine.pendingHint = setSeq;
    });
  }, []);
  if (!seq) return null;
  return (
    <div
      style={{
        position: 'fixed',
        bottom: 12,
        left: 12,
        background: 'var(--n10)',
        color: 'var(--n0)',
        fontSize: 12,
        padding: '4px 8px',
        borderRadius: 6,
      }}
    >
      {seq} …
    </div>
  );
}

function LearnKeys() {
  const [dismissed, setDismissed] = useState(() => sessionStorage.getItem('sift-learn-dismissed') === '1');
  const dismiss = useCallback(() => {
    sessionStorage.setItem('sift-learn-dismissed', '1');
    setDismissed(true);
  }, []);
  if (dismissed) return null;
  return (
    <div
      style={{
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        gap: 8,
        height: 26,
        padding: '0 10px',
        fontSize: 11,
        color: 'var(--fg-3)',
        background: 'var(--bg-list)',
        borderTop: '1px solid var(--border)',
        flexShrink: 0,
      }}
    >
      <span style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
        <Kbd>j</Kbd>
        <Kbd>k</Kbd>
        move
      </span>
      <span style={{ opacity: 0.4 }}>·</span>
      <span style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
        <Kbd>e</Kbd>
        archive
      </span>
      <span style={{ opacity: 0.4 }}>·</span>
      <span style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
        <Kbd>r</Kbd>
        reply
      </span>
      <span style={{ opacity: 0.4 }}>·</span>
      <span style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
        <Kbd>c</Kbd>
        compose
      </span>
      <span style={{ opacity: 0.4 }}>·</span>
      <span style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
        <Kbd>⌘K</Kbd>
        anything
      </span>
      <button
        onClick={dismiss}
        style={{
          marginLeft: 8,
          background: 'none',
          border: 'none',
          color: 'var(--fg-3)',
          cursor: 'pointer',
          fontSize: 11,
          padding: 0,
        }}
      >
        Dismiss
      </button>
    </div>
  );
}

function KitchenSink() {
  const [theme, setTheme] = useState('light');
  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);
  return (
    <div style={{ padding: 32, display: 'flex', flexDirection: 'column', gap: 16 }}>
      <h1>Kitchen sink ({theme})</h1>
      <Button onClick={() => setTheme(theme === 'light' ? 'dark' : 'light')}>Toggle theme</Button>
      <div id="ks-buttons" style={{ display: 'flex', gap: 8 }}>
        <Button variant="primary">Primary</Button>
        <Button>Secondary</Button>
      </div>
    </div>
  );
}
