import { useCallback, useEffect, useRef, useState } from 'react';
import { formatRowDate } from '../../lib/dates';
import { decodeRfc2047 } from '../../lib/rfc2047';
import { readSiftError, type SiftError } from '../../lib/siftError';
import { Button } from '../../ui/Button';
import { Spinner } from '../../ui/Spinner';
import { AiError } from '../ai/AiError';
import { ai } from '../ai/ipc';
import type { MailRuleInput } from '../mail-utilities/ipc';
import { ruleCalls, type Trial, type Tried } from './ipc';
import { say, show, type Shown } from './trial';

export interface RuleTrial {
  running: boolean;
  error: SiftError | null;
  /** The last result, or `null` before that and after the rule changed. */
  result: Trial | null;
  shown: Shown[];
  /** What the user said, to save with the rule. */
  said: Tried[];
  start: (rule: MailRuleInput) => Promise<void>;
  say: (threadId: string, fits: boolean) => void;
  /** The rule is another one now. */
  outdate: () => void;
}

/** Trying a rule on recent mail. Leaving the form stops it. */
export function useRuleTrial(): RuleTrial {
  const [result, setResult] = useState<Trial | null>(null);
  const [shown, setShown] = useState<Shown[]>([]);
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

  const said = shown.map((s) => s.tried).filter((t) => t.byUser);
  return {
    running,
    error,
    result: fresh ? result : null,
    shown,
    said,
    start: async (rule) => {
      stop();
      const id = crypto.randomUUID();
      current.current = id;
      setRunning(true);
      setError(null);
      try {
        const next = await ruleCalls.try(id, rule, said);
        if (current.current !== id) return;
        setShown(show(next.tried, result?.tried ?? null));
        setResult(next);
        setFresh(true);
      } catch (e) {
        if (current.current !== id) return;
        setError(readSiftError(e));
      }
      current.current = null;
      setRunning(false);
    },
    say: (threadId, fits) => setShown((all) => say(all, threadId, fits)),
    outdate: () => {
      stop();
      setFresh(false);
      setError(null);
    },
  };
}

/** What the rule would have done lately, for the user to put right. */
export function TryRule({
  trial,
  ai: aiName,
  narrowed,
  disabled,
  onTry,
}: {
  trial: RuleTrial;
  /** Whose AI decides, for a rule in words. */
  ai: string | null;
  /** Exact conditions are checked first. */
  narrowed: boolean;
  disabled: boolean;
  onTry: () => void;
}) {
  const { result, running, error } = trial;
  const fits = trial.shown.filter((s) => s.fits);
  const near = trial.shown.filter((s) => !s.fits);
  const count = trial.shown.filter((s) => s.tried.fit === 'yes').length;
  const more = result ? result.fits - fits.length : 0;
  return (
    <section className="sift-try sift-rule-try" aria-label="Try it">
      <header>
        <Button type="button" size="sm" disabled={disabled || running} onClick={onTry}>
          {result ? 'Try again' : 'Try it on recent mail'}
        </Button>
        {running ? (
          <span role="status">
            <Spinner /> {aiName ? `${aiName} is reading…` : 'Looking…'}
          </span>
        ) : (
          <span>
            {result
              ? 'Nothing was changed.'
              : aiName
                ? `Sends up to 40 recent conversations${narrowed ? ' that pass the lines above' : ''} to ${aiName}. Nothing is changed.`
                : 'Nothing is changed.'}
          </span>
        )}
      </header>
      {error && <AiError error={error} onRetry={onTry} />}
      {result && !running && (
        <>
          <p role="status">
            {result.looked === 0
              ? 'There is no recent mail to try it on.'
              : aiName
                ? `It fits ${count} of ${result.looked} recent conversations.`
                : `It fits ${count + more} of the newest ${result.looked} conversations.`}
          </p>
          <Conversations all={fits} teach={aiName !== null} onSay={trial.say} />
          {more > 0 && <p>And {more} more.</p>}
          {near.length > 0 && (
            <>
              <h4>Just missed</h4>
              <Conversations all={near} teach={aiName !== null} onSay={trial.say} />
            </>
          )}
          {aiName && trial.said.length > 0 && <p>What you say here goes along as an example from now on.</p>}
        </>
      )}
    </section>
  );
}

function Conversations({
  all,
  teach,
  onSay,
}: {
  all: Shown[];
  teach: boolean;
  onSay: (threadId: string, fits: boolean) => void;
}) {
  if (!all.length) return null;
  return (
    <ul>
      {all.map(({ tried: t, fits, change }) => {
        const subject = decodeRfc2047(t.subject) || '(No subject)';
        const now = t.fit === 'yes';
        const reason = t.byUser
          ? now
            ? 'You said it fits'
            : 'You said it doesn’t fit'
          : [change === 'new' && 'Fits now', change === 'gone' && 'No longer fits', t.reason]
              .filter(Boolean)
              .join(': ');
        const button = (label: string, value: boolean) => (
          <button
            type="button"
            aria-label={`${label}: ${subject}`}
            aria-pressed={t.byUser && now === value}
            onClick={() => onSay(t.threadId, value)}
          >
            {label}
          </button>
        );
        return (
          <li key={t.threadId} data-out={(t.byUser && fits && !now) || undefined}>
            <div>
              <span>
                <b>{t.from}</b> {subject}
              </span>
              {reason && <small data-change={change ?? undefined}>{reason}</small>}
            </div>
            <time className="num">{formatRowDate(t.at)}</time>
            {teach && (
              <span className="sift-rule-say">
                {fits ? (
                  <>
                    {button('Right', true)}
                    {button('Wrong', false)}
                  </>
                ) : (
                  button('Should fit', true)
                )}
              </span>
            )}
          </li>
        );
      })}
    </ul>
  );
}
