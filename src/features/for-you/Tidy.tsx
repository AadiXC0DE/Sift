import { useEffect, useState } from 'react';
import { on } from '../../app/ipc/events';
import type { GestureTarget } from '../../app/ipc/types';
import { useUi } from '../../stores/uiStore';
import { Avatar } from '../../ui/Avatar';
import { Button } from '../../ui/Button';
import { dispatchGesture } from '../actions/dispatch';
import { OldCodes } from '../at-hand/OldCodes';
import { cleanup, type Sender } from '../cleanup/ipc';

/** Enough mail to tell a habit from a week off. */
const OFTEN = 5;
const MOST = 6;

const never = (s: Sender): boolean =>
  s.received >= OFTEN && s.read === 0 && s.inbox > 0 && !s.needed && !s.archivedByRule && !s.unsubscribedAt;
const idOf = (s: Sender) => `${s.accountId}/${s.key}`;

/** What can go. Worked out here, without AI. */
export function Tidy({ accountIds }: { accountIds: string[] }) {
  return (
    <>
      <NeverOpened accountIds={accountIds} />
      <OldCodes accountIds={accountIds} />
    </>
  );
}

/** Senders whose mail is never opened. */
function NeverOpened({ accountIds }: { accountIds: string[] }) {
  const [senders, setSenders] = useState<Sender[]>([]);
  const [kept, setKept] = useState<ReadonlySet<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const key = accountIds.join('\n');
  useEffect(() => {
    if (!key) return;
    let live = true;
    let off = () => {};
    let timer: ReturnType<typeof setTimeout> | undefined;
    const load = () =>
      void cleanup
        .list(key.split('\n'))
        .then((all) => live && setSenders(all.filter(never).slice(0, MOST)))
        .catch(() => {});
    load();
    void on('store:threads', () => {
      clearTimeout(timer);
      timer = setTimeout(load, 600);
    })
      .then((stop) => (live ? (off = stop) : stop()))
      .catch(() => {});
    return () => {
      live = false;
      clearTimeout(timer);
      off();
    };
  }, [key]);

  if (!senders.length) return null;
  const chosen = senders.filter((s) => !kept.has(idOf(s)));
  const count = chosen.reduce((n, s) => n + s.inbox, 0);
  const archive = async () => {
    setBusy(true);
    try {
      const found = await cleanup.inbox(chosen.map(({ accountId, key: k }) => ({ accountId, key: k })));
      const targets: GestureTarget[] = found.flatMap((f) =>
        f.threadIds.map((threadId) => ({ accountId: f.accountId, threadId })),
      );
      await dispatchGesture(targets, { kind: 'archive' });
    } finally {
      setBusy(false);
    }
  };
  return (
    <section aria-label="You never open these">
      <h3>You never open these</h3>
      <ul className="sift-for-you-tidy">
        {senders.map((s) => (
          <li key={idOf(s)}>
            <label>
              <input
                type="checkbox"
                checked={!kept.has(idOf(s))}
                onChange={(e) =>
                  setKept((k) => {
                    const next = new Set(k);
                    if (e.target.checked) next.delete(idOf(s));
                    else next.add(idOf(s));
                    return next;
                  })
                }
              />
              <Avatar email={s.address} name={s.name} size={24} />
              <span>{s.name || s.address}</span>
              <small className="num">{s.inbox} in the inbox</small>
            </label>
          </li>
        ))}
      </ul>
      <div className="sift-for-you-tidy-do">
        <Button size="sm" disabled={!count || busy} onClick={() => void archive()}>
          Archive {count === 1 ? 'it' : count}
        </Button>
        <button className="sift-text-btn" onClick={() => useUi.getState().setUtility('clean_up')}>
          Unsubscribe…
        </button>
      </div>
    </section>
  );
}
