import { useEffect, useState } from 'react';
import { on } from '../../app/ipc/events';
import { readSiftError } from '../../lib/siftError';
import { Switch } from '../../ui/Switch';
import { aiName, useAi } from '../ai/aiStore';
import { ai, type AiStatus } from '../ai/ipc';
import { prepared } from './ipc';

const LIMITS = [25, 50, 100, 200, 500];

/** Settings → AI: the one thing Sift sends without being asked each time. */
export function PrepareSettings({ status }: { status: AiStatus }) {
  const [error, setError] = useState<string | null>(null);
  const { used, paused } = status.prepared;
  const limits = LIMITS.includes(status.prepareLimit)
    ? LIMITS
    : [...LIMITS, status.prepareLimit].sort((a, b) => a - b);
  const apply = (change: Promise<AiStatus>) =>
    void change.then(
      (next) => {
        setError(null);
        useAi.getState().apply(next);
      },
      (e) => setError(readSiftError(e).message),
    );

  // The count goes up while the page is open.
  useEffect(() => {
    let live = true;
    let off = () => {};
    on('prepared:changed', () => void useAi.getState().load())
      .then((unlisten) => (live ? (off = unlisten) : unlisten()))
      .catch(() => {});
    return () => {
      live = false;
      off();
    };
  }, []);

  return (
    <>
      <div className="sift-setting">
        <span className="sift-ai-style">
          Prepare new mail
          <small>
            Sends new mail from people to {aiName(status.provider!)} as it arrives, starting with your 25
            newest unread, and other recent mail from people when you open it. The list then says what each
            one wants, and replies are ready. If a reply needs it, other mail with the fact and the hours
            you’re taken go along.
          </small>
        </span>
        <Switch
          checked={status.prepareInbox}
          ariaLabel="Prepare new mail"
          onChange={(prepareInbox) => apply(ai.update({ prepareInbox }))}
        />
      </div>
      {status.prepareInbox && (
        <label className="sift-setting">
          <span className="sift-ai-style">
            Messages a day, at most
            <small>{used === 1 ? '1 used today' : `${used} used today`}</small>
          </span>
          <select
            className="sift-select"
            value={status.prepareLimit}
            onChange={(e) => apply(ai.update({ prepareLimit: Number(e.target.value) }))}
          >
            {limits.map((n) => (
              <option key={n} value={n}>
                {n}
              </option>
            ))}
          </select>
        </label>
      )}
      {status.prepareInbox && paused && (
        <p role="status">
          Paused: {paused}{' '}
          <button className="sift-link" onClick={() => apply(prepared.retry())}>
            Try again
          </button>
        </p>
      )}
      {error && <p role="alert">{error}</p>}
    </>
  );
}
