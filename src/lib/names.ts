import type { Address } from '../app/ipc/types';

export function firstName(a: Address): string {
  if (a.n) return a.n.split(' ')[0];
  return a.e.split('@')[0];
}

export function participantsLabel(parts: Address[], count: number): string {
  if (parts.length === 0) return '(No sender)';
  if (parts.length === 1) {
    const p = parts[0];
    return p.n ?? p.e.split('@')[0];
  }
  const names = parts.slice(0, 6).map(firstName);
  // put me last
  names.sort((x, y) => (x === 'me' ? 1 : 0) - (y === 'me' ? 1 : 0));
  return count > 1 ? `${names.join(', ')} ${count}` : names.join(', ');
}

/**
 * Headline for a conversation the reader sent (P3.6).
 *
 * A sent row's `participants` are the people in the conversation, and the first
 * of them is the account that sent it — the reader themselves, which says
 * nothing about who received it. Addresses belonging to `selfEmails` are
 * dropped so the row names the recipients instead. Returns `null` when the
 * conversation holds nobody else (a note to self), and the caller falls back to
 * the ordinary participant label rather than inventing a recipient.
 */
export function recipientsLabel(parts: Address[], selfEmails: string[]): string | null {
  const self = new Set(selfEmails.filter(Boolean).map((e) => e.toLowerCase()));
  const to = parts.filter((p) => !self.has(p.e.toLowerCase()));
  if (to.length === 0) return null;
  const names = to.slice(0, 6).map(firstName);
  return `To ${names.join(', ')}${to.length > 6 ? '…' : ''}`;
}

/** Said before a name, and no part of it. */
const BEFORE_A_NAME = new Set(['dr', 'prof', 'mr', 'mrs', 'ms', 'the', 'frau', 'herr']);
/** An address that says nothing about who it is. */
const NOBODY = /^(no|do|not|donotreply|noreply|info|hello|mail|news|newsletter|office|support|team|contact)$/;

const LETTER = /[\p{L}\p{N}]/u;
const words = (text: string): string[] => text.split(/[^\p{L}\p{N}\p{M}’']+/u).filter((w) => LETTER.test(w));
const letter = (word: string): string => (LETTER.exec(word)?.[0] ?? '').toLocaleUpperCase().slice(0, 2);

/** First and last name, or one letter where there is only one word. */
function lettersOf(all: string[]): string {
  const named = all.filter((w) => !BEFORE_A_NAME.has(w.toLowerCase()));
  const [first, ...rest] = named.length ? named : all;
  if (!first) return '';
  const last = rest.at(-1);
  return letter(first) + (last ? letter(last) : '');
}

export function initials(email: string, name?: string | null): string {
  // “Weber, Anna”, and what mail programs add: “Anna (via Docs)”.
  const said = (name ?? '').replace(/\(.*?\)|\[.*?\]/g, ' ').replace(/^\s*([^,]+),\s*([^,]+)$/, '$2 $1');
  const [local, domain = ''] = email.split('@');
  const own = words(local.split('+')[0].replace(/_/g, ' '));
  const known = own.length && !NOBODY.test(own[0].toLowerCase()) ? own : words(domain.split('.')[0]);
  return lettersOf(name?.includes('@') ? [] : words(said)) || lettersOf(known) || '?';
}

/** Twelve colours far enough apart to be told from each other. */
const HUES = 12;

export function avatarHue(email: string): number {
  // FNV-1a: addresses that differ in one letter get different colours.
  let h = 0x811c9dc5;
  for (const c of email.trim().toLowerCase()) h = Math.imul(h ^ c.charCodeAt(0), 0x01000193) >>> 0;
  return (((h ^ (h >>> 15)) >>> 0) % HUES) * (360 / HUES);
}
