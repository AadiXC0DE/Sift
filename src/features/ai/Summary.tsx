import { useEffect } from 'react';
import { X } from 'lucide-react';
import type { ThreadDetail } from '../../app/ipc/types';
import { IconButton } from '../../ui/IconButton';
import { Spinner } from '../../ui/Spinner';
import { AiError } from './AiError';
import { AnswerText } from './AnswerText';
import { useAiFor } from './aiStore';
import { useAiRun } from './useAiRun';

/** Finished summaries, so going back to a conversation does not ask again. */
const finished = new Map<string, string>();
const MAX_KEPT = 50;

/** A new message makes the old summary out of date. */
export const summaryKey = (t: ThreadDetail): string =>
  `${t.accountId}/${t.id}/${t.messages.length}/${t.messages.at(-1)?.id}`;
export const hasSummary = (t: ThreadDetail): boolean => finished.has(summaryKey(t));

export function Summary({ thread, onClose }: { thread: ThreadDetail; onClose: () => void }) {
  const name = useAiFor(thread.accountId);
  const key = summaryKey(thread);
  const { start, state, text, error } = useAiRun();
  const kept = finished.get(key);

  const ask = async () => {
    const output = await start({ kind: 'summary', accountId: thread.accountId, threadId: thread.id });
    if (!output) return;
    if (finished.size >= MAX_KEPT) finished.delete(finished.keys().next().value!);
    finished.set(key, output.text);
  };
  useEffect(() => {
    if (!finished.has(key)) void ask();
    // One request per version of the conversation.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);

  const shown = kept ?? text;
  return (
    <section className="sift-summary" aria-label="Summary" aria-busy={state === 'running'}>
      <header>
        <h2>Summary</h2>
        <IconButton tip="Close summary" size="sm" onClick={onClose}>
          <X size={14} />
        </IconButton>
      </header>
      {shown && <AnswerText text={shown} />}
      {!shown && state === 'running' && (
        <p className="sift-ai-wait" role="status">
          <Spinner size={12} /> Reading {thread.messages.length} messages…
        </p>
      )}
      {error && <AiError error={error} onRetry={() => void ask()} />}
      {(kept || state === 'done') && <footer>Written by {name ?? 'AI'}. It can miss things.</footer>}
    </section>
  );
}
