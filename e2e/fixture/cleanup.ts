/** A stand-in for the clean-up commands, over the mail of the fixture. */
import lists from '../../src-tauri/assets/demo-lists.json';
import type { InboxMail, Outcome, Sender, SenderRef } from '../../src/features/cleanup/ipc';
import { FIXED_NOW, type FixtureDb, type FixtureMessage } from './dataset';

const DAY = 86_400_000;

interface DemoList {
  id: string;
  account: string;
  from: string[];
  others?: string[][];
  list?: string[];
  leave?: string;
  subjects: string[];
  text: string;
  count: number;
  everyDays: number;
  newestDaysAgo: number;
  read: number;
  inbox: number;
  leftDaysAgo?: number;
}
const demoLists = lists as DemoList[];

/** The mail of `demo-lists.json`, as `cleanup/demo.rs` writes it. */
export function demoListMail(): FixtureMessage[] {
  return demoLists.flatMap((l) =>
    Array.from({ length: l.count }, (_, i): FixtureMessage => {
      const people = [l.from, ...(l.others ?? [])];
      const [n, e] = people[i % people.length];
      const isUnread = i + l.read < l.count;
      return {
        id: `${l.id}-${i}`,
        threadId: `t-${l.id}-${i}`,
        accountId: l.account,
        internalDate: FIXED_NOW - (l.newestDaysAgo + i * l.everyDays) * DAY,
        from: { n, e },
        to: l.list ? [{ n: l.list[0], e: l.list[1] }] : [],
        cc: [],
        bcc: [],
        subject: l.subjects[i % l.subjects.length],
        snippet: l.text,
        isUnread,
        isStarred: false,
        isDraft: false,
        isSentByMe: false,
        labelIds: [...(i < l.inbox ? ['INBOX'] : []), ...(isUnread ? ['UNREAD'] : [])],
        hasAttachments: false,
        attachments: [],
        bodyState: 'fetched',
        listUnsubscribe: l.leave
          ? { mailto: l.leave.slice(1, -1), oneClick: false }
          : { url: `https://${e.split('@')[1]}/leave`, oneClick: true },
        html: `<p>${l.text}</p>`,
        text: l.text,
      };
    }),
  );
}

const LEFT_KEY = 'sift-e2e-unsubscribed';
type Left = Record<string, number>;

function readLeft(): Left {
  const seeded = Object.fromEntries(
    demoLists
      .filter((l) => l.leftDaysAgo)
      .map((l) => [`${l.account}/${l.from[1]}`, FIXED_NOW - l.leftDaysAgo! * DAY]),
  );
  return JSON.parse(window.localStorage.getItem(LEFT_KEY) ?? 'null') ?? seeded;
}
function mark(ref: string, at: number | null): void {
  const left = readLeft();
  if (at) left[ref] = at;
  else delete left[ref];
  window.localStorage.setItem(LEFT_KEY, JSON.stringify(left));
}

const listOf = (m: FixtureMessage) => m.to.find((t) => t.e.includes('@lists.'));
const keyOf = (m: FixtureMessage): string => {
  const list = listOf(m);
  return list ? `list:${list.e}` : m.from.e.toLowerCase();
};
const ruleId = (key: string) => `cleanup-${key}`;

/** These answer in their own way; everybody else accepts one click. */
const ANSWERS: Record<string, (attempt: number) => Outcome> = {
  'events@plotline.example': () => ({ state: 'website', url: 'https://www.plotline.example/leave' }),
  'hello@typeweekly.example': () => ({
    state: 'website',
    url: 'https://typeweekly.example/leave',
    detail: 'It answered with error 410.',
  }),
  'hello@kettle.example': (attempt) =>
    attempt === 1
      ? { state: 'failed', detail: 'Not reached. Check your connection.', retry: true }
      : { state: 'done' },
};

