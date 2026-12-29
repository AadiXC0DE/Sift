import { Fragment, Suspense, useCallback, useEffect, useRef, useState } from 'react';
import { api } from '../../app/ipc/commands';
import type { MessageBody, ThreadDetail, Address, MessageMeta } from '../../app/ipc/types';
import type { ComposeContext, ComposeRequest } from '../compose/replyContext';
import { useView } from '../../stores/viewStore';
import { useSelection } from '../../stores/selectionStore';
import { useSettings } from '../../stores/settingsStore';
import { MailFrame } from './MailFrame';
import { Avatar } from '../../ui/Avatar';
import { LabelChip } from '../thread-list/LabelChip';
import { Spinner } from '../../ui/Spinner';
import { dispatchAction } from '../actions/dispatch';
import { useKeymap } from '../../keymap/engine';
import {
  advanceFrom,
  openListPicker,
  runMailCommand,
  type ListPickerKind,
  type MailCommand,
  toggleMute,
} from '../thread-list/listCommands';
import { Forward, Reply, ReplyAll, Star, Archive, Trash2, Clock, MoreHorizontal, Tag } from 'lucide-react';
import { IconButton } from '../../ui/IconButton';
import { Popover } from '../../ui/Popover';
import { Menu } from '../../ui/Menu';
import type { MenuItem } from '../../ui/Menu';
import { toast } from 'sonner';
import { SnoozeButton } from '../snooze/SnoozePopover';
import { LabelPicker } from '../actions/lazyLabelPicker';
import { on } from '../../app/ipc/events';
import type { Label } from '../../app/ipc/types';
import { Button } from '../../ui/Button';
import { hasBlockingSurface } from '../../ui/overlayStack';
import { unsubscribe } from './unsubscribe';
import { SUMMARIZE, useAiFor } from '../ai/aiStore';
import { ReplyChoices, useReadyReplies } from '../ai/ReplyChoices';
import { Translation, ownLanguage } from '../ai/Translation';
import { keyId, readActions } from '../own-actions/ownActions';
import { runOwnAction } from '../own-actions/run';
import { Summary, hasSummary, summaryKey } from '../ai/Summary';
import { ThreadDrafts } from '../drafts/ThreadDrafts';
import { OnTheWayMessage, OnTheWayReader } from '../on-the-way/OnTheWayMessage';
import { isOnTheWay, useOnTheWay } from '../on-the-way/onTheWay';
import { Cards } from '../at-hand/Cards';
import { useCards } from '../at-hand/store';
import { canBeDone, markDone } from '../prepared/done';
import { InTab, useMoveToTab } from '../tabs/InTab';
import { DidByRules } from '../rules/DidByRules';
import { AttachmentStrip } from './AttachmentStrip';
import { PersonName } from '../people/PersonName';
import { ABOUT_SENDER, cardId, isMine, usePersonCard } from '../people/personStore';
import { useAnswerNext } from './answerNext';
import { useShowMessage } from './showMessage';
import { lazyNow } from '../../lib/lazyNow';
import { readSiftError } from '../../lib/siftError';
import { withShortcut } from '../../keymap/format';
import { useKeymapStore } from '../../keymap/keymapStore';
import { formatMessageDate } from '../../lib/dates';
import { decodeRfc2047 } from '../../lib/rfc2047';
import { useLabels } from '../../stores/labelsStore';
import { cacheGet } from './bodyCache';
import { fetchBodiesNewestFirst, idsNewestFirst, pollBody, type BodyOutcome } from './bodyFetch';
import { saveEmlMenuItem } from './saveEml';
import { useReminders } from '../reminders/remindersStore';
import type { ReminderRow } from '../mail-utilities/ipc';
import { formatInZone, timezoneName } from '../mail-utilities/time';

const ViewSourceDialog = lazyNow(() => import('./ViewSourceDialog').then((m) => m.ViewSourceDialog));
const ReminderDialog = lazyNow(() => import('../reminders/ReminderDialog').then((m) => m.ReminderDialog));
const InvitationCard = lazyNow(() => import('../calendar/InvitationCard').then((m) => m.InvitationCard));
const MutedNote = lazyNow(() => import('../mute/MutedNote').then((m) => m.MutedNote));
const FindBar = lazyNow(() => import('./FindBar').then((m) => m.FindBar));
const BulkPane = lazyNow(() => import('./BulkPane').then((m) => m.BulkPane));
const Today = lazyNow(() => import('../today/Today').then((m) => m.Today));
const PrintDialog = lazyNow(() => import('./PrintDialog').then((m) => m.PrintDialog));

/**
 * Thread metadata is paginated at 50 messages (P9.2): a 200-message
 * conversation opens on its newest page and reveals older messages through
 * "Show earlier", so neither the DOM nor the body cache starts at 200 rows.
 */
const MESSAGE_PAGE = 50;

/**
 * Auto-expansion stops this many messages from the end. A conversation with
 * fifty unread messages otherwise opened fifty bodies at once — "collapse old
 * messages" in the P9.2 brief — while the newest unread ones still open by
 * themselves the way a reader expects.
 */
const AUTO_EXPAND_LIMIT = 10;

function autoExpandFloor(count: number): number {
  return Math.max(0, count - AUTO_EXPAND_LIMIT);
}

/**
 * A body held in component state for the *active* thread. `settled` records how
 * polling ended, so a retryable failure becomes an explicit retry surface
 * instead of an endless skeleton or a fabricated message body.
 */
interface BodyEntry {
  body: MessageBody;
  settled?: BodyOutcome;
}

/** A message we could not load at all: no content, and never cached. */
function unloadedBody(messageId: string): MessageBody {
  return {
    messageId,
    state: 'loading',
    remoteImageCount: 0,
    trackerCount: 0,
    darkSafe: true,
    remoteImagesAllowed: false,
  };
}

