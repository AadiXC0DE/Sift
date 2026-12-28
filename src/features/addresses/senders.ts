import type { Account } from '../../app/ipc/types';
import type { OwnAddress } from './ipc';

type Owner = Pick<Account, 'id' | 'email' | 'display_name' | 'signature_html' | 'addresses'>;

/** An address with what stands in a message that is written from it. */
export interface Sender {
  accountId: string;
  email: string;
  name: string;
  signature: string;
  isMain: boolean;
  /** New mail is from this one. */
  isDefault: boolean;
  /** What Gmail does with it, when it isn’t the main one. */
  known: OwnAddress | null;
}

const same = (a: string, b: string): boolean => a.trim().toLowerCase() === b.trim().toLowerCase();

/** The addresses of an account, the main one first. */
export function sendersOf(account: Owner): Sender[] {
  const others = account.addresses ?? [];
  const name = account.display_name?.trim() ?? '';
  const signature = account.signature_html?.trim() ?? '';
  return [
    {
      accountId: account.id,
      email: account.email,
      name,
      signature,
      isMain: true,
      isDefault: !others.some((a) => a.isDefault),
      known: null,
    },
    ...others.map((a) => ({
      accountId: account.id,
      email: a.email,
      name: a.name?.trim() || name,
      signature: a.signatureHtml?.trim() ?? signature,
      isMain: false,
      isDefault: a.isDefault,
      known: a,
    })),
  ];
}

/** Who writes: this address of the account, or the one it uses for new mail. */
export function senderOf(accounts: Owner[], accountId: string, email?: string | null): Sender | undefined {
  const account = accounts.find((a) => a.id === accountId);
  if (!account) return undefined;
  const all = sendersOf(account);
  return email ? all.find((s) => same(s.email, email)) : all.find((s) => s.isDefault);
}

type Addresses = Pick<Account, 'email' | 'addresses'>;

/** Every address that is the user. */
export const ownAddresses = (accounts: Addresses[]): string[] =>
  accounts.flatMap((a) => [a.email, ...(a.addresses ?? []).map((o) => o.email)]);

/** The account an address belongs to. */
export const ownerOf = <A extends Addresses>(accounts: A[], email: string): A | undefined =>
  accounts.find((a) => same(a.email, email)) ??
  accounts.find((a) => a.addresses?.some((o) => same(o.email, email)));

/**
 * One mailbox under all its spellings: mail to `ada+shop@…` is mail to `ada@…`,
 * and Gmail also ignores dots.
 */
export function mailboxOf(email: string): string {
  const [local, domain = ''] = email.trim().toLowerCase().split('@');
  const name = local.split('+')[0];
  return domain === 'gmail.com' || domain === 'googlemail.com'
    ? `${name.replaceAll('.', '')}@gmail.com`
    : `${name}@${domain}`;
}

/** Where Gmail keeps its “Send mail as” list, for the right account. */
export const gmailSettings = (account: string): string =>
  `https://mail.google.com/mail/?authuser=${encodeURIComponent(account)}#settings/accounts`;
