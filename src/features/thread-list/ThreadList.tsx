import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useVirtualizer } from '@tanstack/react-virtual';
import { useThreadsWindow, type ThreadsWindowResult } from './useThreadsWindow';
import { RowActions, ThreadRowView, rowDomId, rowSurface, type RowAction } from './ThreadRow';
import { rowHeightForDensity, densityScrollTop } from './rowHeight';
import { MAX_WINDOW, rowKey } from './threadWindow';
import { HEADING_HEIGHT, dateHeadings, headingsUpTo, isGrouped } from './dateGroups';
import {
  advanceFrom,
  resolveCommandTargets,
  runMailCommand,
  toggleMute,
  setListContext,
  type ListPickerKind,
  type TargetGroup,
} from './listCommands';
import { useView } from '../../stores/viewStore';
import { useSelection } from '../../stores/selectionStore';
import { useAccounts } from '../../stores/accountsStore';
import { useLabels } from '../../stores/labelsStore';
import { useSettings } from '../../stores/settingsStore';
import { viewTitle } from '../../app/routes';
import { Spinner } from '../../ui/Spinner';
import { EmptyState } from '../../ui/EmptyState';
import { Skeleton } from '../../ui/Skeleton';
import { SyncPanel, SyncInlineBar, useSyncProgress } from '../sync/SyncPanel';
import { useScopedConnectivity } from '../sync/ConnectivityStrip';
import { relativeTime } from '../../lib/dates';
import { NothingFound, SearchLine } from '../search/lazySearch';
import { SearchInput } from '../search/SearchInput';
import { useAiConnected } from '../ai/aiStore';
import { OnTheWayRows } from '../on-the-way/OnTheWayRows';
import { isOnTheWay } from '../on-the-way/onTheWay';
import { Answer } from '../search/Answer';
import { isQuestion } from '../search/answerStore';
import { startServerSearch, useSearch, type SearchOrigin } from '../../stores/searchStore';
import { dispatchAction } from '../actions/dispatch';
import { SnoozeMenu } from '../snooze/SnoozeMenu';
import { unsnoozeTargets } from '../snooze/snoozeActions';
import { api } from '../../app/ipc/commands';
import { Popover } from '../../ui/Popover';
import { hasBlockingSurface } from '../../ui/overlayStack';
import { LabelPicker } from '../actions/lazyLabelPicker';
import { asQuery, current as currentPlace, places, showPlace, useTabs } from '../tabs/tabsStore';
import { SplitTabs } from './SplitTabs';
import { markDone } from '../prepared/done';
import { EmptyTrashButton } from './EmptyTrashButton';
import type { Label, ThreadRow } from '../../app/ipc/types';
import { RowCode } from '../at-hand/RowCode';
import { useAtHand, useNow } from '../at-hand/store';
import { useKeymap } from '../../keymap/engine';
import { Paperclip } from 'lucide-react';
import { Horizon } from '../../ui/Horizon';
import { toast } from 'sonner';
import type { Draft } from '../../app/ipc/types';

/**
 * The Drafts view is a different data source (`drafts_list`) and its own
 * surface (P5.2); it is lazy for the same reason the composer is — it must not
 * weigh down the eager inbox bundle.
 */
const DraftsList = React.lazy(() => import('../drafts/DraftsList').then((m) => ({ default: m.DraftsList })));

