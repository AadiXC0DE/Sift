import { useCallback, useEffect, useRef, useState } from 'react';
import { api } from '../../app/ipc/commands';
import { on } from '../../app/ipc/events';
import { useUi } from '../../stores/uiStore';
import { useAiConnected } from '../ai/aiStore';
import { usePrepares } from '../prepared/state';
import type { SplitCounts } from '../../app/ipc/types';
import type { Place } from '../tabs/tabsStore';

/** The parts of the inbox, each with its own unread count. */
export function SplitTabs({
  accountIds,
  places,
  value,
  onChange,
  extras = false,
}: {
  accountIds: string[];
  places: Place[];
  /** `waiting`, or the id of a place; `null` is the whole inbox. */
  value: string | null;
  onChange: (id: string | null) => void;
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
  }, [key, places]);

  const unread = (id: string | null): number =>
    id === null || !counts ? 0 : ((counts as unknown as Record<string, number>)[id] ?? counts.tabs[id] ?? 0);
  // More tabs than fit are scrolled; the one that is open is always in sight.
  const row = useRef<HTMLDivElement>(null);
  const [hidden, setHidden] = useState({ before: false, after: false });
  const look = useCallback(() => {
    const el = row.current;
    if (!el) return;
    const before = el.scrollLeft > 1;
    const after = el.scrollLeft + el.clientWidth < el.scrollWidth - 1;
    setHidden((was) => (was.before === before && was.after === after ? was : { before, after }));
  }, []);
  useEffect(() => {
    if (typeof ResizeObserver === 'undefined' || !row.current) return;
    const observer = new ResizeObserver(look);
    observer.observe(row.current);
    return () => observer.disconnect();
  }, [look]);
  useEffect(look, [look, places, counts]);
  useEffect(() => {
    row.current
      ?.querySelector('[aria-pressed="true"]')
      ?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  }, [value, places]);

  return (
    <div className="sift-splits" role="group" aria-label="Inbox split">
      <div
        className="sift-splits-places"
        ref={row}
        onScroll={look}
        data-before={hidden.before || undefined}
        data-after={hidden.after || undefined}
      >
        {places.map((p) => (
          <button key={p.id} aria-pressed={value === p.id} onClick={() => onChange(p.id)}>
            {p.label}
            {!!unread(p.id) && <span className="num">{unread(p.id)}</span>}
          </button>
        ))}
      </div>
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
