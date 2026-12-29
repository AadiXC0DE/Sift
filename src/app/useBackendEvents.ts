import { useEffect } from 'react';
import { toast } from 'sonner';
import { useAccounts } from '../stores/accountsStore';
import { useOutbox } from '../stores/outboxStore';
import { useSync } from '../stores/syncStore';
import { useUi } from '../stores/uiStore';
import { useCalendar } from '../features/calendar/calendarStore';
import { useFaces, type FacesChange } from '../features/faces/store';
import { tellWhatGmailChanged } from '../features/addresses/news';
import { utilities } from '../features/mail-utilities/ipc';
import { useReminders } from '../features/reminders/remindersStore';
import { useScheduled } from '../features/send-later/scheduledStore';
import { api } from './ipc/commands';
import { on } from './ipc/events';
import type { ConnectivityState, SyncStatus } from './ipc/types';

/** Coming back to the window more often than this does not start another sync. */
const FOCUS_SYNC_INTERVAL_MS = 15_000;

const includedIds = (): string[] => {
  const { accounts, included } = useAccounts.getState();
  return accounts.filter((a) => included[a.id] !== false).map((a) => a.id);
};

/** Subscribe for the lifetime of an effect, tolerating a missing backend. */
function subscribe<T>(
  unsubs: (() => void)[],
  event: Parameters<typeof on>[0],
  handler: (p: T) => void,
): void {
  let cancelled = false;
  unsubs.push(() => {
    cancelled = true;
  });
  on<T>(event, handler)
    .then((off) => (cancelled ? off() : unsubs.push(off)))
    .catch(() => {});
}

interface OutboxEvent {
  account_id: string;
  pending: number;
  inflight?: number;
  failed?: number;
  uncertain?: number;
  summary?: { label: string; count: number }[];
}

/** Open the composer for a waiting `mailto:` link, once. */
async function takeMailto(): Promise<void> {
  if (!useAccounts.getState().accounts.length) return;
  const pending = await utilities.mailto_take().catch(() => null);
  if (!pending) return;
  // An open message is never replaced; the link opens after it.
  const { compose, composeSmall } = useUi.getState();
  if (compose && !composeSmall) {
    toast('Finish the open message first, then click the link again.');
    return;
  }
  useUi.getState().setCompose({ mode: 'new', prefill: pending });
}

/** Everything the shell learns from the Rust core without asking for it. */
export function useBackendEvents(): void {
  const accounts = useAccounts((s) => s.accounts);
  const included = useAccounts((s) => s.included);

  useEffect(() => {
    void useAccounts.getState().refresh();
    const unsubs: (() => void)[] = [];

    subscribe<SyncStatus>(unsubs, 'sync:state', (s) => {
      useSync.getState().setStatus(s);
      if (s.phase === 'done' || s.phase === 'error') void useAccounts.getState().refresh();
    });
    subscribe<OutboxEvent>(unsubs, 'outbox:state', (p) => {
      useSync.getState().setOutbox(p.account_id, {
        pending: p.pending,
        inflight: p.inflight ?? 0,
        failed: p.failed ?? 0,
        uncertain: p.uncertain ?? 0,
        summary: p.summary ?? [],
      });
      if (useOutbox.getState().open) void useOutbox.getState().refresh(includedIds());
      // A scheduled send is an outbox row, so it changes with the same event.
      void useScheduled.getState().refresh();
    });
    // Archived here, but trashed on the phone a moment before. Not a mistake,
    // and nothing to do about it.
    subscribe<{ count: number }>(unsubs, 'outbox:moved', ({ count }) =>
      toast(
        count === 1
          ? 'Somebody else moved this conversation first.'
          : `Somebody else moved ${count} of these conversations first.`,
      ),
    );
    // Reminders also move when a sync brings in a reply.
    subscribe(unsubs, 'store:threads', () => void useReminders.getState().refresh());
    subscribe<ConnectivityState>(unsubs, 'connectivity:state', (s) => useSync.getState().setConnectivity(s));

    subscribe(unsubs, 'calendar:changed', () => void useCalendar.getState().load());

    void useFaces.getState().load();
    subscribe<FacesChange>(unsubs, 'faces:changed', (change) => useFaces.getState().change(change));

    subscribe(unsubs, 'addresses:changed', () => void useAccounts.getState().refresh());

    // `mailto:` links wait in one slot until an account exists to send from.
    subscribe(unsubs, 'deep-link:mailto', () => void takeMailto());
    subscribe<{ message: string }>(unsubs, 'deep-link:rejected', (p) => toast.error(p.message));

    // The backend's evidence outlives the window, so its snapshot is
    // authoritative; `navigator.onLine` only says the host has a network.
    api
      .connectivity_state()
      .then((list) => useSync.getState().setConnectivityAll(list))
      .catch(() => {});
    const networkHint = () => void api.app_network_hint(navigator.onLine).catch(() => {});
    networkHint();

    let lastFocusSync = 0;
    const onFocus = () => {
      const now = Date.now();
      if (document.visibilityState === 'hidden' || now - lastFocusSync < FOCUS_SYNC_INTERVAL_MS) return;
      lastFocusSync = now;
      void api.sync_now().catch(() => {});
    };
    window.addEventListener('online', networkHint);
    window.addEventListener('offline', networkHint);
    window.addEventListener('focus', onFocus);
    document.addEventListener('visibilitychange', onFocus);

    requestAnimationFrame(() => {
      api.perf_mark('first-paint').catch(() => {});
      api.perf_mark('webview-loaded').catch(() => {});
    });
    return () => {
      unsubs.forEach((off) => off());
      window.removeEventListener('online', networkHint);
      window.removeEventListener('offline', networkHint);
      window.removeEventListener('focus', onFocus);
      document.removeEventListener('visibilitychange', onFocus);
    };
  }, []);

  useEffect(() => tellWhatGmailChanged(accounts), [accounts]);

  // The outbox stream only reports transitions, so a queue that was already
  // stuck before launch is read once per account set.
  useEffect(() => {
    void takeMailto();
    let cancelled = false;
    for (const id of includedIds()) {
      api
        .outbox_list({ accountIds: [id], limit: 1 })
        .then(({ counts }) => {
          if (cancelled) return;
          useSync.getState().setOutbox(id, {
            pending: counts.pending,
            inflight: counts.inflight,
            failed: counts.failed,
            uncertain: counts.uncertain,
            summary: [],
          });
        })
        .catch(() => {});
    }
    return () => {
      cancelled = true;
    };
  }, [accounts, included]);
}
