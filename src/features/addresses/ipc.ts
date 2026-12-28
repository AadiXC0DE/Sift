import { call } from '../../app/ipc/commands';
import type { Account } from '../../app/ipc/types';

/** Mirrors `src-tauri/src/addresses` and `commands/addresses.rs`. */

/** One of the other addresses of an account. */
export interface OwnAddress {
  email: string;
  /** Null is the name of the account. */
  name: string | null;
  /** Null is the signature of the main address, empty is none. */
  signatureHtml: string | null;
  /** New mail is from this one. */
  isDefault: boolean;
  /** Gmail used to list it and doesn’t any more. */
  gone: boolean;
  /** What Gmail put in its place, when it did. */
  sentAs: string | null;
  /** The user has heard of that. */
  told: boolean;
}

export interface Suggestion {
  email: string;
  name: string | null;
}

export interface AddressChange {
  email: string;
  name: string | null;
  signatureHtml: string | null;
  isDefault: boolean;
  isNew?: boolean;
}

export const addresses = {
  save: (accountId: string, change: AddressChange) => call<Account>('addresses_save', { accountId, change }),
  /** Also for a suggestion that isn’t wanted. */
  remove: (accountId: string, email: string) => call<Account>('addresses_remove', { accountId, email }),
  scheduled: (accountId: string, email: string) => call<number>('addresses_scheduled', { accountId, email }),
  suggest: (accountId: string) => call<Suggestion[]>('addresses_suggest', { accountId }),
  refresh: (accountId: string) => call<Account>('addresses_refresh', { accountId }),
  tryAgain: (accountId: string, email: string) => call<Account>('addresses_try_again', { accountId, email }),
  told: (accountId: string, email: string) => call<void>('addresses_told', { accountId, email }),
};
