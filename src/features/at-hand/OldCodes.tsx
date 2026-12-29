import { useEffect, useState } from 'react';
import { on } from '../../app/ipc/events';
import { Button } from '../../ui/Button';
import { NamedFace } from '../../ui/Panel';
import { dispatchGesture } from '../actions/dispatch';
import { atHand, type OldCode } from './ipc';

const MOST = 6;

/** Mail that was nothing but a code, and the code has expired. */
export function OldCodes({ accountIds }: { accountIds: string[] }) {
  const [codes, setCodes] = useState<OldCode[]>([]);
  const [kept, setKept] = useState<ReadonlySet<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const key = accountIds.join('\n');
  useEffect(() => {
    if (!key) return;
    let live = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const offs: (() => void)[] = [];
    const load = () =>
      void atHand
        .oldCodes(key.split('\n'))
        .then((all) => live && setCodes(all))
        .catch(() => {});
    load();
    for (const event of ['store:threads', 'facts:changed'] as const) {
      void on(event, () => {
        clearTimeout(timer);
        timer = setTimeout(load, 600);
      })
        .then((stop) => (live ? offs.push(stop) : stop()))
        .catch(() => {});
    }
    return () => {
      live = false;
      clearTimeout(timer);
      offs.forEach((off) => off());
    };
  }, [key]);

  if (!codes.length) return null;
  const senders = [...new Set(codes.map((c) => c.from))].slice(0, MOST);
  const from = (sender: string) => codes.filter((c) => c.from === sender).length;
  const chosen = codes.filter((c) => senders.includes(c.from) && !kept.has(c.from));
  const archive = async () => {
    setBusy(true);
    try {
      await dispatchGesture(
        chosen.map(({ accountId, threadId }) => ({ accountId, threadId })),
        { kind: 'archive' },
      );
    } finally {
      setBusy(false);
    }
  };
  return (
    <section aria-label="Old codes">
      <h3>Old codes</h3>
      <ul className="sift-for-you-tidy">
        {senders.map((sender) => (
          <li key={sender}>
            <label>
              <input
                type="checkbox"
                checked={!kept.has(sender)}
                onChange={(e) =>
                  setKept((k) => {
                    const next = new Set(k);
                    if (e.target.checked) next.delete(sender);
                    else next.add(sender);
                    return next;
                  })
                }
              />
              <NamedFace who={sender} size={24} />
              <span>{sender}</span>
              <small className="num">{from(sender)} expired</small>
            </label>
          </li>
        ))}
      </ul>
      <div className="sift-for-you-tidy-do">
        <Button size="sm" disabled={!chosen.length || busy} onClick={() => void archive()}>
          Archive {chosen.length === 1 ? 'it' : chosen.length || ''}
        </Button>
      </div>
    </section>
  );
}
