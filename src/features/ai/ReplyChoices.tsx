import { useEffect, useState } from 'react';
import { create } from 'zustand';
import type { ThreadDetail } from '../../app/ipc/types';
import { Kbd } from '../../ui/Kbd';
import { aiName, useAi, useAiFor } from './aiStore';
import { ai, type ReplyIdea } from './ipc';
import { summaryKey } from './Summary';
import { usePrepares } from '../prepared/state';

const MAX_KEPT = 50;
/** Long enough that stepping through mail with the keyboard asks nothing. */
const SETTLED_MS = 900;
/** Older mail is being looked up, not answered. */
const RECENT_MS = 21 * 86_400_000;

/** Ready replies by conversation, so coming back does not ask again. */
const useReplies = create<{ ready: Record<string, ReplyIdea[]> }>(() => ({ ready: {} }));
const NO_REPLIES: ReplyIdea[] = [];

const NOBODY = /no-?reply|do-?not-?reply|notifications?@|mailer-daemon/i;

const worthAnswering = (t: ThreadDetail): boolean => {
  const last = t.messages.at(-1);
  return (
    !!last && !last.isSentByMe && !NOBODY.test(last.from.e) && Date.now() - last.internalDate < RECENT_MS
  );
};

/** The replies that are ready for a conversation, prepared while it is read. */
export function useReadyReplies(thread: ThreadDetail | null | undefined, away: boolean): ReplyIdea[] {
  const on = usePrepares();
  const mayRead = useAiFor(thread?.accountId) != null;
  const key = thread ? summaryKey(thread) : '';
  const asked = useReplies((s) => s.ready[key]);
  // Prepared when the mail arrived: no need to ask. Something to do without a
  // reply is worth another look, this time with what the attached files say.
  const prepared = on ? thread?.prepared : undefined;
  const ready = prepared && (prepared.replies.length || !prepared.waiting) ? prepared.replies : asked;
  const wanted = on && mayRead && !away && !ready && !!thread && worthAnswering(thread);
  const accountId = thread?.accountId;
  const threadId = thread?.id;
  useEffect(() => {
    if (!wanted || !accountId || !threadId) return;
    const id = crypto.randomUUID();
    let live = true;
    const timer = setTimeout(() => {
      ai.run(id, { kind: 'replies', accountId, threadId }, () => {})
        // Nobody asked for this, so a failure stays quiet until Tab does ask.
        .catch(() => ({ replies: [] as ReplyIdea[] }))
        .then((output) => {
          if (!live) return;
          useReplies.setState((s) => ({
            ready: Object.fromEntries(
              [...Object.entries(s.ready), [key, output.replies ?? []] as const].slice(-MAX_KEPT),
            ),
          }));
        });
    }, SETTLED_MS);
    return () => {
      live = false;
      clearTimeout(timer);
      void ai.cancel(id).catch(() => {});
    };
  }, [wanted, accountId, threadId, key]);
  return ready ?? NO_REPLIES;
}

const ASKED = 'sift.readyReplies.asked';
const wasAsked = (): boolean => {
  try {
    return localStorage.getItem(ASKED) === '1';
  } catch {
    return true;
  }
};

/** What to answer, in a few words each. Choosing one opens it, written. */
export function ReplyChoices({
  thread,
  replies,
  onChoose,
}: {
  thread: ThreadDetail;
  replies: ReplyIdea[];
  onChoose: (reply: ReplyIdea) => void;
}) {
  const status = useAi((s) => s.status);
  const mayRead = useAiFor(thread.accountId) != null;
  const [asked, setAsked] = useState(wasAsked);
  const settle = (on: boolean) => {
    setAsked(true);
    try {
      localStorage.setItem(ASKED, '1');
    } catch {
      /* asked again next time */
    }
    if (on) void ai.update({ prepareInbox: true }).then(useAi.getState().apply, () => setAsked(false));
  };
  if (!status?.provider || !mayRead || !worthAnswering(thread)) return null;
  if (!status.prepareInbox) {
    if (asked) return null;
    return (
      <p className="sift-reply-offer">
        Have new mail read before you open it? The list then says what each person wants, and a reply is
        ready. Sift sends mail from people to {aiName(status.provider)} as it arrives, and other recent mail
        when you open it, at most {status.prepareLimit} messages a day.
        <span>
          <button className="sift-link" onClick={() => settle(true)}>
            Turn on
          </button>
          <button className="sift-link" onClick={() => settle(false)}>
            No thanks
          </button>
        </span>
      </p>
    );
  }
  if (!replies.length) return null;
  return (
    <div className="sift-reply-choices" role="group" aria-label="Suggested replies">
      {replies.map((r, i) => (
        <button key={r.label} title={r.text} onClick={() => onChoose(r)}>
          <Kbd>{String(i + 1)}</Kbd>
          {r.label}
        </button>
      ))}
    </div>
  );
}
