import type { AiFact } from '../ai/ipc';
import type { Address, MessageMeta } from '../../app/ipc/types';
import { mailboxOf } from '../addresses/senders';
import { isValidEmail, parseAddress } from './recipients';

/**
 * What a composer was opened for (P5.4). The reader passes the account, thread
 * and — when the user selected one — the exact message, so the composer never
 * has to guess which message a reply belongs to.
 */
export interface ComposeContext {
  accountId: string;
  threadId: string;
  /** Explicitly selected message; the newest non-draft message otherwise. */
  messageId?: string;
}

export interface ComposeRequest {
  mode: string;
  thread?: ComposeContext;
  /** An existing local draft to reopen instead of prefilling a new one (P5.2). */
  draftId?: string;
  /** Fields a `mailto:` link or another feature asked for. Never auto-sent. */
  prefill?: ComposePrefill;
  /** What to say, to be written out right away. Empty offers a suggested reply. */
  write?: string;
  /** A reply that is ready, offered in grey. */
  suggested?: string;
  /** A reply the user chose, written into the message. Never sent by itself. */
  chosen?: string;
  /** What in it is from other mail. */
  facts?: AiFact[];
  /** Open with free times from the calendar, ready to insert. */
  offer?: boolean;
  /** Open the choice of a time for Send Later. */
  schedule?: boolean;
}

export interface ComposePrefill {
  /** The account to write from, when it matters which. */
  accountId?: string;
  to?: string[];
  cc?: string[];
  bcc?: string[];
  subject?: string;
  /** Plain text; it is escaped, never treated as HTML. */
  body?: string;
}

/** Plain text as editor HTML: blank lines split paragraphs, newlines break. */
export function textToHtml(text: string): string {
  const escaped = text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/\r\n?/g, '\n');
  return escaped
    .split(/\n{2,}/)
    .map((block) => `<p>${block.replace(/\n/g, '<br>')}</p>`)
    .join('');
}

const RE_SUBJECT = /^\s*re\s*:/i;
const FWD_SUBJECT = /^\s*(fwd|fw)\s*:/i;

/** One prefix, never a doubled or stacked one (P5.4). */
export function prefixedSubject(subject: string, prefix: 'Re' | 'Fwd'): string {
  const s = subject.trim();
  if (!s) return '';
  if (prefix === 'Re' ? RE_SUBJECT.test(s) : FWD_SUBJECT.test(s)) return s;
  return `${prefix}: ${s}`;
}

/** True when mail to `a` is mail to one of the user's own addresses. */
export function isIdentity(a: Address | string, identities: string[]): boolean {
  const email = (typeof a === 'string' ? a : a.e).trim();
  return !!email && identities.some((id) => mailboxOf(id) === mailboxOf(email));
}

/**
 * The message a reply/forward is built from: the explicitly selected one when
 * it is still in the thread, otherwise the newest message that is not a draft.
 */
export function pickParent(messages: MessageMeta[], selectedId?: string): MessageMeta | null {
  if (!messages.length) return null;
  if (selectedId) {
    const selected = messages.find((m) => m.id === selectedId);
    if (selected) return selected;
  }
  for (let i = messages.length - 1; i >= 0; i -= 1) {
    if (!messages[i].isDraft) return messages[i];
  }
  return null;
}

function dedupe(list: Address[]): Address[] {
  const seen = new Set<string>();
  const out: Address[] = [];
  for (const a of list) {
    const key = a.e.trim().toLowerCase();
    if (!key || seen.has(key)) continue;
    seen.add(key);
    out.push(a);
  }
  return out;
}

/**
 * Reply addresses for a single reply. Reply-To wins when it is a usable
 * address, else From; a message this account already sent replies to the
 * people it was sent to rather than back to the sender.
 */
export function replyRecipients(parent: MessageMeta, identities: string[]): Address[] {
  if (parent.isSentByMe || isIdentity(parent.from, identities)) {
    const originals = dedupe([...parent.to, ...parent.cc]).filter((a) => !isIdentity(a, identities));
    if (originals.length) return originals;
  }
  const replyTo = parent.replyTo ? parseAddress(parent.replyTo) : null;
  if (replyTo && isValidEmail(replyTo.e)) return [replyTo];
  return [parent.from];
}

/**
 * Reply-all recipients: the reply target plus the original To, then the
 * original Cc. The sending account's own identities and duplicates are
 * removed, and a prior Bcc is never exposed.
 */
export function replyAllRecipients(
  parent: MessageMeta,
  identities: string[],
): { to: Address[]; cc: Address[] } {
  const to: Address[] = [];
  const cc: Address[] = [];
  const seen = new Set<string>();
  const push = (a: Address, list: Address[]) => {
    const key = a.e.trim().toLowerCase();
    if (!key || seen.has(key) || isIdentity(a, identities) || !isValidEmail(a.e)) return;
    seen.add(key);
    list.push(a);
  };
  for (const a of replyRecipients(parent, identities)) push(a, to);
  for (const a of parent.to) push(a, to);
  for (const a of parent.cc) push(a, cc);
  return { to, cc };
}

/** Forward carries no recipients: the user chooses them. */
export function forwardSubject(subject: string): string {
  return prefixedSubject(subject, 'Fwd');
}

export function replySubject(subject: string): string {
  return prefixedSubject(subject, 'Re');
}
