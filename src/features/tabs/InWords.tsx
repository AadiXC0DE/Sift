import { useCallback, useEffect, useRef, useState } from 'react';
import type { InboxTab } from '../../app/ipc/types';
import { readSiftError, type SiftError } from '../../lib/siftError';
import { Button } from '../../ui/Button';
import { Spinner } from '../../ui/Spinner';
import { AiError } from '../ai/AiError';
import { ai } from '../ai/ipc';
import { sorting, type Looked } from './ipc';

export interface Trial {
  running: boolean;
  error: SiftError | null;
  /** What it was tried on, or `null` before that and after the words changed. */
  looked: Looked[] | null;
  /** What to save with the tab: all of it, or only what the user said. */
  known: Looked[];
  start: (tab: InboxTab) => Promise<void>;
  say: (one: Looked, belongs: boolean) => void;
  /** The description is another one now. */
  outdate: () => void;
}

/** Trying a description on recent mail. Leaving the form stops it. */
export function useTrial(): Trial {
  const [all, setAll] = useState<Looked[]>([]);
  const [fresh, setFresh] = useState(false);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<SiftError | null>(null);
  const current = useRef<string | null>(null);
  const stop = useCallback(() => {
    if (current.current) void ai.cancel(current.current).catch(() => {});
    current.current = null;
    setRunning(false);
  }, []);
  useEffect(() => stop, [stop]);

  const said = all.filter((l) => l.byUser);
  return {
    running,
    error,
    looked: fresh ? all : null,
    known: fresh ? all : said,
    start: async (tab) => {
      stop();
      const id = crypto.randomUUID();
      current.current = id;
      setRunning(true);
      setError(null);
      try {
        const next = await sorting.try(id, tab, said);
        if (current.current !== id) return;
        setAll(next);
        setFresh(true);
      } catch (e) {
        if (current.current !== id) return;
        setError(readSiftError(e));
      }
      current.current = null;
      setRunning(false);
    },
    say: (one, belongs) => setAll((was) => was.map((l) => (l === one ? { ...l, belongs, byUser: true } : l))),
    outdate: () => {
      stop();
      setFresh(false);
      setError(null);
    },
  };
}

/** What a tab in words would have in it, for the user to correct. */
export function TryIt({
  trial,
  name,
  ai: aiName,
  disabled,
  onTry,
}: {
  trial: Trial;
  name: string;
  ai: string;
  disabled: boolean;
  onTry: () => void;
}) {
  const [missing, setMissing] = useState(false);
  const { looked, running, error, say } = trial;
  // What the user took out stays in its place, so it can be put back.
  const shown = looked?.filter((l) => l.belongs || l.byUser) ?? [];
  const others = looked?.filter((l) => !l.belongs && !l.byUser) ?? [];
  const count = shown.filter((l) => l.belongs).length;
  return (
    <section className="sift-try">
      <header>
        <Button type="button" size="sm" disabled={disabled || running} onClick={onTry}>
          {looked ? 'Try again' : 'Try it on recent mail'}
        </Button>
        {running ? (
          <span role="status">
            <Spinner /> Reading recent mail…
          </span>
        ) : (
          <span>
            {looked
              ? 'What you say here is shown to the AI as an example from now on.'
              : `Sends the newest 40 conversations in your inbox to ${aiName}.`}
          </span>
        )}
      </header>
      {error && <AiError error={error} onRetry={onTry} />}
      {looked && !running && (
        <>
          <p role="status">
            {looked.length
              ? `${count} of ${looked.length} recent conversations would be in ${name.trim() || 'this tab'}.`
              : 'There is nothing in your inbox to try it on.'}
          </p>
          <Conversations all={shown} onSay={say} />
          {others.length > 0 && (
            <button
              type="button"
              className="sift-link"
              aria-expanded={missing}
              onClick={() => setMissing(!missing)}
            >
              {missing ? 'Nothing else is missing' : 'Something is missing'}
            </button>
          )}
          {missing && <Conversations all={others} onSay={say} />}
        </>
      )}
    </section>
  );
}

function Conversations({ all, onSay }: { all: Looked[]; onSay: Trial['say'] }) {
  if (!all.length) return null;
  return (
    <ul>
      {all.map((l) => {
        const label = l.belongs ? 'Not this one' : 'Belongs here';
        const reason = l.byUser
          ? l.belongs
            ? 'You said it belongs here'
            : 'You said it doesn’t belong here'
          : l.belongs && (l.reason || 'Fits your description');
        return (
          <li key={`${l.accountId}:${l.threadId}`} data-out={(l.byUser && !l.belongs) || undefined}>
            <div>
              <span>
                <b>{l.from}</b> {l.subject || '(No subject)'}
              </span>
              {reason && <small>{reason}</small>}
            </div>
            <Button
              type="button"
              size="sm"
              aria-label={`${label}: ${l.subject || l.from}`}
              onClick={() => onSay(l, !l.belongs)}
            >
              {label}
            </Button>
          </li>
        );
      })}
    </ul>
  );
}
