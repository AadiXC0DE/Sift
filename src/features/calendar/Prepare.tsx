import { useEffect } from 'react';
import { X } from 'lucide-react';
import { IconButton } from '../../ui/IconButton';
import { Spinner } from '../../ui/Spinner';
import { AiError } from '../ai/AiError';
import { AnswerText } from '../ai/AnswerText';
import { openSource, Sources } from '../ai/Sources';
import { aiName, useAi } from '../ai/aiStore';
import type { AiSource } from '../ai/ipc';
import { useAiRun } from '../ai/useAiRun';
import { timezoneName } from '../mail-utilities/time';
import type { AgendaEvent } from './ipc';

/** Finished ones, so opening an event again does not ask again. */
const finished = new Map<string, { text: string; sources: AiSource[] }>();
const MAX_KEPT = 20;

/** What is open with the people in a meeting, from recent mail with them. */
export function Prepare({
  event,
  accountIds,
  onClose,
}: {
  event: AgendaEvent;
  accountIds: string[];
  onClose: () => void;
}) {
  const status = useAi((s) => s.status);
  const run = useAiRun();
  const allowed = accountIds.filter((id) => !status?.excludedAccounts.includes(id));
  // It repeats mail, so another AI or fewer accounts make it a new question.
  const key = [status?.provider, ...allowed, event.calendarId, event.uid, event.start].join('/');
  const kept = finished.get(key);

  const ask = async () => {
    const { calendarId, uid, start } = event;
    const output = await run.start({
      kind: 'prepare',
      accountIds,
      event: { calendarId, uid, start, timezone: timezoneName() },
    });
    if (!output) return;
    if (finished.size >= MAX_KEPT) finished.delete(finished.keys().next().value!);
    finished.set(key, { text: output.text, sources: output.sources ?? [] });
  };
  useEffect(() => {
    if (!finished.has(key)) void ask();
    // Once for each event.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);

  const running = run.state === 'running';
  const text = kept?.text ?? run.text;
  const sources = kept?.sources ?? run.sources;
  const done = kept != null || run.state === 'done';
  return (
    <section className="sift-prepare" aria-label="Prepare" aria-busy={running}>
      <header>
        <h4>Before you meet</h4>
        <IconButton tip="Close" size="sm" onClick={onClose}>
          <X size={14} />
        </IconButton>
      </header>
      {text && (
        <AnswerText text={text} sources={sources} onSource={openSource} named asks="You said you would" />
      )}
      {!text && running && (
        <p className="sift-ai-wait" role="status">
          <Spinner size={12} />
          {sources.length ? `Reading ${sources.length} messages…` : 'Looking for mail with these people…'}
        </p>
      )}
      {run.error && <AiError error={run.error} onRetry={() => void ask()} />}
      {done && <Sources sources={sources} />}
      {done && (
        <footer>Written by {status?.provider ? aiName(status.provider) : 'AI'}. It can miss things.</footer>
      )}
    </section>
  );
}
