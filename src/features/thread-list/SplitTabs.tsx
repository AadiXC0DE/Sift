import { useEffect, useState } from 'react';
import { api } from '../../app/ipc/commands';
import { on } from '../../app/ipc/events';
import { useUi } from '../../stores/uiStore';
import { useAiConnected } from '../ai/aiStore';
import { usePrepares } from '../prepared/state';
import type { InboxSplit, SplitCounts } from '../../app/ipc/types';

export const SPLITS: { value: InboxSplit; label: string }[] = [
  { value: 'people', label: 'People' },
  { value: 'notifications', label: 'Notifications' },
  { value: 'newsletters', label: 'Newsletters' },
];

const WHOLE = [{ value: null, label: 'Inbox' }];

/** The parts of the split inbox, each with its own unread count. */
export function SplitTabs({
  accountIds,
  split = true,
  value,
  onChange,
  extras = false,
}: {
  accountIds: string[];
  /** False when the inbox is one list; then only what waits is set apart. */
  split?: boolean;
  /** `null` is the whole inbox. */
  value: InboxSplit | null;
  onChange: (split: InboxSplit | null) => void;
  /** Offer “Catch up” when enough people wrote, and “Clean up” beside newsletters. */
  extras?: boolean;
}) {
  const connected = useAiConnected();
  const prepares = usePrepares();
  const [counts, setCounts] = useState<SplitCounts | null>(null);
  const key = accountIds.join(',');
  useEffect(() => {
    let live = true;
    let pending: ReturnType<typeof setTimeout> | undefined;
    const load = () => {
      pending = undefined;
      api
        .split_counts(key ? key.split(',') : [])
        .then((next) => live && setCounts(next))
        .catch(() => {});
    };
    load();
    let off = () => {};
    // A sync announces threads in bursts; one recount per burst is enough.
    on('store:threads', () => {
      pending ??= setTimeout(load, 250);
    })
      .then((unlisten) => (live ? (off = unlisten) : unlisten()))
      .catch(() => {});
    return () => {
      live = false;
      clearTimeout(pending);
      off();
    };
  }, [key]);

  return (
    <div className="sift-splits" role="group" aria-label="Inbox split">
      {(split ? SPLITS : WHOLE).map((s) => (
        <button key={s.value} aria-pressed={value === s.value} onClick={() => onChange(s.value)}>
          {s.label}
          {s.value && !!counts?.[s.value] && <span className="num">{counts[s.value]}</span>}
        </button>
      ))}
      {extras && prepares && (
        <div className="sift-splits-waiting">
          <button aria-pressed={value === 'waiting'} onClick={() => onChange('waiting')}>
            Waiting for you
            {!!counts?.waiting && <span className="num">{counts.waiting}</span>}
          </button>
        </div>
      )}
      {extras && connected && !prepares && value === 'people' && (counts?.people ?? 0) > 2 && (
        <button className="sift-splits-extra" onClick={() => useUi.getState().setUtility('catch_up')}>
          Catch up
        </button>
      )}
      {extras && value === 'newsletters' && (
        <button className="sift-splits-extra" onClick={() => useUi.getState().setUtility('clean_up')}>
          Clean up
        </button>
      )}
    </div>
  );
}
