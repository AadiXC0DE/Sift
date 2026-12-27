import { call } from '../../app/ipc/commands';
import type { ThreadRow } from '../../app/ipc/types';
import type { ReplyIdea } from '../ai/ipc';

/** One thing the AI has ready. Mirrors `for_you` in `commands/prepared.rs`. */
export interface Ready {
  row: ThreadRow;
  /** `do` is something other than writing, such as signing or paying. */
  kind: 'answer' | 'do' | 'followUp';
  /** What can be sent, the most likely first. */
  replies: ReplyIdea[];
}

export const forYou = {
  list: (accountIds: string[]) => call<{ items: Ready[]; reading: number }>('for_you', { accountIds }),
};
