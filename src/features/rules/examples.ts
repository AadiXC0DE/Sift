/** Rules to start from. Each is finished except for what only the user knows. */
import { emptyDraft, thenLine, whenLine, type Draft } from './sentence';

export interface Example {
  name: string;
  says: string;
  draft: (accountId: string) => Draft;
}

export const EXAMPLES: Example[] = [
  {
    name: 'Receipts',
    says: 'When a receipt or an order confirmation comes in, mark it as read and archive it.',
    draft: (accountId) => ({
      ...emptyDraft(accountId),
      name: 'Receipts',
      match: 'any',
      when: [
        whenLine('subject', 'contains', 'receipt'),
        whenLine('subject', 'contains', 'order confirmation'),
      ],
      then: [thenLine('markRead'), thenLine('archive')],
    }),
  },
  {
    name: 'Can’t wait',
    says: 'When somebody important writes, tell me, even when other notifications are off.',
    draft: (accountId) => ({
      ...emptyDraft(accountId),
      name: 'Can’t wait',
      when: [whenLine('sender', 'is')],
      then: [thenLine('notify')],
    }),
  },
  {
    name: 'Moved appointments',
    says: 'When somebody wants to move or cancel an appointment, star it and tell me.',
    draft: (accountId) => ({
      ...emptyDraft(accountId),
      name: 'Moved appointments',
      when: [],
      about: 'somebody who wants to move or cancel an appointment',
      then: [thenLine('star'), thenLine('notify')],
    }),
  },
  {
    name: 'Invoice requests',
    says: 'When a client asks for an invoice, have a reply ready that says when it comes.',
    draft: (accountId) => ({
      ...emptyDraft(accountId),
      name: 'Invoice requests',
      when: [],
      about: 'a client who asks for an invoice',
      then: [thenLine('draftReply', 'The invoice goes out by the end of the week')],
    }),
  },
];
