import { useCallback, useEffect, useState } from 'react';
import { ChevronLeft } from 'lucide-react';
import { on } from '../../app/ipc/events';
import { formatRowDate } from '../../lib/dates';
import { decodeRfc2047 } from '../../lib/rfc2047';
import { readSiftError } from '../../lib/siftError';
import { useUi } from '../../stores/uiStore';
import { useView } from '../../stores/viewStore';
import { Button } from '../../ui/Button';
import type { MailRule } from '../mail-utilities/ipc';
import { canUndo, describeEntry } from './did';
import { undoRules } from './DidByRules';
import { ruleCalls, type LogEntry } from './ipc';

/** Everything one rule did in the last ninety days, and one click to take it back. */
export function RuleLog({ rule, onClose }: { rule: MailRule; onClose: () => void }) {
  const [entries, setEntries] = useState<LogEntry[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const load = useCallback(
    () =>
      ruleCalls.log(rule.accountId, rule.id).then(
        (next) => {
          setEntries(next);
          setError(null);
        },
        (e) => setError(readSiftError(e).message),
      ),
    [rule.accountId, rule.id],
  );
  useEffect(() => {
    let live = true;
    let off = () => {};
    void load();
    on('rules:changed', () => void load())
      .then((unlisten) => (live ? (off = unlisten) : unlisten()))
      .catch(() => {});
    return () => {
      live = false;
      off();
    };
  }, [load]);

  const undo = async (ids: number[]) => {
    setAsking(false);
    setBusy(true);
    await undoRules(ids);
    await load();
    setBusy(false);
  };
  const open = (entry: LogEntry) => {
    useUi.getState().closeSettings();
    useView.getState().setOpenThread({ accountId: entry.accountId, threadId: entry.threadId });
  };
  const undoable = (entries ?? []).filter(canUndo).map((e) => e.id);
  return (
    <section className="sift-rule-log" aria-label={`What ${rule.name} did`}>
      <header>
        <button className="sift-link" onClick={onClose} autoFocus>
          <ChevronLeft size={14} aria-hidden /> Rules
        </button>
        <h3>{rule.name}</h3>
        {undoable.length > 1 && !asking && (
          <Button size="sm" disabled={busy} onClick={() => setAsking(true)}>
            Undo all
          </Button>
        )}
      </header>
      {asking && (
        <div role="alertdialog" aria-label="Undo all" className="sift-confirm">
          <span>
            Undo {undoable.length} things? Labels come off again and mail goes back to the inbox. The rule
            stays on.
          </span>
          <Button size="sm" onClick={() => setAsking(false)}>
            Leave it
          </Button>
          <Button size="sm" variant="primary" autoFocus onClick={() => void undo(undoable)}>
            Undo all
          </Button>
        </div>
      )}
      {error && <p role="alert">{error}</p>}
      {!entries && !error && <p role="status">Loading…</p>}
      {entries?.length === 0 && (
        <p>It hasn’t done anything yet. What it does is listed here for 90 days, and can be undone.</p>
      )}
      {!!entries?.length && (
        <ul>
          {entries.map((e) => {
            const subject = decodeRfc2047(e.subject) || '(No subject)';
            return (
              <li key={e.id} data-undone={e.undone || undefined}>
                <button onClick={() => open(e)}>
                  <span>
                    <b>{e.from}</b> {subject}
                  </span>
                  <small>{describeEntry(e)}</small>
                  {e.reason && <small>Because: {e.reason}</small>}
                  {!e.undone && e.stays && <small>Can’t be undone. {e.stays}</small>}
                </button>
                <time className="num">{formatRowDate(e.at)}</time>
                {e.undone ? (
                  <span>Undone</span>
                ) : canUndo(e) ? (
                  <Button
                    size="sm"
                    disabled={busy}
                    aria-label={`Undo: ${subject}`}
                    onClick={() => void undo([e.id])}
                  >
                    Undo
                  </Button>
                ) : (
                  <span />
                )}
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
