/** A stand-in for tabs described in words: the same few conversations fit, whatever the words are. */
import type { InboxTab, ThreadDetail } from '../../src/app/ipc/types';
import type { AiStatus } from '../../src/features/ai/ipc';
import type { Looked, SortingStatus } from '../../src/features/tabs/ipc';
import { emit } from './bus';
import type { FixtureDb, FixtureThread } from './dataset';

/** What “Bills to pay, and what needs my signature” finds in the demo mailbox. The last one is wrong. */
const FITS: Record<string, string> = {
  'w-invoice': '€1,840 due on Friday',
  'w-contract': 'waits for your signature this week',
  'h-receipt': '€38.40 for pots and soil',
};
const TRIED = 40;

interface Row {
  tabId: string | null;
  reason: string;
  byUser: boolean;
}
interface Saved {
  rows: Record<string, Row>;
  with: SortingStatus['with'];
}
type Target = { accountId: string; threadId: string };

let failing: string | null = null;
let used = 0;
let paused: string | null = null;
let said: Looked[] = [];

export function sortingInbox(
  database: () => FixtureDb,
  inInbox: (t: FixtureThread) => boolean,
  tabs: { get: () => InboxTab[]; set: (tabs: InboxTab[]) => void },
  ai: () => AiStatus,
) {
  const saved: Saved = JSON.parse(localStorage.getItem('fixture:sorted') ?? '{"rows":{},"with":null}');
  const keep = () => localStorage.setItem('fixture:sorted', JSON.stringify(saved));
  const key = (t: Target) => `${t.accountId}:${t.threadId}`;
  const target = (t: FixtureThread): Target => ({ accountId: t.accountId, threadId: t.id });
  const status = (): SortingStatus => ({
    used,
    limit: 500,
    paused,
    with: saved.with,
    agreed: ai().provider != null && ai().provider === saved.with,
  });
  const show = (t?: Target) =>
    emit('store:threads', { account_id: t?.accountId ?? '', thread_ids: t ? [t.threadId] : [] });
  const fits = (t: FixtureThread): string | undefined =>
    FITS[t.id] ?? (/to pay|to sign/i.test(t.subject) ? 'asks for a payment' : undefined);

  return {
    /** Where a conversation is, by the user or the AI. */
    row: (t: FixtureThread): Row | undefined => saved.rows[key(target(t))],
    detail: (t: FixtureThread, shownIn: string): Pick<ThreadDetail, 'inTab'> => {
      const row = saved.rows[key(target(t))];
      const tab = tabs.get().find((x) => x.id === shownIn && x.words != null);
      if (!row || !tab || !inInbox(t)) return {};
      return { inTab: { tabId: tab.id, name: tab.name, reason: row.reason, byUser: row.byUser } };
    },
    /** New mail came in. */
    arrived: (t: FixtureThread) =>
      window.setTimeout(() => {
        const tab = tabs.get().find((x) => x.words != null);
        if (!tab || !status().agreed) return;
        if (failing) paused = failing;
        else {
          used += 1;
          const reason = fits(t);
          saved.rows[key(target(t))] = { tabId: reason ? tab.id : null, reason: reason ?? '', byUser: false };
          keep();
          show(target(t));
        }
        emit('sorting:changed', null);
      }, 300),
    commands: {
      sorting_status: status,
      sorting_agree: () => {
        saved.with = ai().provider;
        keep();
        return status();
      },
      sorting_retry: () => {
        paused = null;
        return status();
      },
      sorting_try: async (args: Record<string, unknown>): Promise<Looked[]> => {
        said = args.said as Looked[];
        await new Promise((r) => setTimeout(r, 150));
        if (failing) throw { code: 'ai_failed', message: failing, retryable: true };
        return database()
          .threads.filter((t) => inInbox(t) && !ai().excludedAccounts.includes(t.accountId))
          .sort((a, b) => b.lastMessageAt - a.lastMessageAt)
          .slice(0, TRIED)
          .map((t) => {
            const known = said.find((l) => key(l) === key(target(t)));
            if (known) return known;
            used += 1;
            return {
              ...target(t),
              messageId: `${t.id}-m`,
              from: t.participants[0]?.n ?? t.participants[0]?.e ?? '',
              subject: t.subject,
              at: t.lastMessageAt,
              belongs: fits(t) !== undefined,
              reason: fits(t) ?? '',
              byUser: false,
            };
          });
      },
      sorting_save: (args: Record<string, unknown>) => {
        const tab = args.tab as InboxTab;
        const all = tabs.get();
        const next = all.some((t) => t.id === tab.id)
          ? all.map((t) => (t.id === tab.id ? tab : t))
          : [...all, tab];
        if (!tab.name.trim() || !tab.words?.trim())
          throw { code: 'tab_invalid', message: 'Give the tab a name.', retryable: false };
        tabs.set(next);
        saved.with = ai().provider;
        for (const l of args.looked as Looked[]) {
          if (l.belongs) saved.rows[key(l)] = { tabId: tab.id, reason: l.reason, byUser: l.byUser };
        }
        keep();
        show();
        return next;
      },
      sorting_move: (args: Record<string, unknown>) => {
        const t = args.target as Target;
        const before = saved.rows[key(t)] ?? null;
        saved.rows[key(t)] = { tabId: args.tab as string | null, reason: '', byUser: true };
        keep();
        show(t);
        return before;
      },
      sorting_undo: (args: Record<string, unknown>) => {
        const t = args.target as Target;
        if (args.before) saved.rows[key(t)] = args.before as Row;
        else delete saved.rows[key(t)];
        keep();
        show(t);
        return null;
      },
    },
  };
}

export const sortingControl = {
  /** From now on sorting fails with this sentence; `null` ends that. */
  fail: (message: string | null) => {
    failing = message;
  },
  /** What the user had said when it was tried last. */
  said: () => said.filter((l) => l.byUser).map((l) => ({ id: l.threadId, belongs: l.belongs })),
};