export function ThreadList({ onOpenDraft }: { onOpenDraft: (draft: Draft) => void }) {
  const view = useView((s) => s.view);
  const scope = useView((s) => s.accountScope);
  const setOpenThread = useView((s) => s.setOpenThread);
  const [unreadOnly, setUnreadOnly] = useState(false);
  const [hasAtt, setHasAtt] = useState(false);
  const inbox = view.kind === 'inbox';
  const splitOn = useSettings((s) => s.settings.splitInbox);
  const ownTabs = useTabs((s) => s.tabs);
  const allPlaces = useMemo(() => places(splitOn, ownTabs), [splitOn, ownTabs]);
  const place = currentPlace(
    allPlaces,
    useTabs((s) => s.shown),
  );
  const divided = inbox && allPlaces.length > 1;
  const [pickerHost, setPickerHost] = useState<null | { kind: ListPickerKind; groups: TargetGroup[] }>(null);
  const [hostLabels, setHostLabels] = useState<Label[]>([]);
  const [labelName, setLabelName] = useState<string | null>(null);
  const [announce, setAnnounce] = useState<string | null>(null);

  // One visible search state (P7.2): a completed Gmail search replaces the
  // downloaded window instead of layering the two result sets. The window is
  // paused while the Gmail response owns the list.
  const search = useSearch();
  // The same goes for the conversations an answer was made from.
  const ownResults = view.kind === 'search' && search.scope !== 'local' && search.query.trim() === view.q;
  const answering = ownResults && search.scope === 'answer';
  // A question has an answer to wait for, not “no matches”.
  const asking = useAiConnected() && view.kind === 'search' && isQuestion(view.q);
  const [typing, setTyping] = useState(false);
  const [mark, setMark] = useState<((text: string) => React.ReactNode) | null>(null);
  // A plain function would be called by the setter.
  const onMark = useCallback((next: typeof mark) => setMark(() => next), []);
  const searching = typing || view.kind === 'search';

  const {
    rows: windowRows,
    nextCursor: windowCursor,
    initialLoading: windowLoading,
    loadingMore,
    error: windowError,
    refreshRevision,
    queryGeneration,
    loadMore,
    reload,
  }: ThreadsWindowResult = useThreadsWindow(view, {
    unreadOnly,
    hasAttachment: hasAtt,
    ...(inbox ? asQuery(place.id) : {}),
    paused: ownResults || view.kind === 'drafts',
  });

  const rows = ownResults ? search.results : windowRows;
  const nextCursor = ownResults ? undefined : windowCursor;
  const initialLoading = ownResults ? search.loading : windowLoading;
  const error = ownResults ? search.error : windowError;
  const retry = ownResults ? startServerSearch : reload;

  const focusedKey = useSelection((s) => s.focusedKey);
  const setFocus = useSelection((s) => s.setFocus);
  const selectedIds = useSelection((s) => s.selectedIds);
  const accounts = useAccounts((s) => s.accounts);
  const included = useAccounts((s) => s.included);
  const density = useSettings((s) => s.settings.density);
  const lines = useSettings((s) => s.settings.snippetLines);
  const rowH = rowHeightForDensity(density, lines);
  const codes = useAtHand((s) => s.codes);
  const codeOf = (r: ThreadRow) => codes.find((c) => c.accountId === r.accountId && c.threadId === r.id);
  const parentRef = useRef<HTMLDivElement>(null);
  // The listbox element itself (P9.5): it is the single tab stop, so activation
  // and programmatic focus both target it, never an individual row.
  const listRef = useRef<HTMLDivElement>(null);
  // The row at the top of what is in sight, and how far it is scrolled.
  const anchorRef = useRef<{ key: string; offset: number } | null>(null);
  // Which row shows its actions: the hovered one, or the keyboard-active one
  // when the pointer is elsewhere (P9.5 — "hover actions also appear on
  // keyboard focus"). Tracked here because the actions are rendered outside the
  // listbox, not inside the row.
  const [hoveredKey, setHoveredKey] = useState<string | null>(null);
  const searchPending = view.kind === 'search' && search.loading;

  const keys = useMemo(() => rows.map(rowKey), [rows]);
  // Days are headings inside the first row of each: the virtual list knows them
  // by that row's size, and nothing is worked out while scrolling.
  const grouped = useSettings((s) => s.settings.groupByDay) && isGrouped(view.kind);
  const day = new Date();
  // At midnight every heading is about another day.
  useNow(new Date(day.getFullYear(), day.getMonth(), day.getDate() + 1).getTime());
  const today = day.toDateString();
  const headings = useMemo(
    () => (grouped ? dateHeadings(rows, new Date(today)) : new Map<number, string>()),
    [rows, grouped, today],
  );
  const rowTop = (index: number) => index * rowH + headingsUpTo(headings, index) * HEADING_HEIGHT;
  const focusedIndex = useMemo(() => {
    const i = focusedKey ? keys.indexOf(focusedKey) : -1;
    return i < 0 ? 0 : i;
  }, [keys, focusedKey]);

  const colorOf = useCallback(
    (accountId: string) => accounts.find((a) => a.id === accountId)?.color ?? 'blue',
    [accounts],
  );
  const labelOf = useCallback(
    (accountId: string) => accounts.find((a) => a.id === accountId)?.email ?? undefined,
    [accounts],
  );
  const includedAccounts = accounts.filter((a) => included[a.id] !== false);
  // One account in view → the marker carries no information.
  const showStripe = scope === 'all' && includedAccounts.length > 1;
  const scopedIds = scope === 'all' ? accounts.map((a) => a.id) : [scope];
  const includedScope = scope === 'all' ? includedAccounts.map((a) => a.id) : [scope];
  // Row chips and the reader show label names, indexed per account (P3.6).
  // The index is fetched once per account and refreshed when labels change.
  const scopedKey = scopedIds.join(',');
  useEffect(() => {
    useLabels.getState().ensure(scopedIds);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scopedKey]);
  const progress = useSyncProgress(scopedIds);
  // The empty list reports the real last successful sync (or the cached/offline
  // state) instead of always claiming "just now" (P3.6/P4.6).
  const scoped = useScopedConnectivity(scopedIds);
  const emptySub = scoped.rows.length
    ? 'Offline. Showing mail on this computer'
    : scoped.lastOkAt
      ? `Last synced ${relativeTime(scoped.lastOkAt)}`
      : 'Not synced yet';
  const retrySync = useCallback(() => {
    const ids = scope === 'all' ? accounts.filter((a) => a.sync_state === 'error').map((a) => a.id) : [scope];
    for (const id of ids) void api.sync_now(id).catch(() => {});
  }, [scope, accounts]);

  const virtual = useVirtualizer({
    count: rows.length,
    getScrollElement: () => parentRef.current,
    estimateSize: (index) => rowH + (headings.has(index) ? HEADING_HEIGHT : 0),
    // A new function makes the virtualizer ask for the sizes again.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    getItemKey: useCallback((index: number) => keys[index] ?? `row-${index}`, [keys, headings]),
    overscan: 8,
  });

  const openRow = useCallback(
    (index: number) => {
      const r = rows[index];
      if (!r) return;
      // The opened row becomes the keyboard-active row (P3.2 #6).
      setFocus(rowKey(r));
      setOpenThread({ accountId: r.accountId, threadId: r.id });
      // Activating a row hands the keyboard to the list (P9.5): the listbox is
      // one tab stop, so a pointer or assistive-technology activation must land
      // focus there, where `aria-activedescendant` names the row that was used.
      listRef.current?.focus({ preventScroll: true });
    },
    [rows, setFocus, setOpenThread],
  );

  /**
   * Keyboard navigation owns its own scrolling: the focused row is brought
   * into view only when the user actually moved the focus. A refresh that
   * shifts the focused row's index or removes it must not touch the scroll
   * offset — restoring the visible anchor is the refresh path's job
   * (P3.4/P3.5), and this effect previously overrode it with a jump to the top.
   */
  const scrollFocusedIntoView = useCallback(
    (key: string | null | undefined) => {
      if (!key) return;
      const i = keys.indexOf(key);
      if (i < 0) return;
      virtual.scrollToIndex(i, { align: 'auto' });
      // A refresh before the next drawing would put the old place back.
      anchorRef.current = null;
    },
    [keys, virtual],
  );

  const moveCursor = useCallback(
    (d: number) => {
      useSelection.getState().move(d, keys);
      const nextKey = useSelection.getState().focusedKey;
      scrollFocusedIntoView(nextKey);
      // The reading pane follows the keyboard cursor (spec 12.2).
      if (nextKey && useView.getState().paneLayout !== 'off') {
        const r = rows.find((x) => rowKey(x) === nextKey);
        if (r) setOpenThread({ accountId: r.accountId, threadId: r.id });
      }
    },
    [keys, rows, setOpenThread, scrollFocusedIntoView],
  );

  const extendSelection = useCallback(
    (d: number) => {
      const current = useSelection.getState().focusedKey;
      const i = current ? keys.indexOf(current) : -1;
      const at = i < 0 ? (d > 0 ? -1 : 0) : i;
      const target = keys[Math.max(0, Math.min(keys.length - 1, at + d))];
      if (target) {
        useSelection.getState().extendTo(target, keys);
        scrollFocusedIntoView(target);
      }
    },
    [keys, scrollFocusedIntoView],
  );

  const unsnooze = useCallback((accountId: string, threadIds: string[]) => {
    void unsnoozeTargets(threadIds.map((threadId) => ({ accountId, threadId })));
  }, []);

  /** One dispatch path for a row's action, used by the row and the overlay. */
  const runRowAction = useCallback(
    (r: (typeof rows)[number], kind: RowAction) => {
      const target = [{ accountId: r.accountId, threadIds: [r.id] }];
      if (kind === 'archive' || kind === 'trash') advanceFrom(kind, target);
      if (kind === 'snooze') {
        setPickerHost({ kind: 'snooze', groups: target });
      } else if (kind === 'unsnooze') {
        unsnooze(r.accountId, [r.id]);
      } else if (kind === 'read') {
        void dispatchAction({
          accountId: r.accountId,
          threadIds: [r.id],
          action: { kind: 'read', on: r.unreadCount === 0 },
        });
      } else if (kind === 'star') {
        void dispatchAction({
          accountId: r.accountId,
          threadIds: [r.id],
          action: { kind: 'star', on: !r.isStarred },
        });
      } else {
        void dispatchAction({ accountId: r.accountId, threadIds: [r.id], action: { kind } });
      }
    },
    [unsnooze],
  );

  const openPicker = useCallback((kind: ListPickerKind, groups = resolveCommandTargets('list')) => {
    if (!groups.length) return;
    // Labels belong to one account, so one label cannot apply to several.
    if (kind !== 'snooze' && groups.length > 1) {
      toast('Labels belong to one account. Select conversations from a single account.');
      return;
    }
    setPickerHost({ kind, groups });
  }, []);

  // The mounted list owns command targets for the keymap engine and the
  // palette; publish the current window and clear it on unmount.
  useEffect(() => {
    return setListContext({ rows, openPicker });
  }, [rows, openPicker]);

  // Configurable list commands route through the keymap engine, so remapping a
  // binding (or running it from the palette) never touches this component.
  const listMap: Record<string, () => void> = {
    focusNext: () => moveCursor(1),
    focusPrev: () => moveCursor(-1),
    open: () => openRow(focusedIndex),
    toggleSelect: () => {
      const key = useSelection.getState().focusedKey;
      if (key) useSelection.getState().toggle(key);
    },
    extendDown: () => extendSelection(1),
    extendUp: () => extendSelection(-1),
    selectAll: () => {
      useSelection.getState().selectAll(keys);
      setAnnounce(`Selected ${keys.length} conversations`);
    },
    archive: () => void runMailCommand('archive', 'list'),
    done: () => void markDone('list'),
    trash: () => void runMailCommand('trash', 'list'),
    spam: () => void runMailCommand('spam', 'list'),
    star: () => void runMailCommand('star', 'list'),
    markUnread: () => void runMailCommand('markUnread', 'list'),
    markRead: () => void runMailCommand('markRead', 'list'),
    snooze: () => openPicker('snooze'),
    mute: () => toggleMute('list'),
    label: () => openPicker('label'),
    move: () => openPicker('move'),
  };
  useKeymap('list', searchPending || view.kind === 'drafts' ? {} : listMap);

  // Escape clears the selection. Modals own Escape first (App's capture
  // handler stops propagation), so this never fights a dialog.
  useEffect(() => {
    const h = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      // A menu, popover or dialog on top owns this Escape (P9.5): clearing the
      // selection at the same time would dismiss two surfaces with one key.
      if (hasBlockingSurface()) return;
      const t = e.target as HTMLElement | null;
      if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.isContentEditable)) return;
      if (useSelection.getState().selectedIds.size === 0) return;
      e.preventDefault();
      useSelection.getState().clearSelection();
    };
    window.addEventListener('keydown', h);
    return () => window.removeEventListener('keydown', h);
  }, []);

  // A new query identity (view, account scope or filter) starts at the top:
  // the previous window's anchor describes rows that are no longer loaded.
  // Only a refresh of the *same* query keeps the anchor (P3.4/P3.5).
  const pendingRestore = useRef<SearchOrigin | null>(null);
  useEffect(() => {
    anchorRef.current = null;
    const el = parentRef.current;
    if (el) el.scrollTop = 0;
    // A pending search restore only survives the view it belongs to.
    const target = pendingRestore.current;
    if (target && JSON.stringify(target.view) !== JSON.stringify(view)) pendingRestore.current = null;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [queryGeneration]);

  const captureSearchOrigin = useCallback(
    (): SearchOrigin => ({
      view: useView.getState().view,
      accountScope: useView.getState().accountScope,
      anchorKey: anchorRef.current?.key ?? null,
      anchorOffset: anchorRef.current?.offset ?? 0,
      focusedKey: useSelection.getState().focusedKey,
    }),
    [],
  );

  /**
   * Leaving search puts the user back in the mailbox they searched from: the
   * view and account scope are restored immediately, and the anchor row, its
   * offset and the focused row are applied once that window is loaded again
   * (P7.2).
   */
  const restoreSearchOrigin = useCallback((origin: SearchOrigin) => {
    pendingRestore.current = origin;
    if (useView.getState().accountScope !== origin.accountScope) {
      useView.getState().setScope(origin.accountScope);
    }
    useView.getState().setView(origin.view);
    if (origin.focusedKey) useSelection.getState().setFocus(origin.focusedKey);
  }, []);

  // A window refresh replaces rows in place; keep the row that was at the top
  // of the viewport (and its offset) there instead of letting the list jump.
  // Whoever is at the top of the list wants to see what comes in, though: there
  // the new rows would be pushed out of sight, above the edge.
  useEffect(() => {
    const el = parentRef.current;
    const anchor = anchorRef.current;
    if (!el || !anchor || el.scrollTop <= 1) return;
    const index = rows.findIndex((r) => rowKey(r) === anchor.key);
    if (index < 0) return;
    el.scrollTop = rowTop(index) + anchor.offset;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [refreshRevision]);

  // Record the top visible row after the restore above has run. Both the key
  // and the offset are stored, so the anchor survives a refresh that inserts or
  // removes rows above the viewport (P3.4/P3.5).
  useEffect(() => {
    const el = parentRef.current;
    // The first row in sight, not the ones kept ready above it: mail can also
    // arrive between those and this one.
    const first = virtual.getVirtualItems().find((item) => el != null && item.end > el.scrollTop);
    if (!el || !first) return;
    const row = rows[first.index];
    // Counted from the row itself: it can gain or lose the heading above it.
    const top = first.start + (headings.has(first.index) ? HEADING_HEIGHT : 0);
    if (row) anchorRef.current = { key: rowKey(row), offset: el.scrollTop - top };
  });

  // Apply a pending search restore as soon as its window is loaded. The anchor
  // row can sit further down the window than the first page — paging back to it
  // (bounded by the window cap) is what makes Escape return to the same
  // reading position instead of to the top.
  useEffect(() => {
    const el = parentRef.current;
    const target = pendingRestore.current;
    if (!el || !target) return;
    if (initialLoading) return;
    if (!target.anchorKey) {
      pendingRestore.current = null;
      return;
    }
    const index = rows.findIndex((r) => rowKey(r) === target.anchorKey);
    if (index < 0) {
      if (nextCursor && !loadingMore && rows.length < MAX_WINDOW) loadMore();
      else pendingRestore.current = null;
      return;
    }
    el.scrollTop = rowTop(index) + target.anchorOffset;
    anchorRef.current = { key: target.anchorKey, offset: target.anchorOffset };
    pendingRestore.current = null;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [rows, initialLoading, nextCursor, loadingMore, loadMore, rowH]);

  // Density changes invalidate every measured row. Reset measurement, then put
  // the previously top visible row and its offset back where they were.
  const prevRowH = useRef(rowH);
  useEffect(() => {
    const prev = prevRowH.current;
    if (prev === rowH) return;
    prevRowH.current = rowH;
    const el = parentRef.current;
    if (!el) return;
    // Recorded a moment ago, while the rows still had their old places. Less
    // than nothing means that its heading is in sight, and that stays as it is.
    const anchor = anchorRef.current;
    const index = Math.max(0, keys.indexOf(anchor?.key ?? ''));
    const within = anchor?.offset ?? 0;
    virtual.measure();
    const top =
      densityScrollTop(index, within, prev, rowH) +
      headingsUpTo(headings, index) * HEADING_HEIGHT +
      Math.min(0, within);
    requestAnimationFrame(() => {
      el.scrollTop = top;
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [rowH]);

  useEffect(() => {
    if (pickerHost && pickerHost.kind !== 'snooze') {
      api
        .labels_list(pickerHost.groups[0].accountId)
        .then(setHostLabels)
        .catch(() => setHostLabels([]));
    }
  }, [pickerHost]);

  useEffect(() => {
    if (view.kind !== 'label') {
      setLabelName(null);
      return;
    }
    const id = view.labelId;
    const aids = scope === 'all' ? accounts.map((a) => a.id) : [scope];
    let current = true;
    void Promise.all(aids.map((a) => api.labels_list(a).catch(() => [] as Label[]))).then((all) => {
      if (!current) return; // another mailbox was chosen meanwhile
      const found = all.flat().find((l) => l.id === id);
      setLabelName(found ? (found.name.split('/').pop() ?? found.name) : id);
    });
    return () => {
      current = false;
    };
  }, [view, scope, accounts]);

  // Auto-open the focused conversation when the pane is visible but nothing is
  // open yet (first load, view or account switch), like Apple Mail. Once a
  // thread is selected this never fires, so it cannot fight the user.
  useEffect(() => {
    if (useView.getState().paneLayout === 'off') return;
    if (useView.getState().openThread != null || useView.getState().readerDismissed) return;
    if (!rows.length) return;
    const r = rows[Math.min(focusedIndex, rows.length - 1)];
    if (r) {
      setFocus(rowKey(r));
      setOpenThread({ accountId: r.accountId, threadId: r.id });
    }
  }, [rows, focusedIndex, setOpenThread, setFocus]);

  // If the open conversation leaves the current view (trashed, archived, moved
  // away, or removed by sync), move the reading pane to the closest remaining
  // one instead of leaving a stale message on screen.
  useEffect(() => {
    if (useView.getState().paneLayout === 'off') return;
    const open = useView.getState().openThread;
    // One that was just sent stands above the list until Gmail has it.
    if (open == null || isOnTheWay(open.threadId)) return;
    if (initialLoading) return;
    if (rows.some((r) => r.accountId === open.accountId && r.id === open.threadId)) return;
    if (!rows.length) {
      setOpenThread(null);
      return;
    }
    const i = Math.min(focusedIndex, rows.length - 1);
    const r = rows[i];
    if (r) {
      setFocus(rowKey(r));
      setOpenThread({ accountId: r.accountId, threadId: r.id });
    }
  }, [rows, initialLoading, focusedIndex, setFocus, setOpenThread]);

  // The message in the reader is not in this list yet.
  const readsJustSent = useView((s) => isOnTheWay(s.openThread?.threadId));
  const title = useMemo(() => {
    if (view.kind === 'label') return labelName ?? view.labelId;
    if (view.kind === 'search') return `Results for “${view.q}”`;
    return viewTitle[view.kind] ?? 'Inbox';
  }, [view, labelName]);

  // `aria-activedescendant` may only point at a row that is actually rendered:
  // the list is virtualized, so the active row can be outside the window.
  //
  // The rendered window keeps its generous tail margin (paging walks and fast
  // scrolling need the rows below) but drops the rows parked far *above* the
  // viewport. Those rows are what the browser's own `scrollIntoViewIfNeeded`
  // targets when a pointer click (or assistive focus) lands on them, and that
  // scroll silently redefines the reading anchor the refresh restore depends on
  // — no anchor policy can undo a scroll the app never initiated (P3.4/P3.5).
  const virtualItems = virtual.getVirtualItems();
  const scrollOffset = virtual.scrollOffset ?? 0;
  const renderedItems = virtualItems.filter((vi) => vi.end > scrollOffset - rowH);
  const focusedRowIndex = focusedKey ? keys.indexOf(focusedKey) : -1;
  /**
   * The row whose actions are on screen: the hovered row if the pointer is over
   * the list, otherwise the keyboard-active row. Only a row that is currently
   * rendered can host the overlay (the virtualizer owns the row geometry, so
   * `start` is the same value the row itself is translated to).
   */
  const actionKey = hoveredKey ?? focusedKey;
  const actionIndex = actionKey ? keys.indexOf(actionKey) : -1;
  const actionItem = renderedItems.find((vi) => vi.index === actionIndex);
  const activeDescendant =
    focusedRowIndex >= 0 && renderedItems.some((vi) => vi.index === focusedRowIndex)
      ? rowDomId(rows[focusedRowIndex])
      : undefined;

  // Drafts are not conversations (P5.2): the view lists stored drafts from
  // `drafts_list` and opens the composer on the one that was clicked.
  if (view.kind === 'drafts') {
    return (
      <div style={{ display: 'flex', flexDirection: 'column', height: '100%', minHeight: 0 }}>
        <div
          style={{
            height: 'var(--toolbar-h)',
            display: 'flex',
            alignItems: 'center',
            gap: 8,
            padding: '0 8px 0 22px',
            borderBottom: '1px solid var(--border)',
            flexShrink: 0,
          }}
        >
          <span style={{ fontWeight: 600, fontSize: 14, flex: 1 }}>Drafts</span>
        </div>
        <React.Suspense fallback={null}>
          <DraftsList accountIds={scopedIds} onOpenDraft={onOpenDraft} />
        </React.Suspense>
      </div>
    );
  }

  return (
    <div style={{ display: 'flex', flexDirection: 'column', height: '100%', minHeight: 0 }}>
      <div
        style={{
          height: 'var(--toolbar-h)',
          display: 'flex',
          alignItems: 'center',
          gap: 8,
          padding: '0 14px 0 22px',
          borderBottom: divided ? undefined : '1px solid var(--border)',
          flexShrink: 0,
          minWidth: 0,
          overflow: 'hidden',
        }}
      >
        <span
          style={{
            fontWeight: 600,
            fontSize: 14,
            flex: '1 0 auto',
            display: searching && !selectedIds.size ? 'none' : undefined,
          }}
        >
          {/* The count takes the title's place: there is no room for both. */}
          {selectedIds.size > 0 ? (
            <span aria-live="polite">{selectedIds.size} selected</span>
          ) : searching ? null : (
            title
          )}
        </span>
        <span aria-live="polite" className="sr-only">
          {announce ?? ''}
        </span>
        <SearchInput
          wide={searching}
          onTyping={setTyping}
          captureOrigin={captureSearchOrigin}
          restoreOrigin={restoreSearchOrigin}
        />
        <button
          onClick={() => setUnreadOnly((v) => !v)}
          title="Unread only"
          aria-pressed={unreadOnly}
          className="sift-chip-btn"
        >
          Unread
        </button>
        <button
          onClick={() => setHasAtt((v) => !v)}
          title="Has attachment"
          aria-pressed={hasAtt}
          className="sift-chip-btn"
          aria-label="Has attachment"
        >
          <Paperclip size={14} />
        </button>
        {view.kind === 'trash' && <EmptyTrashButton accountIds={scopedIds} />}
      </div>
      {divided && (
        <SplitTabs
          accountIds={includedScope}
          places={allPlaces}
          value={place.id}
          onChange={showPlace}
          extras
        />
      )}
      {view.kind === 'search' && <Answer />}
      {view.kind === 'search' && !answering && !asking && (
        <React.Suspense fallback={<div style={{ height: 36, flexShrink: 0 }} />}>
          <SearchLine
            q={view.q}
            count={rows.length}
            more={!!nextCursor || (ownResults && !!search.cursor)}
            waiting={initialLoading}
            gmail={ownResults}
            onMark={onMark}
          />
        </React.Suspense>
      )}
      {view.kind === 'sent' && <OnTheWayRows accountIds={scopedIds} />}
      {rows.length > 0 && <SyncInlineBar progress={progress} />}
      {error && rows.length > 0 && (
        <div
          role="alert"
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 8,
            padding: '6px 12px',
            fontSize: 12,
            color: 'var(--fg-2)',
            borderBottom: '1px solid var(--border)',
          }}
        >
          <span style={{ flex: 1, minWidth: 0, overflow: 'hidden', textOverflow: 'ellipsis' }}>{error}</span>
          <button className="sift-chip-btn" onClick={retry}>
            Retry
          </button>
        </div>
      )}
      <div
        ref={parentRef}
        data-testid="list-scroller"
        // The scroller and the listbox are separate elements (P9.5). The row
        // actions are an overlay layer that has to live *outside* the listbox:
        // a control inside an option is `nested-interactive`, and a control
        // beside the option inside the listbox is `aria-required-children` —
        // both axe serious/critical. The scroller still owns the scroll offset
        // the virtualizer reads, so rows and overlay move together.
        style={{ flex: 1, overflowY: 'auto', position: 'relative' }}
        onMouseLeave={() => setHoveredKey(null)}
      >
        <div
          ref={listRef}
          role="listbox"
          // One tab stop for the whole list (P9.5): the listbox is reachable from
          // the keyboard and reports the active row through aria-activedescendant
          // instead of holding focus on each row.
          tabIndex={0}
          aria-label={title}
          aria-multiselectable
          aria-activedescendant={activeDescendant}
          onMouseOver={(e) => {
            const option = (e.target as HTMLElement).closest?.('[role="option"]');
            setHoveredKey(option?.getAttribute('data-row-key') ?? null);
          }}
        >
          {rows.length === 0 ? (
            answering || asking ? null : error ? (
              <QueryErrorState message={error} onRetry={retry} />
            ) : progress.active || progress.failed ? (
              <SyncPanel progress={progress} onRetry={retrySync} />
            ) : initialLoading ? (
              <DelayedSkeleton />
            ) : view.kind === 'inbox' ? (
              <div style={{ animation: 'sift-fade 400ms var(--ease-out)' }}>
                <style>{'@keyframes sift-fade { from { opacity: 0; } }'}</style>
                <EmptyState
                  icon={<Horizon />}
                  line={divided ? 'Nothing left in this tab.' : "You're all caught up."}
                  sub={emptySub}
                />
              </div>
            ) : view.kind === 'search' ? null : (
              <EmptyState line="No conversations match." />
            )
          ) : (
            <div style={{ height: virtual.getTotalSize(), position: 'relative' }}>
              {renderedItems.map((vi) => {
                const r = rows[vi.index];
                if (!r) return null;
                const key = rowKey(r);
                const heading = headings.get(vi.index);
                return (
                  <div
                    key={key}
                    style={{
                      position: 'absolute',
                      top: 0,
                      left: 0,
                      width: '100%',
                      height: vi.size,
                      transform: `translateY(${vi.start}px)`,
                    }}
                  >
                    {heading && (
                      <div role="presentation" className="sift-list-heading">
                        {heading}
                      </div>
                    )}
                    <ThreadRowView
                      row={r}
                      wakes={view.kind === 'snoozed'}
                      underDay={grouped}
                      focused={vi.index === focusedIndex && !readsJustSent}
                      selected={selectedIds.has(key)}
                      hovered={hoveredKey === key}
                      accountColor={colorOf(r.accountId)}
                      accountLabel={labelOf(r.accountId)}
                      showStripe={showStripe}
                      posInSet={vi.index + 1}
                      setSize={rows.length}
                      code={codeOf(r)?.code}
                      mark={view.kind === 'search' ? mark : null}
                      onFocus={() => setFocus(key)}
                      onToggleSelect={(e) => {
                        if (e.shiftKey) useSelection.getState().extendTo(key, keys);
                        else useSelection.getState().toggle(key);
                      }}
                      onOpen={() => openRow(vi.index)}
                    />
                  </div>
                );
              })}
            </div>
          )}
          {/* A new one for each page: an observer only tells of a change, and WebKit misses one that lasted
              less than a frame. The list then ended too early. */}
          {!initialLoading && nextCursor ? (
            <ScrollSentinel key={JSON.stringify(nextCursor)} onVisible={loadMore} />
          ) : null}
          {loadingMore && rows.length > 0 && (
            <div style={{ padding: 8, display: 'flex', justifyContent: 'center' }}>
              <Spinner size={12} />
            </div>
          )}
        </div>
        {/* Beside the listbox, which may hold nothing but options. */}
        {view.kind === 'search' &&
          !rows.length &&
          !(answering || asking || error || initialLoading || progress.active || progress.failed) && (
            <React.Suspense fallback={null}>
              <NothingFound q={view.q} gmail={ownResults} />
            </React.Suspense>
          )}
        {renderedItems.map((vi) => {
          const r = rows[vi.index];
          const code = r && codeOf(r);
          return (
            code && (
              <div
                key={rowKey(r)}
                className="sift-row-code-layer"
                style={{ top: vi.end - rowH, height: rowH }}
              >
                <RowCode
                  code={code}
                  compact={density === 'compact'}
                  lines={lines}
                  focused={vi.index === focusedRowIndex}
                />
              </div>
            )
          );
        })}
        {actionItem && rows[actionIndex] && (
          <div
            className="sift-row-action-layer"
            // Nothing covers the date until the pointer or Tab asks for it.
            data-idle={hoveredKey == null || undefined}
            style={{ top: actionItem.end - rowH, height: rowH }}
          >
            <RowActions
              row={rows[actionIndex]}
              focused={actionIndex === focusedRowIndex}
              surface={rowSurface(
                actionIndex === focusedRowIndex,
                selectedIds.has(keys[actionIndex] ?? ''),
                hoveredKey != null,
              )}
              onAction={(kind) => runRowAction(rows[actionIndex], kind)}
            />
          </div>
        )}
      </div>
      {pickerHost && (
        <Popover
          open
          onOpenChange={(o) => {
            if (!o) setPickerHost(null);
          }}
          trigger={
            <button
              aria-hidden
              tabIndex={-1}
              style={{
                position: 'fixed',
                top: '28%',
                left: '50%',
                width: 1,
                height: 1,
                opacity: 0,
                pointerEvents: 'none',
              }}
            />
          }
        >
          {pickerHost.kind === 'snooze' ? (
            <SnoozeMenu
              targets={pickerHost.groups.flatMap((g) =>
                g.threadIds.map((threadId) => ({ accountId: g.accountId, threadId })),
              )}
              snoozed={view.kind === 'snoozed'}
              onDone={() => setPickerHost(null)}
            />
          ) : (
            <LabelPicker
              labels={hostLabels}
              selected={pickerHost.groups[0].threadIds.map(
                (tid) =>
                  rows.find((x) => x.id === tid && x.accountId === pickerHost.groups[0].accountId)
                    ?.labelIds ?? [],
              )}
              accountId={pickerHost.groups[0].accountId}
              threadIds={pickerHost.groups[0].threadIds}
              mode={pickerHost.kind}
              onDone={() => setPickerHost(null)}
            />
          )}
        </Popover>
      )}
    </div>
  );
}

/** Query failure is a retryable state — never the empty-inbox copy. */
export function QueryErrorState({ message, onRetry }: { message: string; onRetry: () => void }) {
  return (
    <div style={{ padding: 24, textAlign: 'center' }}>
      <div style={{ fontSize: 14, fontWeight: 600, marginBottom: 4 }}>Couldn’t load conversations.</div>
      <div style={{ fontSize: 12, color: 'var(--fg-3)', marginBottom: 12 }}>{message}</div>
      <button className="sift-chip-btn" onClick={onRetry}>
        Retry
      </button>
    </div>
  );
}

function DelayedSkeleton() {
  const [show, setShow] = useState(false);
  useEffect(() => {
    const t = setTimeout(() => setShow(true), 120);
    return () => clearTimeout(t);
  }, []);
  if (!show) return null;
  return (
    <div style={{ padding: 12, display: 'flex', flexDirection: 'column', gap: 8 }}>
      <Skeleton />
      <Skeleton />
      <Skeleton />
    </div>
  );
}

function ScrollSentinel({ onVisible }: { onVisible: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const io = new IntersectionObserver((es) => {
      if (es[0].isIntersecting) onVisible();
    });
    io.observe(el);
    return () => io.disconnect();
  }, [onVisible]);
  return <div ref={ref} style={{ height: 1 }} />;
}
