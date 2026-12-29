import { useEffect, useMemo } from 'react';
import { create } from 'zustand';
import type { ThreadDetail } from '../../app/ipc/types';
import { Kbd } from '../../ui/Kbd';
import { useAiFor } from './aiStore';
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
    !!last &&
    !last.isSentByMe &&
    !NOBODY.test(last.from.e) &&
    // Nobody waits for an answer to a code.
    !t.atHand?.some((c) => c.fact.kind === 'code') &&
    Date.now() - last.internalDate < RECENT_MS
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
  // What a rule had written comes first, and nobody has to think of others.
  const byRules = thread?.ruleReplies;
  const wanted = on && mayRead && !away && !ready && !byRules && !!thread && worthAnswering(thread);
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
  return useMemo(
    () =>
      byRules
        ? [...byRules.map((r) => ({ ...r, label: `From your rule “${r.label}”` })), ...(ready ?? [])].slice(
            0,
            3,
          )
        : (ready ?? NO_REPLIES),
    [byRules, ready],
  );
}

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
  const mayRead = useAiFor(thread.accountId) != null;
  if (!mayRead || !worthAnswering(thread)) return null;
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
