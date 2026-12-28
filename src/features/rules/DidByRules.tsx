import { toast } from 'sonner';
import type { ThreadDetail } from '../../app/ipc/types';
import { readSiftError } from '../../lib/siftError';
import { describeDone } from './did';
import { ruleCalls } from './ipc';
import '../../styles/tabs.css';

/** Take back what rules did, and say what could not be. */
export async function undoRules(ids: number[]): Promise<void> {
  try {
    const { undone, stays } = await ruleCalls.undo(ids);
    const left = stays.join(' ');
    if (undone) toast(undone === 1 ? 'Undone' : `Undid ${undone} things`, { description: left || undefined });
    else toast.error(left ? `This stays as it is. ${left}` : 'There was nothing left to undo.');
  } catch (e) {
    toast.error(readSiftError(e).message);
  }
}

/** What rules did to the open conversation, and why. */
export function DidByRules({ thread }: { thread: ThreadDetail }) {
  return thread.rules?.map((entry) => (
    <div key={entry.id} className="sift-in-tab">
      <span>
        Your rule “{entry.rule}” {describeDone(entry.did)}
        {entry.reason && `: ${entry.reason}`}{' '}
        {entry.stays === null && (
          <button
            className="sift-link"
            aria-label={`Undo what “${entry.rule}” did`}
            onClick={() => void undoRules([entry.id])}
          >
            Undo
          </button>
        )}
      </span>
    </div>
  ));
}
