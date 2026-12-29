import { useEffect, useState } from 'react';
import { on } from '../../app/ipc/events';
import { readSiftError } from '../../lib/siftError';
import { useUi } from '../../stores/uiStore';
import { aiName, useAi } from '../ai/aiStore';
import { ruleCalls, type RulesStatus } from './ipc';

/** Kept current while the page is open. `apply` is for a change made here. */
export function useRulesStatus(): [RulesStatus | null, (next: RulesStatus) => void] {
  const provider = useAi((s) => s.status?.provider ?? null);
  const [status, setStatus] = useState<RulesStatus | null>(null);
  useEffect(() => {
    let live = true;
    let off = () => {};
    const load = () =>
      ruleCalls.status().then(
        (next) => live && setStatus(next),
        () => {},
      );
    void load();
    on('rules:changed', () => void load())
      .then((unlisten) => (live ? (off = unlisten) : unlisten()))
      .catch(() => {});
    return () => {
      live = false;
      off();
    };
  }, [provider]);
  return [status, setStatus];
}

/** Under the rules that need an AI: who reads for them, or in one sentence why nobody does. */
export function RulesState({
  status,
  onChange,
}: {
  status: RulesStatus;
  onChange: (next: RulesStatus) => void;
}) {
  const provider = useAi((s) => s.status?.provider ?? null);
  const [error, setError] = useState<string | null>(null);
  const link = (label: string, run: () => void) => (
    <button className="sift-link" onClick={run}>
      {label}
    </button>
  );
  const apply = (change: Promise<RulesStatus>) =>
    void change.then(
      (next) => {
        setError(null);
        onChange(next);
        void useAi.getState().load();
      },
      (e) => setError(readSiftError(e).message),
    );
  return (
    <p role="status" className="sift-rules-state">
      {!provider ? (
        <>
          Rules in words are waiting, because no AI is connected.{' '}
          {link('Choose an AI', () => useUi.getState().openSettings('AI'))}
        </>
      ) : !status.agreed ? (
        <>
          Rules in words are waiting, because {aiName(provider)} hasn’t been allowed to read for them. It
          would get the sender, the subject and the first 1,000 characters of new mail that passes the other
          lines of such a rule, and the conversation where a reply should be ready.{' '}
          {link(`Let ${aiName(provider)} read it`, () => apply(ruleCalls.agree()))}
        </>
      ) : status.paused ? (
        <>
          Rules in words are paused: {status.paused} Mail of the last day is looked at afterwards.{' '}
          {link('Try again', () => apply(ruleCalls.retry()))}
        </>
      ) : status.used >= status.limit ? (
        `The ${status.limit} messages for today are used up. Rules in words go on tomorrow.`
      ) : (
        `${aiName(provider)} reads for the rules in words. ${status.used} of at most ${status.limit} messages today.`
      )}
      {error && <span role="alert"> {error}</span>}
    </p>
  );
}
