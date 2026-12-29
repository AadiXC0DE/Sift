import { BellOff } from 'lucide-react';
import type { ThreadDetail } from '../../app/ipc/types';
import '../../styles/mute.css';
import { setMuted } from './mute';

/** Says that the open conversation is muted, and takes it back. */
export function MutedNote({ thread }: { thread: ThreadDetail }) {
  return (
    <div className="sift-muted-note">
      <BellOff size={13} strokeWidth={1.8} aria-hidden />
      <span>Muted. New messages skip your inbox.</span>
      <button
        className="sift-link"
        onClick={() => void setMuted([{ accountId: thread.accountId, threadId: thread.id }], false)}
      >
        Unmute
      </button>
    </div>
  );
}