export function cleanupCommands(database: () => FixtureDb): Record<string, (a: never) => unknown> {
  const attempts: Record<string, number> = {};
  const mailOf = (accountId: string) =>
    database().messages.filter((m) => m.accountId === accountId && m.listUnsubscribe);
  const message = (accountId: string, id: string) => {
    const found = mailOf(accountId).find((m) => m.id === id);
    if (!found) throw { code: 'not_found', message: 'sender of this message', retryable: false };
    return found;
  };

  const list = ({ accountIds }: { accountIds: string[] }): Sender[] => {
    const left = readLeft();
    const rows = accountIds.flatMap((accountId) =>
      [...new Set(mailOf(accountId).map(keyOf))].map((key): Sender => {
        const mail = mailOf(accountId).filter((m) => keyOf(m) === key);
        const newest = mail.reduce((a, b) => (b.internalDate > a.internalDate ? b : a));
        const recent = mail.filter((m) => m.internalDate >= FIXED_NOW - 90 * DAY);
        const at = left[`${accountId}/${key}`] ?? null;
        const address = listOf(newest)?.e ?? newest.from.e;
        return {
          accountId,
          key,
          address,
          name: listOf(newest) ? address.split('@')[0] : (newest.from.n ?? address),
          isList: key.startsWith('list:'),
          received: recent.length,
          read: recent.filter((m) => !m.isUnread).length,
          inbox: mail.filter((m) => m.labelIds.includes('INBOX')).length,
          lastAt: newest.internalDate,
          messageId: newest.id,
          needed: mail.some((m) => /receipt|order has|statement/i.test(m.subject)) || /bank/.test(address),
          unsubscribedAt: at,
          stillWrites: at != null && newest.internalDate > at + 4 * DAY,
          archivedByRule: database().rules.some((r) => r.accountId === accountId && r.id === ruleId(key)),
        };
      }),
    );
    const weight = (s: Sender) => (s.received ? (s.received - s.read) ** 2 / s.received : 0);
    return rows.sort((a, b) => weight(b) - weight(a) || b.received - a.received);
  };

  return {
    cleanup_list: list,
    cleanup_inbox: ({ senders }: { senders: SenderRef[] }): InboxMail[] =>
      senders.map(({ accountId, key }) => {
        const mail = mailOf(accountId).filter((m) => keyOf(m) === key && m.labelIds.includes('INBOX'));
        return { accountId, key, messages: mail.length, threadIds: mail.map((m) => m.threadId) };
      }),
    cleanup_unsubscribe: async ({ accountId, messageId }: { accountId: string; messageId: string }) => {
      const mail = message(accountId, messageId);
      await new Promise((r) => setTimeout(r, 60));
      const key = keyOf(mail);
      attempts[key] = (attempts[key] ?? 0) + 1;
      const { mailto } = mail.listUnsubscribe!;
      const outcome: Outcome = mailto
        ? { state: 'email', mailto }
        : (ANSWERS[mail.from.e]?.(attempts[key]) ?? { state: 'done' });
      if (outcome.state === 'done') mark(`${accountId}/${key}`, FIXED_NOW);
      return outcome;
    },
    cleanup_mark: (a: { accountId: string; messageId: string; unsubscribed: boolean }) => {
      const key = keyOf(message(a.accountId, a.messageId));
      mark(`${a.accountId}/${key}`, a.unsubscribed ? FIXED_NOW : null);
      return null;
    },
    cleanup_archive_from_now_on: (a: { accountId: string; messageId: string }) => {
      const mail = message(a.accountId, a.messageId);
      const rule = {
        id: ruleId(keyOf(mail)),
        accountId: a.accountId,
        name: `Archive mail from ${mail.from.n}`,
        enabled: true,
        match: 'all' as const,
        conditions: [{ field: 'sender', op: 'is', value: mail.from.e }],
        actions: [{ kind: 'archive', labelId: null }],
        sortOrder: 0,
        revision: 1,
        lastError: null,
      };
      database().rules.push(rule);
      return { rule, before: null };
    },
  };
}
