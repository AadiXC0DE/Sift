import { useEffect, useState } from 'react';
import { on } from '../../app/ipc/events';
import { readSiftError } from '../../lib/siftError';
import { useUi } from '../../stores/uiStore';
import { aiName, useAi } from '../ai/aiStore';
import { sorting, type SortingStatus } from './ipc';

/** Under the tabs in words: who sorts them, or in one sentence why nobody does. */
export function SortingState() {
  const provider = useAi((s) => s.status?.provider ?? null);
  const [status, setStatus] = useState<SortingStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const apply = (change: Promise<SortingStatus>) =>
    void change.then(
      (next) => {
        setError(null);
        setStatus(next);
      },
      (e) => setError(readSiftError(e).message),
    );
  // The count goes up while the page is open.
  useEffect(() => {
    let live = true;
    let off = () => {};
    const load = () =>
      sorting.status().then(
        (next) => live && setStatus(next),
        () => {},
      );
    void load();
    on('sorting:changed', () => void load())
      .then((unlisten) => (live ? (off = unlisten) : unlisten()))
      .catch(() => {});
    return () => {
      live = false;
      off();
    };
  }, [provider]);

  if (!status) return null;
  const link = (label: string, run: () => void) => (
    <button className="sift-link" onClick={run}>
      {label}
    </button>
  );
  return (
    <p role="status">
      {!provider ? (
        <>
          New mail isn’t sorted, because no AI is connected.{' '}
          {link('Choose an AI', () => useUi.getState().openSettings('AI'))}
        </>
      ) : !status.agreed ? (
        <>
          New mail isn’t sorted, because {aiName(provider)} hasn’t been allowed to. It would get the sender,
          the subject and the first lines of new mail in your inbox.{' '}
          {link(`Sort with ${aiName(provider)}`, () => apply(sorting.agree()))}
        </>
      ) : status.paused ? (
        <>
          Sorting is paused: {status.paused} {link('Try again', () => apply(sorting.retry()))}
        </>
      ) : status.used >= status.limit ? (
        `The ${status.limit} messages for today are used up. Sorting goes on tomorrow.`
      ) : (
        `New mail is sorted by ${aiName(provider)}. ${status.used} of at most ${status.limit} messages used today.`
      )}
      {error && <span role="alert"> {error}</span>}
    </p>
  );
}
