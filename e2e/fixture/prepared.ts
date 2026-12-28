/** A stand-in for the prepared inbox: fixed lines, kept for the newest message like the real ones. */
import type { ThreadDetail, ThreadRow } from '../../src/app/ipc/types';
import type { AiFact, AiSource, AiStatus } from '../../src/features/ai/ipc';
import { dayKey } from '../../src/features/calendar/days';
import { emit } from './bus';
import { FIXED_NOW, type FixtureDb, type FixtureMessage, type FixtureThread } from './dataset';

type Replies = NonNullable<ThreadDetail['prepared']>['replies'];
interface Said {
  line: string;
  needs: 'reply' | 'action' | 'nothing';
  replies?: Replies;
}
type Entry = Said & { messageId: string; done?: boolean };

/** Claude’s own words about the demo mailbox, from `judge_prompts` in ai/tasks/tests/prepare_inbox.rs. */
const DEMO: Record<string, Said> = {
  'w-offsite': {
    needs: 'reply',
    line: 'Confirm €12,000 budget and send guest list before Friday',
    replies: [
      {
        label: 'Budget confirmed',
        text: 'Hi Priya,\n\nThe €12,000 budget is fine, please go ahead with the deposit. I’ll send my guest list by [date].\n\nNora',
      },
      {
        label: 'Need to check budget',
        text: 'Hi Priya,\n\nI need to check the €12,000 first. I’ll confirm by [date], before Friday.\n\nNora',
      },
      {
        label: 'Ask about the extra cost',
        text: 'Hi Priya,\n\nCan we keep it closer to €10,000? What does the extra room and pickup add exactly?\n\nNora',
      },
    ],
  },
  'w-contract': { needs: 'action', line: 'Countersign the signed contract this week, start 2 March' },
  'w-invite': { needs: 'action', line: 'Rooms, food and station drive to go through' },
  'w-review': {
    needs: 'reply',
    line: 'Three screen changes; is Thursday at three still good?',
    replies: [
      {
        label: 'Thursday works',
        text: 'Hi Mei,\n\nThanks for the notes. Thursday at three still works for me.\n\nNora',
      },
      {
        label: 'Suggest another time',
        text: 'Hi Mei,\n\nThanks for the notes. Thursday at three doesn’t work for me, could we do [day and time]?\n\nNora',
      },
    ],
  },
  'w-numbers': { needs: 'nothing', line: 'Totals add up; row 14 corrected to Brightline' },
  'w-kickoff': { needs: 'action', line: 'Kick-off moved a day later for their finance lead' },
  'h-mum': {
    needs: 'reply',
    line: 'Lunch at one on Sunday, fish soup, brother in town',
    replies: [
      { label: 'Yes, I’ll come', text: 'Hi Mum,\n\nYes, I’d love to come. See you Sunday at one.\n\nNora' },
      {
        label: 'Can’t make it',
        text: 'Hi Mum,\n\nI can’t make it on Sunday, sorry. Can we do another day this week?\n\nNora',
      },
    ],
  },
  'w-hiring': { needs: 'nothing', line: 'Ines Tuesday at ten, David Wednesday at two, small room' },
  'h-book': { needs: 'nothing', line: 'Moved to the 12th, same place, seven o’clock' },
  'w-invoice': { needs: 'action', line: '€1,840 due Friday' },
  'h-receipt': { needs: 'nothing', line: '€38.40 for two terracotta pots and soil' },
  'w-photos': { needs: 'nothing', line: 'Twelve photos picked, ferry at sunrise first' },
};
/** Where the answer to Samuel is from. */
const INVOICE: Omit<AiSource, 'n'> = {
  accountId: 'work',
  threadId: 'w-invoice',
  messageId: 'w-invoice-1',
  from: 'Print Works',
  subject: 'Invoice 2071 is due on Friday',
  at: FIXED_NOW - 27 * 3_600_000,
};
const fact = (text: string, sure = true): AiFact => ({
  text,
  sure,
  said: 'Invoice 2071 for €1,840.00 is due on Friday.',
  source: { n: 1, ...INVOICE },
});
/** Julia is what a rule is for, so it stands in no other list. */
DEMO['w-billing'] = { needs: 'nothing', line: 'Still needs the invoice for the booking screens' };
DEMO['w-costs'] = {
  needs: 'reply',
  line: 'What did Print Works charge, and when is it due?',
  replies: [
    {
      label: 'Give the figure',
      text: 'Hi Samuel,\n\nIt was €1,840 this time, invoice 2071, and it’s due on Friday.\n\nNora',
      facts: [fact('€1,840'), fact('2071'), fact('Friday')],
    },
    {
      label: 'Send him the invoice',
      text: 'Hi Samuel,\n\nI’ll forward you invoice 2071, it has everything.\n\nNora',
      facts: [fact('2071')],
    },
  ],
};
/** What the user said they would do, by conversation. `days` from today. */
const PROMISES: Record<string, { text: string; days: number | null }> = {
  'w-bio': { text: 'Send Leila three lines about the studio', days: 0 },
};
const kept = new Set<string>();

