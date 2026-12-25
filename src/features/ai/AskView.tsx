import { useEffect, useRef, useState } from 'react';
import { create } from 'zustand';
import { X } from 'lucide-react';
import { formatMessageDate } from '../../lib/dates';
import { decodeRfc2047 } from '../../lib/rfc2047';
import { useView } from '../../stores/viewStore';
import { useUi } from '../../stores/uiStore';
import { Button } from '../../ui/Button';
import { IconButton } from '../../ui/IconButton';
import { Spinner } from '../../ui/Spinner';
import { AiError } from './AiError';
import { describeSearches, describeSources } from './answer';
import { AnswerText } from './AnswerText';
import { useAi, useAiConnected } from './aiStore';
import { ConnectFirst } from './ConnectFirst';
import type { AiSource } from './ipc';
import { useAiRun } from './useAiRun';

interface Answered {
  question: string;
  answer: string;
  searches: string[];
  sources: AiSource[];
  /** Who answered, and whose mail the answer was made from. */
  provider: string;
  accountIds: string[];
}

interface AskState {
  /** Newest first. Kept while Sift runs, never written to disk. */
  answered: Answered[];
  /** A question asked from elsewhere, waiting for the view to open. */
  pending: string | null;
  ask: (question: string) => void;
}

export const useAsk = create<AskState>((set) => ({
  answered: [],
  pending: null,
  ask: (question) => {
    set({ pending: question });
    useUi.getState().setUtility('ask');
  },
}));

const EXAMPLES = [
  'When does my next flight leave?',
  'What do I still owe people?',
  'Who sent me a contract?',
];

/** Questions about the mail on this computer, answered from the messages. */
export function AskView({ accountIds, onClose }: { accountIds: string[]; onClose: () => void }) {
  const connected = useAiConnected();
  const answered = useAsk((s) => s.answered);
  const pending = useAsk((s) => s.pending);
  const [draft, setDraft] = useState('');
  const [question, setQuestion] = useState('');
  const input = useRef<HTMLInputElement>(null);
  const run = useAiRun();

  const ask = async (text: string) => {
    const asked = text.trim();
    if (!asked) return;
    setQuestion(asked);
    setDraft('');
    const status = useAi.getState().status;
    const provider = `${status?.provider} ${status?.baseUrl}`;
    const allowed = accountIds.filter((id) => !status?.excludedAccounts.includes(id));
    // An answer repeats mail. It is only shown to the same AI again, and not
    // once one of its accounts is off limits.
    const earlier = useAsk
      .getState()
      .answered.filter((a) => a.provider === provider && a.accountIds.every((id) => allowed.includes(id)))
      .slice(0, 3)
      .reverse()
      .map((a) => ({ question: a.question, answer: a.answer }));
    const output = await run.start({ kind: 'ask', accountIds, question: asked, earlier });
    if (!output) return;
    useAsk.setState((s) => ({
      answered: [
        {
          question: asked,
          answer: output.text,
          searches: output.searches,
          sources: output.sources ?? [],
          provider,
          accountIds: allowed,
        },
        ...s.answered,
      ],
    }));
    run.reset();
  };

  useEffect(() => {
    if (!pending || !connected) return;
    useAsk.setState({ pending: null });
    void ask(pending);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pending, connected]);
  useEffect(() => input.current?.focus(), [connected]);

  const running = run.state === 'running';
  return (
    <div className="sift-ai-view">
      <header>
        <h2>Ask your mail</h2>
        <IconButton tip="Close" size="sm" onClick={onClose}>
          <X size={16} />
        </IconButton>
      </header>
      {!connected ? (
        <ConnectFirst to="ask questions about your mail" />
      ) : (
        <>
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void ask(draft);
            }}
          >
            <input
              ref={input}
              className="sift-field"
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              placeholder={answered.length ? 'Ask another question' : 'Ask a question'}
              aria-label="Question"
            />
            {running ? (
              <Button type="button" onClick={run.stop}>
                Stop
              </Button>
            ) : (
              <Button type="submit" variant="primary" disabled={!draft.trim()}>
                Ask
              </Button>
            )}
          </form>
          <div className="sift-ai-scroll">
            {run.state !== 'idle' && (
              <article aria-busy={running}>
                <h3>{question}</h3>
                <Searched searches={run.searches} />
                {run.text && <AnswerText text={run.text} sources={run.sources} onSource={openSource} />}
                {running && !run.text && (
                  <p className="sift-ai-wait" role="status">
                    <Spinner size={12} />
                    {run.sources.length
                      ? `Reading ${describeSources(run.sources)}…`
                      : run.searches.length
                        ? 'Searching your mail…'
                        : 'Working out what to search for…'}
                  </p>
                )}
                {run.error && <AiError error={run.error} onRetry={() => void ask(question)} />}
              </article>
            )}
            {answered.map((a, i) => (
              <article key={answered.length - i}>
                <h3>{a.question}</h3>
                <Searched searches={a.searches} />
                <AnswerText text={a.answer} sources={a.sources} onSource={openSource} />
                <Sources sources={a.sources} />
              </article>
            ))}
            {run.state === 'idle' && !answered.length && (
              <div className="sift-ai-examples">
                {EXAMPLES.map((example) => (
                  <button key={example} onClick={() => void ask(example)}>
                    {example}
                  </button>
                ))}
              </div>
            )}
          </div>
        </>
      )}
    </div>
  );
}

export const openSource = (s: AiSource): void =>
  useView.getState().setOpenThread({ accountId: s.accountId, threadId: s.threadId });

/** What was looked for, so a wrong answer can be understood. */
function Searched({ searches }: { searches: string[] }) {
  if (!searches.length) return null;
  return <p className="sift-ai-searched">Searched for {describeSearches(searches)}</p>;
}

export function Sources({ sources }: { sources: AiSource[] }) {
  const open = useView((s) => s.openThread?.threadId);
  if (!sources.length) return null;
  return (
    <ul className="sift-ai-rows">
      {sources.map((s) => (
        <li key={s.n}>
          <button aria-current={open === s.threadId || undefined} onClick={() => openSource(s)}>
            <span className="num">{s.n}</span>
            <b>{s.from}</b>
            <time className="num">{formatMessageDate(s.at)}</time>
            <small>
              {s.file && `${s.file} in `}
              {decodeRfc2047(s.subject) || '(No subject)'}
            </small>
          </button>
        </li>
      ))}
    </ul>
  );
}
