import { describe, expect, it } from 'vitest';
import type { OwnAddress } from './ipc';
import { gmailSettings, mailboxOf, ownAddresses, ownerOf, senderOf, sendersOf } from './senders';

const other = (email: string, more: Partial<OwnAddress> = {}): OwnAddress => ({
  email,
  name: null,
  signatureHtml: null,
  isDefault: false,
  gone: false,
  sentAs: null,
  told: false,
  ...more,
});

const work = {
  id: 'work',
  email: 'ada@gmail.com',
  display_name: 'Ada Lovelace',
  signature_html: '<p>Ada</p>',
  addresses: [
    other('hello@company.example', { name: 'Company', signatureHtml: '<p>Company</p>', isDefault: true }),
    other('ada+shop@gmail.com'),
    other('quiet@company.example', { signatureHtml: '' }),
  ],
};
const home = { id: 'home', email: 'ada@home.example', display_name: null, signature_html: null };

describe('who a message is from', () => {
  it('takes the name and the signature of the account where an address has none', () => {
    const said = sendersOf(work).map((s) => [s.email, s.name, s.signature, s.isDefault]);
    expect(said).toEqual([
      ['ada@gmail.com', 'Ada Lovelace', '<p>Ada</p>', false],
      ['hello@company.example', 'Company', '<p>Company</p>', true],
      ['ada+shop@gmail.com', 'Ada Lovelace', '<p>Ada</p>', false],
      ['quiet@company.example', 'Ada Lovelace', '', false],
    ]);
  });

  it('is the address for new mail unless one is named', () => {
    expect(senderOf([home, work], 'work')?.email).toBe('hello@company.example');
    expect(senderOf([home, work], 'home')?.email).toBe('ada@home.example');
    expect(senderOf([work], 'work', 'ADA@gmail.com')?.isMain).toBe(true);
    // One that was taken out is nobody, and never quietly somebody else.
    expect(senderOf([work], 'work', 'old@company.example')).toBeUndefined();
    expect(senderOf([], 'work')).toBeUndefined();
  });

  it('knows all own addresses and whose they are', () => {
    expect(ownAddresses([home, work])).toHaveLength(5);
    expect(ownerOf([home, work], 'Hello@Company.example')?.id).toBe('work');
    expect(ownerOf([home, work], 'bob@example.org')).toBeUndefined();
  });

  it('knows one mailbox under all its spellings', () => {
    expect(mailboxOf('A.da+Shop@googlemail.com')).toBe('ada@gmail.com');
    expect(mailboxOf('hel.lo+x@company.example')).toBe('hel.lo@company.example');
  });

  it('opens the settings of the right account', () => {
    expect(gmailSettings('a+b@gmail.com')).toBe(
      'https://mail.google.com/mail/?authuser=a%2Bb%40gmail.com#settings/accounts',
    );
  });
});