export function ThreadView({
  onReply,
  obscured = false,
}: {
  onReply: (
    mode: string,
    context: ComposeContext,
    start?: Pick<ComposeRequest, 'write' | 'suggested' | 'chosen' | 'facts'>,
  ) => void;
  /** A modal overlay (compose, palette, settings) covers the reader. */
  obscured?: boolean;
}) {
  const openThread = useView((s) => s.openThread);
  const [loaded, setLoaded] = useState<Conversation | null>(null);
  const loadedRef = useRef(loaded);
  loadedRef.current = loaded;
  const justSent = useOnTheWay((s) => s.rows);
  // Only the active thread's bodies live here (P9.2); the shared, budgeted
  // cache in bodyCache.ts is what survives navigation.
  const [bodies, setBodies] = useState<Record<string, BodyEntry>>({});
  const [expanded, setExpanded] = useState<Record<string, boolean>>({});
  const [focusMsg, setFocusMsg] = useState(0);
  /** The current message is only marked while moving between messages by key. */
  const [stepping, setStepping] = useState(false);
  /**
   * Reader-local find and the per-message utilities (P9.3). Each of these is an
   * overlay over the reader, so while one is open the reader counts as obscured
   * and its "mark as read after Ns" timer cannot fire behind it.
   */
  const [findOpen, setFindOpen] = useState(false);
  const [utility, setUtility] = useState<{ kind: 'source' | 'print' | 'reminder'; messageId: string } | null>(
    null,
  );
  // The conversation's reminder, if any (P8.2). It is a local row: it never
  // changes a provider label, and the message stays where it is.
  const reminderRows = useReminders((s) => s.rows);
  const refreshReminders = useReminders((s) => s.refresh);
  // How many of the conversation's newest messages are rendered. Older ones are
  // revealed a page at a time (P9.2).
  const [visibleCount, setVisibleCount] = useState(MESSAGE_PAGE);
  const settings = useSettings((s) => s.settings);
  const markAsRead = settings.markAsRead;
  // Label names are indexed per account (P3.6); HeaderActions indexes the open
  // conversation's account as soon as its label list arrives.

  const aiName = useAiFor(openThread?.accountId);
  const [translated, setTranslated] = useState<Record<string, boolean>>({});
  // Which version of the conversation the user asked to have summarized.
  const [summaryFor, setSummaryFor] = useState<string | null>(null);

  // Generation guards every async result for the open key (P3.2): a response
  // for an older click can never overwrite the current one. The abort
  // controller is the same guard for body polling (P9.2): navigating away
  // aborts *before* the next IPC instead of letting an old poll write into the
  // newly opened thread.
  const generationRef = useRef(0);
  const bodyAbortRef = useRef<AbortController | null>(null);
  /** Messages with a poll in flight, so re-rendering cannot double-fetch. */
  const pollingRef = useRef<Set<string>>(new Set());

  // Only the detail belonging to the current key is ever displayed, so the
  // previous thread's account/subject cannot leak into a new click.
  const detail =
    loaded && openThread && loaded.accountId === openThread.accountId && loaded.id === openThread.threadId
      ? loaded
      : null;

  const cards = useCards(detail);

  const readTimer = useRef<number | null>(null);
  const onOpenMarkedRef = useRef<string | null>(null);
  const clearReadTimer = useCallback(() => {
    if (readTimer.current != null) {
      window.clearTimeout(readTimer.current);
      readTimer.current = null;
    }
  }, []);

  useEffect(() => {
    const generation = ++generationRef.current;
    // Captured for the cleanup: reading a ref during cleanup can observe a
    // different value than the one this effect actually operated on.
    const polling = pollingRef.current;
    onOpenMarkedRef.current = null;
    clearReadTimer();
    // Navigating away stops the previous thread's polling at the next check,
    // and no in-flight callback can write into the new thread's state (P9.2).
    bodyAbortRef.current?.abort();
    bodyAbortRef.current = null;
    pollingRef.current.clear();
    // Reset the displayed thread immediately: rows, bodies and expansion from
    // the previous key must not describe the newly clicked row.
    setLoaded(null);
    setBodies({});
    setExpanded({});
    setFocusMsg(0);
    setVisibleCount(MESSAGE_PAGE);
    if (!openThread || isOnTheWay(openThread.threadId)) return;
    const controller = new AbortController();
    bodyAbortRef.current = controller;
    const { accountId, threadId } = openThread;
    let cancelled = false;
    void (async () => {
      const t0 = performance.now();
      const found = await api.thread_get(accountId, threadId).catch(() => null);
      if (cancelled || generationRef.current !== generation || !found) return;
      const d = apart(found);
      // The backend echoes the account it resolved; refuse a mismatched one.
      if (d.accountId !== accountId || d.id !== threadId) return;
      setLoaded(d);
      const exp: Record<string, boolean> = {};
      d.messages.forEach((m, i) => {
        exp[m.id] = i >= autoExpandFloor(d.messages.length) && (m.isUnread || i === d.messages.length - 1);
      });
      setExpanded(exp);
      const firstUnread = d.messages.findIndex((m) => m.isUnread);
      setFocusMsg(firstUnread < 0 ? 0 : firstUnread);
      const dt = performance.now() - t0;
      if (import.meta.env.DEV) console.debug(`[perf] thread-open ${dt.toFixed(1)}ms`);
    })();
    return () => {
      cancelled = true;
      controller.abort();
      if (bodyAbortRef.current === controller) bodyAbortRef.current = null;
      polling.clear();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [openThread?.accountId, openThread?.threadId, clearReadTimer]);

  // Mark read only after the *same visible message* has stayed active for the
  // configured duration. Navigation, close, a covering modal and unmount all
  // clear the pending timer, so an abandoned hover never marks mail read.
  useEffect(() => {
    clearReadTimer();
    if (markAsRead === 'manual') return;
    if (obscured || utility != null || !detail || !openThread) return;
    const threadKey = `${openThread.accountId}:${openThread.threadId}`;
    if (!detail.messages.some((m) => m.isUnread)) return;
    if (markAsRead === 'on-open') {
      if (onOpenMarkedRef.current === threadKey) return;
      onOpenMarkedRef.current = threadKey;
      void dispatchAction(
        {
          accountId: openThread.accountId,
          threadIds: [openThread.threadId],
          action: { kind: 'read', on: true },
        },
        { silent: true },
      );
      return clearReadTimer;
    }
    const visible = detail.messages[focusMsg] ?? detail.messages[0];
    if (!visible) return clearReadTimer;
    readTimer.current = window.setTimeout(() => {
      readTimer.current = null;
      const cur = useView.getState().openThread;
      const keyNow = cur ? `${cur.accountId}:${cur.threadId}` : null;
      if (keyNow !== threadKey) return; // navigated away
      void dispatchAction(
        {
          accountId: openThread.accountId,
          threadIds: [openThread.threadId],
          action: { kind: 'read', on: true },
        },
        { silent: true },
      );
    }, 2000);
    return clearReadTimer;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    detail,
    focusMsg,
    markAsRead,
    obscured,
    utility,
    openThread?.accountId,
    openThread?.threadId,
    clearReadTimer,
  ]);

  /**
   * Fetch the expanded messages of the *active* thread, newest first, two at a
   * time (P9.2). Messages whose body is already cached are not requested again,
   * so a cached body paints immediately and never waits on a later CID or
   * provider round trip. The abort signal is the thread's, so navigation stops
   * the burst instead of letting it write into the next conversation.
   */
  useEffect(() => {
    if (!detail) return;
    const signal = bodyAbortRef.current?.signal;
    if (!signal || signal.aborted) return;
    const { accountId } = detail;
    const pending = idsNewestFirst(detail.messages.filter((m) => expanded[m.id])).filter(
      (id) => !pollingRef.current.has(id) && cacheGet(accountId, id) === undefined,
    );
    if (!pending.length) return;
    for (const id of pending) pollingRef.current.add(id);
    const settle = (messageId: string, outcome: BodyOutcome) => {
      pollingRef.current.delete(messageId);
      if (outcome === 'aborted') return;
      setBodies((prev) => {
        const current = prev[messageId];
        if (current) return { ...prev, [messageId]: { ...current, settled: outcome } };
        return { ...prev, [messageId]: { body: unloadedBody(messageId), settled: outcome } };
      });
    };
    void fetchBodiesNewestFirst(
      accountId,
      pending,
      (messageId, body) => {
        if (bodyAbortRef.current?.signal !== signal) return;
        setBodies((prev) => ({ ...prev, [messageId]: { body } }));
      },
      settle,
      signal,
    );
  }, [detail, expanded]);

  /**
   * Explicit retry for one message (P9.2). It reuses the thread's signal, so a
   * retry that outlives a navigation is aborted rather than delivered.
   */
  const allowRemote = async (messageId: string, rememberSender: boolean) => {
    if (!detail) return;
    const generation = generationRef.current;
    try {
      const body = await api.remote_content_allow(detail.accountId, messageId, rememberSender);
      if (generation === generationRef.current) setBodies((prev) => ({ ...prev, [messageId]: { body } }));
    } catch (e) {
      toast.error(readSiftError(e).message);
    }
  };
  const retryBody = useCallback((messageId: string) => {
    const thread = useView.getState().openThread;
    const signal = bodyAbortRef.current?.signal;
    if (!thread || !signal || signal.aborted) return;
    if (pollingRef.current.has(messageId)) return;
    pollingRef.current.add(messageId);
    setBodies((prev) => {
      const next = { ...prev };
      delete next[messageId];
      return next;
    });
    void pollBody(
      thread.accountId,
      messageId,
      (body) => {
        if (bodyAbortRef.current?.signal !== signal) return;
        setBodies((prev) => ({ ...prev, [messageId]: { body } }));
      },
      signal,
    ).then((outcome) => {
      pollingRef.current.delete(messageId);
      if (outcome === 'aborted') return;
      setBodies((prev) => {
        const current = prev[messageId];
        if (current) return { ...prev, [messageId]: { ...current, settled: outcome } };
        return { ...prev, [messageId]: { body: unloadedBody(messageId), settled: outcome } };
      });
    });
  }, []);

  // Re-fetch the open thread when its rows change (actions, undo, sync).
  useEffect(() => {
    if (!openThread) return;
    const { accountId, threadId } = openThread;
    const generation = generationRef.current;
    let cancelled = false;
    let unsub = () => {};
    on<{ account_id: string; thread_ids: string[] }>('store:threads', (p) => {
      const payload = p as unknown as { account_id?: string; thread_ids?: string[] };
      const ids = payload.thread_ids ?? [];
      if (payload.account_id && payload.account_id !== accountId) return;
      if (ids.length > 0 && !ids.includes(threadId)) return;
      api
        .thread_get(accountId, threadId)
        .then((d) => {
          if (cancelled || generationRef.current !== generation) return;
          const cur = useView.getState().openThread;
          if (!cur || cur.accountId !== accountId || cur.threadId !== threadId) return;
          const next = apart(d);
          const known = new Set(loadedRef.current?.messages.map((m) => m.id));
          // Gmail's copy of what was sent a moment ago stays open to read.
          const mine = next.messages.filter((m) => m.isSentByMe && known.size > 0 && !known.has(m.id));
          if (mine.length)
            setExpanded((ex) => ({ ...ex, ...Object.fromEntries(mine.map((m) => [m.id, true])) }));
          setLoaded(next);
        })
        .catch(() => {});
    })
      .then((u) => {
        if (cancelled) u();
        else unsub = u;
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      unsub();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [openThread?.accountId, openThread?.threadId]);

  // Thread-scope keyboard: triage the open conversation without touching the
  // mouse. Configurable commands go through the keymap engine so remapping and
  // palette runs behave identically; Escape stays local because the engine
  // deliberately leaves it to the overlay/back-out handlers.
  const stale = detail == null;
  /**
   * The composer is told which message a reply belongs to (P5.4): the message
   * the reader has selected, or nothing so the composer picks the newest
   * non-draft message itself.
   */
  const replyContext: ComposeContext | null = detail
    ? {
        accountId: detail.accountId,
        threadId: detail.id,
        messageId: detail.messages[focusMsg]?.id,
      }
    : null;
  const readyReplies = useReadyReplies(detail, obscured);
  /** A ready reply answers the newest message, so it is offered only there. */
  const answersNewest = detail != null && focusMsg === detail.messages.length - 1;
  const reply = (mode: 'reply' | 'reply_all', start?: { write: string }) => {
    if (!replyContext) return;
    const ready = start || !answersNewest ? undefined : readyReplies[0];
    onReply(mode, replyContext, { suggested: ready?.text, facts: ready?.facts, ...start });
  };
  // Asked for from the list, before it was open.
  const answerNext = useAnswerNext((s) => s.next);
  useEffect(() => {
    if (!answerNext || !detail || !replyContext) return;
    if (answerNext.accountId !== detail.accountId || answerNext.threadId !== detail.id) return;
    useAnswerNext.setState({ next: null });
    if (answerNext.mode === 'forward') onReply('forward', replyContext);
    else reply(answerNext.mode);
    // Only when it has arrived; what else changes in it asks nothing.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [answerNext, detail]);
  const choose = (n: number) => {
    const chosen = readyReplies[n];
    if (chosen && detail) {
      onReply(
        'reply',
        { ...replyContext!, messageId: detail.messages.at(-1)?.id },
        { chosen: chosen.text, facts: chosen.facts },
      );
    }
  };
  const summaryOpen =
    detail != null && (summaryFor === summaryKey(detail) || (summaryFor === null && hasSummary(detail)));
  const toggleSummary = () => {
    if (detail && aiName) setSummaryFor(summaryOpen ? '' : summaryKey(detail));
  };
  const toggleSummaryRef = useRef(toggleSummary);
  toggleSummaryRef.current = toggleSummary;
  useEffect(() => {
    setSummaryFor(null);
    setStepping(false);
    setTranslated({});
  }, [openThread?.accountId, openThread?.threadId]);
  useEffect(() => {
    const h = () => toggleSummaryRef.current();
    document.addEventListener(SUMMARIZE, h);
    return () => document.removeEventListener(SUMMARIZE, h);
  }, []);
  const stepMessage = (d: number) => {
    if (!detail) return;
    const n = Math.max(0, Math.min(detail.messages.length - 1, focusMsg + d));
    const m = detail.messages[n];
    if (m) setExpanded((ex) => ({ ...ex, [m.id]: true }));
    // Moving above the rendered page (p per the keymap) has to reveal that
    // message, otherwise the cursor would sit on a row that is not on screen.
    const start = Math.max(0, detail.messages.length - visibleCount);
    if (n < start) setVisibleCount((v) => Math.min(detail.messages.length, v + (start - n)));
    setFocusMsg(n);
    setStepping(true);
  };
  const toggleMessage = () => {
    if (!detail) return;
    const m = detail.messages[focusMsg];
    if (m) setExpanded((ex) => ({ ...ex, [m.id]: !ex[m.id] }));
  };
  // A message that was asked for by itself, such as where an answer is from.
  const wantedMessage = useShowMessage((s) => s.target);
  useEffect(() => {
    if (!detail || wantedMessage?.threadId !== detail.id || wantedMessage.accountId !== detail.accountId)
      return;
    useShowMessage.setState({ target: null });
    const n = detail.messages.findIndex((m) => m.id === wantedMessage.messageId);
    if (n < 0) return;
    const { id } = detail.messages[n];
    setExpanded((ex) => ({ ...ex, [id]: true }));
    setVisibleCount((v) => Math.max(v, detail.messages.length - n));
    setFocusMsg(n);
    if (detail.messages.length < 2) return;
    setStepping(true);
    requestAnimationFrame(() =>
      document.querySelector(`[data-testid="msg-${CSS.escape(id)}"]`)?.scrollIntoView({ block: 'nearest' }),
    );
  }, [detail, wantedMessage]);
  /** The card of whoever the message being read is from or, when that is the user, to. */
  const showPerson = () => {
    if (!detail) return;
    const at = expanded[detail.messages[focusMsg]?.id] ? focusMsg : detail.messages.length - 1;
    const personIn = (m: MessageMeta) =>
      isMine(m.from.e) ? shownRecipients(m).find((a) => !isMine(a.e)) : m.from;
    const near = [detail.messages[at], ...detail.messages.slice().reverse()].find(personIn);
    if (!near) return;
    setExpanded((ex) => ({ ...ex, [near.id]: true }));
    usePersonCard.setState({ open: cardId(near.id, personIn(near)!.e) });
  };
  const showPersonRef = useRef(showPerson);
  showPersonRef.current = showPerson;
  useEffect(() => {
    const h = () => showPersonRef.current();
    document.addEventListener(ABOUT_SENDER, h);
    return () => document.removeEventListener(ABOUT_SENDER, h);
  }, []);
  const toggleAt = (n: number, id: string) => {
    setStepping(false);
    setFocusMsg(n);
    setExpanded((ex) => ({ ...ex, [id]: !ex[id] }));
  };
  const pick = (what: ListPickerKind) => {
    // A selection belongs to the list; otherwise the picker targets the reader.
    if (useSelection.getState().selectedIds.size > 0 && openListPicker(what)) return;
    document.dispatchEvent(new CustomEvent('sift:thread-picker', { detail: { what } }));
  };
  const runThreadMail = (command: MailCommand, overrides?: { starOn?: boolean; direction?: 1 | -1 }) => {
    if (stale && useSelection.getState().selectedIds.size === 0) return;
    void runMailCommand(command, 'thread', overrides);
  };
  useKeymap(
    'thread',
    detail
      ? {
          back: () => {
            const v = useView.getState();
            if (v.paneLayout === 'off' && v.openThread != null) v.setOpenThread(null);
            else useSelection.getState().clearKeepFocus();
          },
          archive: () => runThreadMail('archive'),
          done: () => void markDone('thread'),
          trash: () => runThreadMail('trash'),
          spam: () => runThreadMail('spam'),
          star: () => runThreadMail('star', { starOn: !detail.messages.some((m) => m.isStarred) }),
          markUnread: () => runThreadMail('markUnread'),
          markRead: () => runThreadMail('markRead'),
          snooze: () => pick('snooze'),
          mute: () => !stale && toggleMute('thread', !!detail.muted),
          find: () => setFindOpen(true),
          summarize: () => toggleSummary(),
          person: () => showPerson(),
          label: () => pick('label'),
          move: () => pick('move'),
          reply: () => {
            if (!replyContext) return;
            reply('reply');
          },
          draftReply: () => {
            if (replyContext && aiName) reply('reply', { write: '' });
          },
          useReply1: () => choose(0),
          useReply2: () => choose(1),
          useReply3: () => choose(2),
          replyAll: () => {
            reply('reply_all');
          },
          forward: () => {
            if (!replyContext) return;
            onReply('forward', replyContext);
          },
          nextMsg: () => {
            if (stale) return;
            stepMessage(1);
          },
          prevMsg: () => {
            if (stale) return;
            stepMessage(-1);
          },
          toggleMsg: () => {
            if (stale) return;
            toggleMessage();
          },
          archiveNext: () => {
            runThreadMail('archive', { direction: 1 });
          },
          archivePrev: () => {
            runThreadMail('archive', { direction: -1 });
          },
        }
      : {},
  );

  useEffect(() => {
    const h = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      // An open menu/popover/dialog owns this Escape (P9.5); without this the
      // key would clear the reader selection *and* dismiss that surface.
      if (hasBlockingSurface()) return;
      const t = e.target as HTMLElement | null;
      if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.isContentEditable)) return;
      const v = useView.getState();
      // Full-width reader: App backs out to the list.
      if (v.paneLayout === 'off' && v.openThread != null) return;
      useSelection.getState().clearKeepFocus();
    };
    window.addEventListener('keydown', h);
    return () => window.removeEventListener('keydown', h);
  }, []);

  const selected = useSelection((s) => s.selectedIds);
  const windowStart = detail ? Math.max(0, detail.messages.length - visibleCount) : 0;

  /**
   * The conversation's reminder (P8.2), if it has one. Reminders are keyed by
   * `(account, thread)`, so every message menu in a conversation edits the same
   * row — which is what "leave this conversation in place" means.
   */
  const reminder: ReminderRow | null = detail
    ? (reminderRows.find((r) => r.accountId === detail.accountId && r.threadId === detail.id) ?? null)
    : null;
  const refreshRemindersNow = () => void refreshReminders();

  const copyValue = (value: string, what: string) => {
    if (!value) return;
    navigator.clipboard
      .writeText(value)
      .then(() => toast.success(`${what} copied`))
      .catch(() => toast.error('The clipboard is unavailable'));
  };

  /** The body the reader already has for this message, cached or in state. */
  const bodyFor = (messageId: string): MessageBody | undefined =>
    detail ? (bodies[messageId]?.body ?? cacheGet(detail.accountId, messageId) ?? undefined) : undefined;

  const addrText = (a: Address) => (a.n ? `${a.n} <${a.e}>` : a.e);

  /**
   * The per-message menu (P8.2/P8.5/P9.3). Message-level operations live on the
   * message they apply to; a conversation-wide action is never assumed from a
   * single message's row.
   */
  const messageMenuItems = (m: MessageMeta): MenuItem[] => {
    if (!detail) return [];
    const accountId = detail.accountId;
    const context = { accountId, threadId: detail.id, messageId: m.id };
    return [
      { label: 'Reply', action: () => onReply('reply', context) },
      { label: 'Forward', action: () => onReply('forward', context) },
      ...(aiName
        ? [
            {
              label: translated[m.id] ? 'Show original' : `Translate to ${ownLanguage()}`,
              action: () => setTranslated((t) => ({ ...t, [m.id]: !t[m.id] })),
            },
          ]
        : []),
      {
        label: reminder ? `Reminder: ${formatInZone(reminder.remindAt, timezoneName())}` : 'Remind me…',
        action: () => setUtility({ kind: 'reminder', messageId: m.id }),
      },
      { label: 'Copy address', action: () => copyValue(m.from.e, 'Address') },
      { label: 'Copy subject', action: () => copyValue(decodeRfc2047(detail.subject), 'Subject') },
      { label: 'View source', action: () => setUtility({ kind: 'source', messageId: m.id }) },
      saveEmlMenuItem({ accountId, messageId: m.id }),
      { label: 'Print…', action: () => setUtility({ kind: 'print', messageId: m.id }) },
    ];
  };
  const visibleMessages = detail ? detail.messages.slice(windowStart) : [];
  const olderCount = detail ? windowStart : 0;
  // Mailbox state is already shown by the view and the star button.
  const chips = (detail?.labelIds ?? []).filter(
    (l) => !['INBOX', 'UNREAD', 'STARRED', 'SENT', 'DRAFT', 'IMPORTANT'].includes(l),
  );
  if (selected.size > 1)
    return (
      <Suspense fallback={null}>
        <BulkPane />
      </Suspense>
    );
  if (!openThread)
    return (
      <Suspense fallback={null}>
        <Today />
      </Suspense>
    );
  if (isOnTheWay(openThread.threadId)) return <OnTheWayReader threadId={openThread.threadId} />;
  if (!detail) {
    return (
      <div style={{ flex: 1, padding: 16 }}>
        <Spinner />
      </div>
    );
  }

  return (
    <div
      style={{
        flex: 1,
        display: 'flex',
        flexDirection: 'column',
        minWidth: 0,
        minHeight: 0,
        // The find bar is absolutely positioned over the reader (P9.3).
        position: 'relative',
      }}
    >
      <header className="sift-reader-head">
        <div>
          <h1>{decodeRfc2047(detail.subject) || '(No subject)'}</h1>
          {aiName && !summaryOpen && detail.messages.length > 2 && (
            <button className="sift-text-btn" title={withShortcut('Summarize', 'm')} onClick={toggleSummary}>
              Summarize
            </button>
          )}
          <HeaderActions
            detail={detail}
            onReply={(mode) => (mode === 'forward' ? onReply(mode, replyContext!) : reply(mode as 'reply'))}
          />
        </div>
        {chips.length > 0 && (
          <div>
            {chips.map((l) => (
              <LabelChip key={l} accountId={detail.accountId} id={l} />
            ))}
          </div>
        )}
        {detail.muted && (
          <Suspense fallback={null}>
            <MutedNote thread={detail} />
          </Suspense>
        )}
        <InTab thread={detail} />
        <DidByRules thread={detail} />
      </header>
      <div className="sift-reader-body">
        {summaryOpen && aiName && <Summary thread={detail} onClose={() => setSummaryFor('')} />}
        {/* Older messages are collapsed behind one explicit page control
            (P9.2): opening a 200-message conversation must not create 200
            message rows, bodies or fetches. */}
        {olderCount > 0 && (
          <div style={{ display: 'flex', justifyContent: 'center', marginBottom: 12 }}>
            <button className="sift-chip-btn" onClick={() => setVisibleCount((v) => v + MESSAGE_PAGE)}>
              Show earlier ({olderCount})
            </button>
          </div>
        )}
        {visibleMessages.map((m, offset) => {
          const i = windowStart + offset;
          const open = !!expanded[m.id];
          const entry = bodies[m.id];
          const body = entry?.body ?? cacheGet(detail.accountId, m.id);
          return (
            <div
              key={m.id}
              className="sift-message"
              data-open={open || undefined}
              data-focused={(stepping && focusMsg === i) || undefined}
            >
              <div className="sift-message-top">
                {open && !isMine(m.from.e) ? (
                  <div className="sift-message-head">
                    <PersonName address={m.from} accountId={detail.accountId} messageId={m.id} face={m.face}>
                      <Avatar email={m.from.e} name={m.from.n} size={32} face={m.face} />
                      <span>{m.from.n ?? m.from.e}</span>
                    </PersonName>
                    <button
                      className="sift-message-fold"
                      onClick={() => toggleAt(i, m.id)}
                      aria-expanded
                      aria-label={`Collapse the message from ${m.from.n ?? m.from.e}, ${formatMessageDate(m.internalDate)}`}
                      data-testid={`msg-${m.id}`}
                    >
                      <MessageTime at={m.internalDate} />
                    </button>
                  </div>
                ) : (
                  <button
                    className="sift-message-head"
                    onClick={() => toggleAt(i, m.id)}
                    aria-expanded={open}
                    data-testid={`msg-${m.id}`}
                  >
                    <Avatar email={m.from.e} name={m.from.n} size={32} face={m.face} />
                    <span className="sift-message-from" data-unread={m.isUnread || undefined}>
                      <span>{m.from.n ?? m.from.e}</span>
                      {!open && <small>{m.snippet}</small>}
                    </span>
                    <MessageTime at={m.internalDate} />
                  </button>
                )}
                {open && (
                  <Menu
                    trigger={
                      <button
                        className="sift-tool"
                        data-testid={`message-actions-${m.id}`}
                        aria-label={`More actions for the message from ${m.from.n ?? m.from.e}`}
                      >
                        <MoreHorizontal size={16} />
                      </button>
                    }
                    items={messageMenuItems(m)}
                  />
                )}
              </div>
              {open && (
                <div className="sift-message-body">
                  <MessageMetaBar accountId={detail.accountId} m={m} />
                  <Cards accountId={detail.accountId} messageId={m.id} cards={cards} />
                  {/* With the body come the parts an invitation is in. */}
                  {body?.state === 'ready' && (
                    <Suspense fallback={null}>
                      <InvitationCard accountId={detail.accountId} messageId={m.id} />
                    </Suspense>
                  )}
                  {m.hasAttachments && (
                    <AttachmentStrip
                      accountId={detail.accountId}
                      messageId={m.id}
                      attachments={m.attachments}
                    />
                  )}
                  {/* A body is only ever rendered as content in the terminal
                      `ready` state (P9.2): a retryable failure shows an
                      explicit retry surface, never provider text dressed up as
                      the message. */}
                  {body?.state === 'ready' && (
                    <PrivacyBar
                      body={body}
                      sender={m.from.e}
                      onAllow={(remember) => allowRemote(m.id, remember)}
                    />
                  )}
                  {translated[m.id] && (
                    <Translation
                      accountId={detail.accountId}
                      messageId={m.id}
                      onClose={() => setTranslated((t) => ({ ...t, [m.id]: false }))}
                    />
                  )}
                  {translated[m.id] ? null : body?.state === 'ready' ? (
                    body.html ? (
                      <MailFrame
                        messageId={m.id}
                        html={body.html}
                        allowed={body.remoteImagesAllowed}
                        darkSafe={body.darkSafe}
                      />
                    ) : (
                      <pre
                        style={{
                          whiteSpace: 'pre-wrap',
                          fontFamily: 'var(--font-ui)',
                          fontSize: 14,
                          color: 'var(--fg)',
                        }}
                      >
                        {body.text || 'No content'}
                      </pre>
                    )
                  ) : entry?.settled ? (
                    <BodyError message={body?.text} onRetry={() => retryBody(m.id)} />
                  ) : (
                    <BodySkeleton />
                  )}
                </div>
              )}
            </div>
          );
        })}
        {justSent
          .filter((r) => r.accountId === detail.accountId && r.threadId === detail.id)
          .map((r) => (
            <OnTheWayMessage key={r.localId} row={r} />
          ))}
        <ThreadDrafts accountId={detail.accountId} threadId={detail.id} inGmail={detail.drafts} />
        {detail.messages.length > 0 && (
          <div className="sift-reply-bar">
            <Button onClick={() => reply('reply')}>
              <Reply size={15} /> Reply
            </Button>
            <Button onClick={() => reply('reply_all')}>
              <ReplyAll size={15} /> Reply all
            </Button>
            <Button onClick={() => replyContext && onReply('forward', replyContext)}>
              <Forward size={15} /> Forward
            </Button>
          </div>
        )}
        <ReplyChoices
          thread={detail}
          replies={readyReplies}
          onChoose={(r) => choose(readyReplies.indexOf(r))}
        />
      </div>
      <Suspense fallback={null}>
        <FindBar open={findOpen} onClose={() => setFindOpen(false)} />
      </Suspense>
      <Suspense fallback={null}>
        {utility?.kind === 'source' && (
          <ViewSourceDialog
            open
            onClose={() => setUtility(null)}
            accountId={detail.accountId}
            messageId={utility.messageId}
            subject={decodeRfc2047(detail.subject)}
          />
        )}
        {utility?.kind === 'print' &&
          (() => {
            const m = detail.messages.find((x) => x.id === utility.messageId);
            if (!m) return null;
            const body = bodyFor(m.id);
            return (
              <PrintDialog
                open
                onClose={() => setUtility(null)}
                subject={decodeRfc2047(detail.subject)}
                from={addrText(m.from)}
                to={m.to.map(addrText).join(', ')}
                cc={m.cc.map(addrText)}
                date={m.internalDate}
                html={body?.html}
                text={body?.text}
              />
            );
          })()}
      </Suspense>
      {utility?.kind === 'reminder' && (
        <Suspense fallback={null}>
          <ReminderDialog
            target={{ accountId: detail.accountId, threadId: detail.id }}
            subject={decodeRfc2047(detail.subject)}
            existing={reminder}
            onClose={() => setUtility(null)}
            onSaved={() => {
              setUtility(null);
              refreshRemindersNow();
            }}
          />
        </Suspense>
      )}
    </div>
  );
}

/** A conversation with its drafts apart: nobody has sent those. */
type Conversation = ThreadDetail & { drafts: MessageMeta[] };
const apart = (d: ThreadDetail): Conversation => ({
  ...d,
  messages: d.messages.filter((m) => !m.isDraft),
  drafts: d.messages.filter((m) => m.isDraft),
});

function HeaderActions({ detail, onReply }: { detail: ThreadDetail; onReply: (mode: string) => void }) {
  const customActions = useSettings((s) => s.settings.customActions);
  const moveToTab = useMoveToTab(detail);
  const keymap = useKeymapStore((s) => s.keymap);
  const { accountId, id: threadId } = detail;
  const starred = detail.messages.some((m) => m.isStarred);
  const unread = detail.messages.some((m) => m.isUnread);
  const [labels, setLabels] = useState<Label[]>([]);
  const [labelOpen, setLabelOpen] = useState(false);
  const [snoozeOpen, setSnoozeOpen] = useState(false);
  const [pickerMode, setPickerMode] = useState<'label' | 'move'>('label');
  const doneKey = useKeymapStore((s) => s.keymap['list:done']?.[0]);
  useEffect(() => {
    api
      .labels_list(accountId)
      .then((ls) => {
        setLabels(ls);
        useLabels.getState().apply(accountId, ls);
      })
      .catch(() => {});
  }, [accountId]);
  // Bridge for thread-scope keyboard (h/l/v) handled in ThreadView.
  useEffect(() => {
    const h = (e: Event) => {
      const what = (e as CustomEvent).detail?.what as 'snooze' | 'label' | 'move' | undefined;
      if (what === 'snooze') setSnoozeOpen(true);
      else if (what === 'label' || what === 'move') {
        setPickerMode(what);
        setLabelOpen(true);
      }
    };
    document.addEventListener('sift:thread-picker', h as EventListener);
    return () => document.removeEventListener('sift:thread-picker', h as EventListener);
  }, []);
  const remove = (kind: 'archive' | 'trash') => {
    advanceFrom(kind, [{ accountId, threadIds: [threadId] }]);
    void dispatchAction({ accountId, threadIds: [threadId], action: { kind } });
  };
  const copyLink = () => {
    try {
      void navigator.clipboard.writeText(`https://mail.google.com/mail/u/0/#all/${threadId}`);
    } catch {
      /* clipboard unavailable */
    }
  };
  return (
    <div className="sift-reader-tools">
      <IconButton
        size="sm"
        tip={starred ? 'Unstar (s)' : 'Star (s)'}
        onClick={() =>
          void dispatchAction({
            accountId,
            threadIds: [threadId],
            action: { kind: 'star', on: !starred },
          })
        }
      >
        <Star
          size={16}
          fill={starred ? 'var(--star)' : 'none'}
          color={starred ? 'var(--star)' : 'currentColor'}
        />
      </IconButton>
      <IconButton size="sm" tip="Archive (e)" onClick={() => remove('archive')}>
        <Archive size={16} />
      </IconButton>
      <IconButton size="sm" tip="Trash (#)" onClick={() => remove('trash')}>
        <Trash2 size={16} />
      </IconButton>
      <SnoozeButton
        accountId={accountId}
        threadIds={[threadId]}
        open={snoozeOpen}
        onOpenChange={setSnoozeOpen}
        trigger={
          <button className="sift-tool" title="Snooze (h)" aria-label="Snooze" data-testid="thread-snooze">
            <Clock size={16} />
          </button>
        }
      />
      <Popover
        open={labelOpen}
        onOpenChange={setLabelOpen}
        trigger={
          <button className="sift-tool" title="Label (l) / Move (v)" aria-label="Label or move">
            <Tag size={16} />
          </button>
        }
      >
        <LabelPicker
          labels={labels}
          selected={detail.messages.map((m) => m.labelIds)}
          accountId={accountId}
          threadIds={[threadId]}
          mode={pickerMode}
          onDone={() => setLabelOpen(false)}
        />
      </Popover>
      <Menu
        trigger={
          <button className="sift-tool" title="More actions" aria-label="More actions">
            <MoreHorizontal size={16} />
          </button>
        }
        items={[
          { label: 'Reply', hint: 'r', action: () => onReply('reply') },
          { label: 'Reply all', hint: 'a', action: () => onReply('reply_all') },
          { label: 'Forward', hint: 'f', action: () => onReply('forward') },
          ...(canBeDone(detail)
            ? [{ label: 'Mark as done', hint: doneKey, action: () => void markDone('thread') }]
            : []),
          // Not-junk and untrash are only offered where they mean something
          // (P8.5): a control that cannot apply to this conversation is absent
          // rather than present and inert.
          ...(detail.labelIds.includes('SPAM')
            ? [
                {
                  label: 'Not junk',
                  action: () =>
                    void dispatchAction({
                      accountId,
                      threadIds: [threadId],
                      action: { kind: 'unspam' as const },
                    }),
                },
              ]
            : []),
          ...(detail.labelIds.includes('TRASH')
            ? [
                {
                  label: 'Move to Inbox',
                  action: () =>
                    void dispatchAction({
                      accountId,
                      threadIds: [threadId],
                      action: { kind: 'untrash' as const },
                    }),
                },
              ]
            : []),
          ...readActions(customActions).map((a) => ({
            label: a.name,
            hint: keymap[keyId(a.id)]?.[0],
            action: () => runOwnAction(a, [{ accountId, threadIds: [threadId] }]),
          })),
          {
            label: 'Move to…',
            hint: 'v',
            action: () => {
              setPickerMode('move');
              setLabelOpen(true);
            },
          },
          ...moveToTab,
          {
            label: detail.muted ? 'Unmute' : 'Mute',
            hint: keymap['list:mute']?.[0],
            action: () => toggleMute('thread', !!detail.muted, [{ accountId, threadIds: [threadId] }]),
          },
          {
            label: unread ? 'Mark as read' : 'Mark as unread',
            hint: '⇧i',
            action: () =>
              void dispatchAction({
                accountId,
                threadIds: [threadId],
                action: { kind: 'read', on: !unread },
              }),
          },
          { label: 'Copy Gmail link', action: copyLink },
        ]}
      />
    </div>
  );
}

function MessageTime({ at }: { at: number }) {
  return (
    <time className="num" dateTime={new Date(at).toISOString()}>
      {formatMessageDate(at)}
    </time>
  );
}

/** The recipients that are named without opening the details. */
const shownRecipients = (m: MessageMeta): Address[] => m.to.slice(0, 2);

function MessageMetaBar({ accountId, m }: { accountId: string; m: ThreadDetail['messages'][number] }) {
  const [open, setOpen] = useState(false);
  // Show the exact address in the summary (not "me"), so it is obvious which
  // identity a message was sent to when several accounts are in play.
  const short = (a: Address) => a.e;
  const full = (a: Address) => (a.n?.trim() ? `${a.n.trim()} <${a.e}>` : a.e);
  const summarize = (list: string[]) =>
    list.length <= 2 ? list.join(', ') : `${list.slice(0, 2).join(', ')} +${list.length - 2}`;

  const to = m.to.length ? m.to.map(short) : ['me'];
  const cc = m.cc.map(short);
  const rows: [string, string][] = [['From', full(m.from) || m.from.e]];
  rows.push(['To', m.to.map(full).join(', ') || 'me']);
  if (m.cc.length) rows.push(['Cc', m.cc.map(full).join(', ')]);
  if (m.bcc.length) rows.push(['Bcc', m.bcc.map(full).join(', ')]);
  if (m.replyTo) rows.push(['Reply-to', m.replyTo]);
  rows.push(['Date', new Date(m.internalDate).toLocaleString()]);

  return (
    <div style={{ margin: '0 0 12px', fontSize: 12, color: 'var(--fg-3)' }}>
      <div style={{ display: 'flex', gap: 6, alignItems: 'center', flexWrap: 'wrap' }}>
        <span>
          to{' '}
          {isMine(m.from.e) && m.to.length > 0 ? (
            <>
              {shownRecipients(m).map((a, i) => (
                <Fragment key={a.e}>
                  {i > 0 && ', '}
                  {isMine(a.e) ? (
                    a.e
                  ) : (
                    <PersonName address={a} accountId={accountId} messageId={m.id}>
                      <span>{a.e}</span>
                    </PersonName>
                  )}
                </Fragment>
              ))}
              {m.to.length > 2 && ` +${m.to.length - 2}`}
            </>
          ) : (
            summarize(to)
          )}
        </span>
        {cc.length > 0 && <span>· cc {summarize(cc)}</span>}
        {m.listUnsubscribe && <UnsubPill accountId={accountId} messageId={m.id} />}
        <button
          onClick={() => setOpen((v) => !v)}
          aria-expanded={open}
          style={{
            marginLeft: 'auto',
            background: 'none',
            border: 'none',
            color: 'var(--fg-3)',
            cursor: 'pointer',
            fontSize: 11.5,
            padding: 0,
          }}
        >
          {open ? 'Hide details' : 'Details'}
        </button>
      </div>
      {open && (
        <div
          style={{
            marginTop: 8,
            display: 'grid',
            gridTemplateColumns: 'auto minmax(0, 1fr)',
            gap: '3px 12px',
            maxWidth: 640,
            lineHeight: 1.5,
          }}
        >
          {rows.map(([k, v]) => (
            <Fragment key={k}>
              <span style={{ color: 'var(--fg-3)' }}>{k}</span>
              <span style={{ color: 'var(--fg-2)', overflowWrap: 'anywhere' }}>{v}</span>
            </Fragment>
          ))}
        </div>
      )}
    </div>
  );
}

/** What Sift held back from this message, and how to load it. */
function PrivacyBar({
  body,
  sender,
  onAllow,
}: {
  body: MessageBody;
  sender: string;
  onAllow: (rememberSender: boolean) => void;
}) {
  // The pixels are counted apart, so they never offer "load images" by themselves.
  const images = body.remoteImagesAllowed ? 0 : body.remoteImageCount - body.trackerCount;
  const trackers = body.trackerCount;
  if (images <= 0 && trackers <= 0) return null;
  return (
    <div className="sift-privacy-bar">
      <span>
        {images > 0 && 'Images are not loaded. '}
        {trackers > 0 && `${trackers} tracking pixel${trackers === 1 ? '' : 's'} found.`}
      </span>
      {images > 0 && body.remoteContentMode === 'ask' && (
        <>
          <button onClick={() => onAllow(false)}>Load images</button>
          <button onClick={() => onAllow(true)} title={`Always load images from ${sender}`}>
            Always from this sender
          </button>
        </>
      )}
    </div>
  );
}

function UnsubPill({ accountId, messageId }: { accountId: string; messageId: string }) {
  const [state, setState] = useState<'idle' | 'busy' | 'done'>('idle');
  const run = async () => {
    setState('busy');
    setState((await unsubscribe(accountId, messageId)) ? 'done' : 'idle');
  };
  return (
    <button className="sift-pill" disabled={state !== 'idle'} onClick={() => void run()}>
      {state === 'done' ? 'Unsubscribed' : state === 'busy' ? 'Unsubscribing…' : 'Unsubscribe'}
    </button>
  );
}

/**
 * Explicit retry surface for a message body (P9.2). The provider's own wording
 * may appear *here*, labelled as a failure; it is never rendered as the body.
 */
function BodyError({ message, onRetry }: { message?: string; onRetry: () => void }) {
  return (
    <div
      role="alert"
      style={{
        display: 'flex',
        alignItems: 'center',
        gap: 8,
        padding: '8px 0',
        fontSize: 13,
        color: 'var(--fg-2)',
      }}
    >
      <span style={{ flex: 1, minWidth: 0 }}>
        Couldn’t load this message.
        {message ? (
          <span
            style={{
              display: 'block',
              marginTop: 2,
              color: 'var(--fg-3)',
              fontSize: 12,
              overflowWrap: 'anywhere',
            }}
          >
            {message}
          </span>
        ) : null}
      </span>
      <Button size="sm" variant="ghost" onClick={onRetry}>
        Retry
      </Button>
    </div>
  );
}

function BodySkeleton() {
  const [show, setShow] = useState(false);
  useEffect(() => {
    const t = setTimeout(() => setShow(true), 120);
    return () => clearTimeout(t);
  }, []);
  const ref = useRef(0);
  void ref;
  const cb = useCallback(() => {}, []);
  void cb;
  if (!show) return null;
  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 6, padding: '8px 0' }}>
      <div style={{ height: 12, background: 'var(--n2)', borderRadius: 4 }} />
      <div style={{ height: 12, background: 'var(--n2)', borderRadius: 4, width: '80%' }} />
      <div style={{ height: 12, background: 'var(--n2)', borderRadius: 4, width: '60%' }} />
    </div>
  );
}
