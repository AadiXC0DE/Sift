/**
 * The made-up mailbox from `SIFT_DEMO=1`, for screenshots: the same file the
 * app reads, turned into a fixture database.
 */
import mail from '../../src-tauri/assets/demo-mail.json';
import type { Address, AttachmentMeta } from '../../src/app/ipc/types';
import { ownAddress } from './addresses';
import { demoListMail } from './cleanup';
import { faceOf } from './faces';
import { account, FIXED_NOW, label, seedDatabase, type FixtureDb, type FixtureMessage } from './dataset';

const HOUR = 3_600_000;
const SYSTEM = ['INBOX', 'STARRED', 'SENT', 'DRAFT', 'ARCHIVE', 'SPAM', 'TRASH'];

interface DemoMessage {
  id: string;
  thread: string;
  account: string;
  hoursAgo: number;
  from: string[];
  to: string[][];
  subject: string;
  labels: string[];
  html: string;
  list?: boolean;
  attachments?: { name: string; mime: string; size: number; text?: string[] }[];
}

const person = ([n, e]: string[]): Address => ({ n, e });
const plain = (html: string): string =>
  (
    new DOMParser().parseFromString(html.replace(/<\/(p|li|td|h1)>/g, ' $&'), 'text/html').body.textContent ??
    ''
  )
    .replace(/\s+/g, ' ')
    .trim();

/** The days that are counted from today, as `demo.rs` writes them, without what is only for programs. */
const dated = (html: string): string =>
  html
    .replace(/^<script[^]*?<\/script>/, '')
    .replace(/\[\[([+-]\d+) (\w+)\]\]/g, (_, days: string, form: string) => {
      const now = new Date();
      const date = new Date(now.getFullYear(), now.getMonth(), now.getDate() + Number(days));
      const part = (options: Intl.DateTimeFormatOptions) => date.toLocaleDateString('en-GB', options);
      return form === 'long'
        ? part({ day: 'numeric', month: 'long', year: 'numeric' })
        : `${part({ weekday: 'long' })} ${part({ day: 'numeric', month: 'long' })}`;
    });

export function demoDatabase(): FixtureDb {
  const db = { ...seedDatabase('empty'), scenario: 'demo' as const };
  db.settings = { ...db.settings, splitInbox: true, markAsRead: 'manual' };
  db.accounts = mail.accounts.map((a, i) => ({
    ...account(a.id, a.email, a.name, a.color, i),
    signature_html: a.signature || null,
    addresses: (a.addresses ?? []).map(({ email, ...more }) => ownAddress(email, more)),
  }));
  const messages = (mail.messages as DemoMessage[]).map((m): FixtureMessage => {
    const attachments: AttachmentMeta[] = (m.attachments ?? []).map((a, i) => ({
      id: `${m.id}-a${i}`,
      filename: a.name,
      mime: a.mime,
      size: a.size,
      isInline: false,
      downloaded: true,
    }));
    const html = dated(m.html);
    const text = plain(html);
    return {
      id: m.id,
      threadId: m.thread,
      accountId: m.account,
      internalDate: FIXED_NOW - m.hoursAgo * HOUR,
      from: person(m.from),
      to: m.to.map(person),
      cc: [],
      bcc: [],
      subject: m.subject,
      snippet: text.slice(0, 140),
      isUnread: m.labels.includes('UNREAD'),
      isStarred: m.labels.includes('STARRED'),
      isDraft: m.labels.includes('DRAFT'),
      isSentByMe: m.labels.includes('SENT'),
      labelIds: m.labels,
      hasAttachments: attachments.length > 0,
      attachments,
      bodyState: 'fetched' as const,
      html,
      text,
      ...(m.list
        ? { listUnsubscribe: { url: `https://${m.from[1].split('@')[1]}/leave`, oneClick: true } }
        : {}),
    };
  });
  messages.push(...demoListMail());
  db.messages = messages;
  db.drafts = messages
    .filter((m) => m.isDraft)
    .map((m) => ({
      localId: m.id,
      accountId: m.accountId,
      mode: 'new',
      toJson: m.to,
      ccJson: [],
      bccJson: [],
      subject: m.subject,
      bodyHtml: m.html,
      attachmentsJson: [],
      updatedAt: m.internalDate,
      revision: 1,
      state: 'editing',
    }));
  for (const id of new Set(messages.map((m) => m.threadId))) {
    const own = messages.filter((m) => m.threadId === id).sort((a, b) => a.internalDate - b.internalDate);
    const last = own[own.length - 1];
    const snooze = mail.snoozed.find((s) => s.thread === id);
    db.threads.push({
      accountId: last.accountId,
      id,
      subject: last.subject,
      snippet: last.snippet,
      participants: own.map((m) => m.from).filter((p, i, all) => all.findIndex((q) => q.e === p.e) === i),
      lastMessageAt: last.internalDate,
      messageCount: own.length,
      unreadCount: own.filter((m) => m.isUnread).length,
      isStarred: own.some((m) => m.isStarred),
      hasAttachments: own.some((m) => m.hasAttachments),
      labelIds: [...new Set(own.flatMap((m) => m.labelIds))],
      ...faceOf(
        own.find((m) => !m.isSentByMe)?.from.e ?? '',
        own.flatMap((m) => m.labelIds),
      ),
      ...(snooze ? { snoozedUntil: FIXED_NOW + snooze.hours * HOUR } : {}),
      searchText: `${last.subject} ${own.map((m) => `${m.from.n} ${m.text}`).join(' ')}`.toLowerCase(),
      files: (mail.messages as DemoMessage[])
        .filter((m) => m.thread === id)
        .flatMap((m) => m.attachments ?? [])
        .map((a) => ({ name: a.name, text: (a.text ?? []).join(' ').toLowerCase() })),
    });
  }
  db.threads.sort((a, b) => b.lastMessageAt - a.lastMessageAt);
  const total = (accountId: string, id: string, unread = false) =>
    db.threads.filter(
      (t) => t.accountId === accountId && t.labelIds.includes(id) && (!unread || t.unreadCount > 0),
    ).length;
  db.labels = db.accounts.flatMap((a) => [
    ...SYSTEM.map((id, i) =>
      label(
        a.id,
        id,
        id[0] + id.slice(1).toLowerCase(),
        'system',
        id === 'INBOX' ? total(a.id, id, true) : 0,
        total(a.id, id),
        i,
      ),
    ),
    ...mail.labels
      .filter((l) => l.account === a.id)
      .map((l, i) => label(a.id, l.id, l.name, 'user', total(a.id, l.id, true), total(a.id, l.id), 10 + i)),
  ]);
  db.sync = db.accounts.map((a) => ({
    account_id: a.id,
    phase: 'idle',
    done: 26,
    total: 26,
    last_error: null,
  }));
  return db;
}
