import { call } from '../../app/ipc/commands';
import type { Address } from '../../app/ipc/types';

/** Mirrors `src-tauri/src/files` and `commands/files.rs`. */

export type FileKind = 'pdf' | 'picture' | 'document' | 'sheet' | 'other';

/** Where a file stands in the list. */
export interface FilePlace {
  at: number;
  accountId: string;
  messageId: string;
  attachmentId: string;
}

export interface MailFile extends FilePlace {
  threadId: string;
  name: string | null;
  mime: string;
  size: number;
  kind: FileKind;
  subject: string;
  /** Whoever sent it, or the people it was sent to when the user did. */
  people: Address[];
  sent: boolean;
}

export interface FilesPage {
  files: MailFile[];
  more: boolean;
}

export const listFiles = (a: {
  accountIds: string[];
  kind: FileKind | null;
  text: string;
  /** The last file of the page before. */
  after: FilePlace | null;
}) => call<FilesPage>('files_list', a);

export const placeOf = ({ at, accountId, messageId, attachmentId }: MailFile): FilePlace => ({
  at,
  accountId,
  messageId,
  attachmentId,
});
