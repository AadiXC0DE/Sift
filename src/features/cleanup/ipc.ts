import { call } from '../../app/ipc/commands';
import type { MailRule } from '../mail-utilities/ipc';

/** Mirrors `src-tauri/src/cleanup` and `commands/cleanup.rs`. */
export interface Sender {
  accountId: string;
  key: string;
  name: string;
  address: string;
  isList: boolean;
  /** Messages in the last 90 days, and how many of them were read. */
  received: number;
  read: number;
  /** Messages in the inbox that archiving would move. */
  inbox: number;
  lastAt: number | null;
  /** The newest message; nothing can be done about a sender without one. */
  messageId: string | null;
  /** Also sends receipts, bills, codes or the like. */
  needed: boolean;
  unsubscribedAt: number | null;
  /** Still writes, more than a few days after that. */
  stillWrites: boolean;
  archivedByRule: boolean;
}

export interface SenderRef {
  accountId: string;
  key: string;
}

export interface InboxMail extends SenderRef {
  messages: number;
  threadIds: string[];
}

/** What became of one unsubscribe. */
export type Outcome =
  | { state: 'done' }
  | { state: 'website'; url: string; detail?: string }
  | { state: 'email'; mailto: string }
  | { state: 'failed'; detail: string; retry: boolean };

export const cleanup = {
  list: (accountIds: string[]) => call<Sender[]>('cleanup_list', { accountIds }),
  inbox: (senders: SenderRef[]) => call<InboxMail[]>('cleanup_inbox', { senders }),
  unsubscribe: (accountId: string, messageId: string) =>
    call<Outcome>('cleanup_unsubscribe', { accountId, messageId }),
  mark: (accountId: string, messageId: string, unsubscribed: boolean) =>
    call<void>('cleanup_mark', { accountId, messageId, unsubscribed }),
  archiveFromNowOn: (accountId: string, messageId: string) =>
    call<{ rule: MailRule; before: MailRule | null }>('cleanup_archive_from_now_on', {
      accountId,
      messageId,
    }),
};
