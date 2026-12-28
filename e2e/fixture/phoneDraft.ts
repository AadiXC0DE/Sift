import type { AttachmentRef } from '../../src/app/ipc/types';
import type { FixtureDraft } from './dataset';

const part = (name: string, mime: string, size: number, partId: string): AttachmentRef => ({
  name,
  mime,
  size,
  path: '',
  gmail: { messageId: 'phone-1', partId },
});

/** A draft with files as the Gmail app on a phone leaves one. */
export const phoneDraft = (accountId: string, updatedAt: number): FixtureDraft => ({
  localId: 'phone-draft',
  accountId,
  mode: 'new',
  toJson: [{ n: 'Maya Chen', e: 'maya@example.test' }],
  ccJson: [],
  bccJson: [],
  subject: 'Photos of the flat',
  bodyHtml: '<p>Here is the plan and what the kitchen looks like now.</p>',
  attachmentsJson: [
    part('floor-plan.pdf', 'application/pdf', 824_112, '2'),
    part('kitchen.jpg', 'image/jpeg', 2_310_400, '3'),
  ],
  updatedAt,
  revision: 1,
  state: 'editing',
});

/** The stored draft with its files on this computer. */
export function download(draft: FixtureDraft): AttachmentRef[] {
  draft.attachmentsJson = draft.attachmentsJson.map((f) => ({ ...f, path: f.path || `/drafts/${f.name}` }));
  return draft.attachmentsJson;
}