/** For the plain test mailbox, taking turns. */
const PLAIN: Said[] = [
  {
    needs: 'reply',
    line: 'Is Friday at three still fine?',
    replies: [
      { label: 'Friday works', text: 'Hi,\n\nFriday at three works for me.\n\nAda' },
      { label: 'Another day', text: 'Hi,\n\nFriday doesn’t work. Could we do [day]?\n\nAda' },
    ],
  },
  { needs: 'nothing', line: 'The photos from the weekend are online' },
  { needs: 'action', line: '€840 due on the 14th' },
];
const FOLLOW_UPS: Record<string, string> = {
  'w-shelves':
    'Hi Elin,\n\nCould you send me the quote for the oak shelves, and say when you could start? Then I can book the painter around it.\n\nNora',
};
const AT_FIRST = 25;

const said = new Map<string, Entry>();
const today: AiStatus['prepared'] = { used: 0, paused: null };
const DAY = 86_400_000;
let failing: string | null = null;
let turnedOnAt = 0;

const keyOf = (t: { accountId: string; id: string }) => `${t.accountId}:${t.id}`;

export const preparedToday = (): AiStatus['prepared'] => ({ ...today });

export function preparedInbox(
  database: () => FixtureDb,
  isPerson: (t: FixtureThread) => boolean,
  status: () => AiStatus,
) {
  const newest = (t: { accountId: string; id: string }): FixtureMessage | undefined =>
    database()
      .messages.filter((m) => m.accountId === t.accountId && m.threadId === t.id && !m.isDraft)
      .sort((a, b) => a.internalDate - b.internalDate)
      .at(-1);
  const fresh = (t: { accountId: string; id: string }): Entry | undefined => {
    const entry = said.get(keyOf(t));
    return entry && entry.messageId === newest(t)?.id ? entry : undefined;
  };
  const answered = (t: { accountId: string; id: string }): boolean =>
    database().outbox.some(
      (o) =>
        o.kind === 'send' &&
        o.accountId === t.accountId &&
        !['failed', 'cancelled'].includes(o.state) &&
        database().drafts.some((d) => d.localId === o.localId && d.threadId === t.id),
    );
  const waits = (t: { accountId: string; id: string }): boolean => {
    const entry = fresh(t);
    return !!entry && entry.needs !== 'nothing' && !entry.done && !answered(t);
  };
  const inInbox = (t: FixtureThread) => t.labelIds.includes('INBOX') && t.snoozedUntil === undefined;

  const prepare = (threads: FixtureThread[]) => {
    if (failing) {
      today.paused = failing;
      emit('prepared:changed', null);
      return;
    }
    const { excludedAccounts, prepareLimit } = status();
    const batch = threads
      .filter((t) => inInbox(t) && isPerson(t) && !fresh(t) && !newest(t)?.isSentByMe)
      .filter((t) => !excludedAccounts.includes(t.accountId))
      .slice(0, prepareLimit - today.used);
    for (const t of batch) {
      const own = DEMO[t.id] ?? PLAIN[said.size % PLAIN.length];
      said.set(keyOf(t), { ...own, messageId: newest(t)!.id });
    }
    today.used += batch.length;
    for (const accountId of new Set(batch.map((t) => t.accountId))) {
      const ids = batch.filter((t) => t.accountId === accountId).map((t) => t.id);
      emit('store:threads', { account_id: accountId, thread_ids: ids });
    }
    emit('prepared:changed', null);
  };
  const byDate = () => [...database().threads].sort((a, b) => b.lastMessageAt - a.lastMessageAt);
  const soon = (work: () => void) => window.setTimeout(() => status().prepareInbox && work(), 300);

  /** Longest first, then the user's own mail that nobody answered. */
  const waiting = (accountIds: string[]): ThreadRow[] => {
    const own = (t: FixtureThread) => {
      const last = newest(t);
      const age = Date.now() - (last?.internalDate ?? 0);
      const done = said.get(keyOf(t))?.messageId === last?.id && said.get(keyOf(t))?.done;
      return !!last?.isSentByMe && age > 3 * DAY && age < 21 * DAY && !done && !t.labelIds.includes('TRASH');
    };
    const mine = byDate()
      .reverse()
      .filter((t) => accountIds.includes(t.accountId));
    return [
      ...mine.filter((t) => inInbox(t) && waits(t)).map((t) => ({ ...t, ...rowParts(t) })),
      ...mine.filter(own).map((t) => ({ ...t, participants: newest(t)!.to, waiting: 'them' as const })),
    ];
  };
  const rowParts = (t: { accountId: string; id: string }): Pick<ThreadRow, 'line' | 'waiting'> => {
    const entry = fresh(t);
    return entry ? { line: entry.line, ...(waits(t) ? { waiting: 'you' as const } : {}) } : {};
  };

  return {
    rowParts,
    waiting,
    count: (accountIds: string[]) =>
      database().threads.filter((t) => accountIds.includes(t.accountId) && inInbox(t) && waits(t)).length,
    detail: (t: { accountId: string; id: string }): Pick<ThreadDetail, 'prepared'> => {
      const entry = fresh(t);
      return entry ? { prepared: { replies: entry.replies ?? [], waiting: waits(t) } } : {};
    },
    /** New mail came in. */
    arrived: () => soon(() => prepare(byDate().filter((t) => t.lastMessageAt > turnedOnAt))),
    /** The switch, or the accounts it may read, changed. */
    changed: (before: AiStatus) => {
      const now = status();
      if (!now.prepareInbox) said.clear();
      else if (!before.prepareInbox) {
        turnedOnAt = Date.now();
        soon(() =>
          prepare(
            byDate()
              .filter((t) => t.unreadCount > 0 && isPerson(t))
              .slice(0, AT_FIRST),
          ),
        );
      }
      for (const key of said.keys()) {
        if (now.excludedAccounts.includes(key.split(':')[0])) said.delete(key);
      }
      emit('store:threads', { account_id: '', thread_ids: [] });
    },
    /** As if it had been on for a while. */
    all: () => prepare(byDate()),
    commands: {
      prepared_done: (args: Record<string, unknown>) => {
        const done = args.done as boolean;
        for (const { accountId, threadId } of args.targets as { accountId: string; threadId: string }[]) {
          const t = { accountId, id: threadId };
          const entry = fresh(t) ?? { line: '', needs: 'nothing' as const, messageId: newest(t)!.id };
          if (entry.line || done) said.set(keyOf(t), { ...entry, done });
          else said.delete(keyOf(t));
          if (done) kept.add(threadId);
          else kept.delete(threadId);
          emit('store:threads', { account_id: accountId, thread_ids: [threadId] });
        }
        return null;
      },
      for_you: (args: Record<string, unknown>) => {
        const items = waiting(args.accountIds as string[]).flatMap((row) => {
          if (row.waiting === 'them') {
            const text = FOLLOW_UPS[row.id];
            if (!status().followUps || !text) return [];
            return { row, kind: 'followUp', replies: [{ label: 'Follow up', text }] };
          }
          const replies = fresh(row)?.replies ?? [];
          return { row, kind: replies.length ? 'answer' : 'do', replies };
        });
        const promised = database().threads.filter(
          (t) => PROMISES[t.id] && !kept.has(t.id) && newest(t)?.isSentByMe && status().promises,
        );
        const said = promised.map((t) => {
          const { text, days } = PROMISES[t.id];
          const due = days === null ? null : dayKey(new Date(Date.now() + days * DAY));
          const promise = { text, due, saidAt: newest(t)!.internalDate };
          return { row: t, kind: 'promise', replies: [], promise };
        });
        return { items: [...items, ...said], reading: 0 };
      },
      prepared_retry: () => {
        today.paused = null;
        soon(() => prepare(byDate().filter((t) => t.unreadCount > 0)));
        return { ...status(), prepared: preparedToday() };
      },
    },
  };
}

export const preparedControl = {
  /** From now on preparing fails with this sentence; `null` ends that. */
  fail: (message: string | null) => {
    failing = message;
  },
};
