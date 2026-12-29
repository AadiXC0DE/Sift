/** A stand-in for the addresses of an account, and for what Gmail says about them. */
import type { Account, MessageMeta } from '../../src/app/ipc/types';
import type { AddressChange, OwnAddress, Suggestion } from '../../src/features/addresses/ipc';
import { senderOf, sendersOf } from '../../src/features/addresses/senders';
import { emit } from './bus';
import type { FixtureDb } from './dataset';

let suggested: Suggestion[] = [];
let inGmail: OwnAddress[] = [];

const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();
const refuse = (message: string) => {
  throw { code: 'address', message, retryable: false };
};

export const ownAddress = (email: string, more: Partial<OwnAddress> = {}): OwnAddress => ({
  email,
  name: null,
  signatureHtml: null,
  isDefault: false,
  gone: false,
  sentAs: null,
  told: false,
  ...more,
});

/** The rule of `addresses/reply.rs`, for what a fixture message can say. */
export function replyFrom(account: Account | undefined, m: MessageMeta): string | undefined {
  if (!account?.addresses?.length) return undefined;
  const people = m.isSentByMe ? [m.from] : [...m.to, ...m.cc];
  const own = people.map((p) => senderOf([account], account.id, p.e)).find(Boolean);
  return (own ?? senderOf([account], account.id))?.email;
}

export function addressCommands(database: () => FixtureDb, persist: () => void) {
  const find = (args: Record<string, unknown>) =>
    database().accounts.find((a) => a.id === args.accountId) ?? refuse('There is no such account.')!;
  const store = (account: Account, change: (all: OwnAddress[]) => OwnAddress[]) => {
    account.addresses = change(account.addresses ?? []);
    persist();
    return account;
  };
  return {
    addresses_save: (args: Record<string, unknown>) => {
      const account = find(args) as Account;
      const c = args.change as AddressChange;
      const known = sendersOf(account).find((s) => same(s.email, c.email));
      if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(c.email))
        refuse('This isn’t an email address. Look for a typo.');
      if (c.isNew && known) refuse(`${c.email} is in the list already.`);
      if (known?.isMain) {
        account.display_name = c.name;
        account.signature_html = c.signatureHtml || null;
      } else if (known) {
        store(account, (all) =>
          all.map((a) =>
            same(a.email, c.email) ? { ...a, name: c.name, signatureHtml: c.signatureHtml } : a,
          ),
        );
      } else {
        const added = ownAddress(c.email.toLowerCase(), { name: c.name, signatureHtml: c.signatureHtml });
        store(account, (all) => [...all, added]);
      }
      suggested = suggested.filter((s) => !same(s.email, c.email));
      return store(account, (all) =>
        c.isDefault ? all.map((a) => ({ ...a, isDefault: same(a.email, c.email) })) : all,
      );
    },
    addresses_remove: (args: Record<string, unknown>) => {
      suggested = suggested.filter((s) => !same(s.email, args.email as string));
      return store(find(args) as Account, (all) => all.filter((a) => !same(a.email, args.email as string)));
    },
    addresses_scheduled: (args: Record<string, unknown>) =>
      database().drafts.filter(
        (d) =>
          d.accountId === args.accountId && d.scheduledAt && same(d.fromEmail ?? '', args.email as string),
      ).length,
    addresses_suggest: () => suggested,
    addresses_refresh: (args: Record<string, unknown>) =>
      store(find(args) as Account, (all) => [
        ...all,
        ...inGmail.filter((a) => !all.some((b) => same(a.email, b.email))),
      ]),
    addresses_try_again: (args: Record<string, unknown>) =>
      store(find(args) as Account, (all) =>
        all.map((a) => (same(a.email, args.email as string) ? { ...a, sentAs: null, told: false } : a)),
      ),
    addresses_told: (args: Record<string, unknown>) => {
      store(find(args) as Account, (all) =>
        all.map((a) => (same(a.email, args.email as string) ? { ...a, told: true } : a)),
      );
      return null;
    },
  };
}

export const addressControl = (database: () => FixtureDb, persist: () => void) => ({
  /** Addresses that were sent from and aren’t in the list. */
  suggest: (all: Suggestion[]) => {
    suggested = all;
  },
  /** What the next look at Gmail’s own list brings. */
  confirmedInGmail: (emails: string[]) => {
    inGmail = emails.map((e) => ownAddress(e));
  },
  /** An account as a test needs it. */
  set: (accountId: string, patch: Partial<Account>) => {
    Object.assign(
      database().accounts.find((a) => a.id === accountId)!,
      patch,
    );
    persist();
    emit('addresses:changed', { account_id: accountId });
  },
});
