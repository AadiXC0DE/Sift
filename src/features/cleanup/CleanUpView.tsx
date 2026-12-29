import { memo, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { MailMinus, X } from 'lucide-react';
import { api } from '../../app/ipc/commands';
import { on } from '../../app/ipc/events';
import { useKeymap } from '../../keymap/engine';
import { withShortcut } from '../../keymap/format';
import { useKeymapStore } from '../../keymap/keymapStore';
import { formatRowDate } from '../../lib/dates';
import { decodeRfc2047 } from '../../lib/rfc2047';
import { useAccounts } from '../../stores/accountsStore';
import { Avatar } from '../../ui/Avatar';
import { Button } from '../../ui/Button';
import { EmptyState } from '../../ui/EmptyState';
import { IconButton } from '../../ui/IconButton';
import { hasBlockingSurface } from '../../ui/overlayStack';
import { Spinner } from '../../ui/Spinner';
import { writeUnsubscribeEmail } from '../thread-view/unsubscribe';
import {
  archive,
  archiveFromNowOn,
  canUnsubscribe,
  idOf,
  inOrder,
  markOpened,
  markUnsubscribed,
  open,
  refresh,
  select,
  stop,
  unsubscribe,
  useCleanup,
  type Archived,
  type Result,
  type Section,
} from './cleanupStore';
import type { Sender } from './ipc';

const SECTIONS: { section: Section; title?: string; note?: string }[] = [
  { section: 'main' },
  {
    section: 'needed',
    title: 'Look before you unsubscribe',
    note: 'These may also send receipts, bills or codes. Select all leaves them out.',
  },
  { section: 'left', title: 'Unsubscribed' },
];
const UNSUBSCRIBE_KEY = 'u';

/** Mailing lists, most frequent and least read first, to leave or to archive. */
export function CleanUpView({ accountIds, onClose }: { accountIds: string[]; onClose: () => void }) {
  const { rows, error, sections, results, archived, selected, run, summary, archiving } = useCleanup();
  const accounts = useAccounts((s) => s.accounts);
  const archiveKey = useKeymapStore((s) => s.keymap['list:archive']?.[0]);
  const grid = useRef<HTMLDivElement>(null);
  const anchor = useRef<string | null>(null);
  const [cursor, setCursor] = useState<string | null>(null);

  const scope = accountIds.join();
  useEffect(() => {
    void open(scope ? scope.split(',') : []);
  }, [scope]);
  useEffect(() => {
    let live = true;
    let off = () => {};
    let pending: ReturnType<typeof setTimeout> | undefined;
    // A sync announces conversations in bursts; one count per burst is enough.
    on('store:threads', () => {
      clearTimeout(pending);
      pending = setTimeout(() => void refresh(), 400);
    })
      .then((unlisten) => (live ? (off = unlisten) : unlisten()))
      .catch(() => {});
    return () => {
      live = false;
      clearTimeout(pending);
      off();
    };
  }, []);

  const ordered = useMemo(() => inOrder(rows ?? [], sections), [rows, sections]);
  const ids = useMemo(() => ordered.map(idOf), [ordered]);
  const main = useMemo(
    () => ordered.filter((s) => (sections[idOf(s)] ?? 'main') === 'main'),
    [ordered, sections],
  );
  const neverRead = main.filter((s) => s.received > 0 && s.read === 0 && !s.unsubscribedAt);
  const chosen = ordered.filter((s) => selected.has(idOf(s)));
  const toLeave = chosen.filter((s) => canUnsubscribe(s, results[idOf(s)]));
  const toArchive = chosen.reduce((n, s) => n + s.inbox, 0);
  const allSelected = main.length > 0 && main.every((s) => selected.has(idOf(s)));
  const current = cursor && ids.includes(cursor) ? cursor : (ids[0] ?? null);

  const focusRow = (id: string | null) => {
    if (!id) return;
    setCursor(id);
    grid.current?.querySelector<HTMLElement>(`[data-id="${CSS.escape(id)}"]`)?.focus();
  };
  // The keys work as soon as there is something to use them on.
  const filled = !!rows?.length;
  useEffect(() => {
    if (filled && !hasBlockingSurface()) focusRow(current);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [filled, scope]);

  const move = (by: number, extend = false) => {
    const next = ids[Math.max(0, Math.min(ids.length - 1, ids.indexOf(current ?? '') + by))];
    if (!next) return;
    if (extend && current) select([current, next], true);
    focusRow(next);
  };
  const toggle = (id: string, range: boolean) => {
    const from = range && anchor.current ? ids.indexOf(anchor.current) : -1;
    const to = ids.indexOf(id);
    if (from >= 0) select(ids.slice(Math.min(from, to), Math.max(from, to) + 1), true);
    else select([id], !selected.has(id));
    anchor.current = id;
    focusRow(id);
  };
  // Rows are drawn once and keep their callback, so it has to find the newest.
  const latest = useRef(toggle);
  latest.current = toggle;
  const onToggle = useCallback((id: string, range: boolean) => latest.current(id, range), []);
  /** The keys act on the selection, or on the current row without one. */
  const subject = () => (chosen.length ? chosen : ordered.filter((s) => idOf(s) === current));

  useKeymap('list', {
    focusNext: () => move(1),
    focusPrev: () => move(-1),
    extendDown: () => move(1, true),
    extendUp: () => move(-1, true),
    toggleSelect: () => current && toggle(current, false),
    selectAll: () => select(main.map(idOf), true),
    archive: () => void archive(subject()),
  });
  const onKey = useRef<(e: KeyboardEvent) => void>(() => {});
  onKey.current = (e) => {
    if (e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey || hasBlockingSurface()) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest('input, textarea, select, [contenteditable]')) return;
    if (e.key === UNSUBSCRIBE_KEY) void unsubscribe(subject());
    else if (e.key === ' ' && current && target?.dataset.id) toggle(current, e.shiftKey);
    else return;
    e.preventDefault();
  };
  useEffect(() => {
    const listener = (e: KeyboardEvent) => onKey.current(e);
    window.addEventListener('keydown', listener);
    return () => window.removeEventListener('keydown', listener);
  }, []);

  return (
    <div className="sift-cleanup">
      <header>
        <h2>Clean up</h2>
        <IconButton tip="Close" size="sm" onClick={onClose}>
          <X size={16} />
        </IconButton>
      </header>
      {error && (
        <p className="sift-cleanup-note" role="alert">
          Could not count your mail: {error}
          <button className="sift-link" onClick={() => void open(accountIds)}>
            Try again
          </button>
        </p>
      )}
      {!rows && !error && (
        <p className="sift-cleanup-note" role="status">
          <Spinner size={12} /> Counting your mail…
        </p>
      )}
      {rows?.length === 0 && (
        <EmptyState
          icon={<MailMinus size={20} strokeWidth={1.6} />}
          line="No mailing list wrote to you in the last 90 days."
        />
      )}
      {filled && (
        <>
          <div className="sift-cleanup-bar">
            <span role="status">
              {run
                ? `Unsubscribing: ${run.done} of ${run.total} done`
                : [selected.size > 0 && `${selected.size} selected.`, summary].filter(Boolean).join(' ') ||
                  'What you get often and never read comes first.'}
            </span>
            {run ? (
              <button className="sift-link" disabled={run.stop} onClick={stop}>
                Stop
              </button>
            ) : selected.size > 0 ? (
              <button className="sift-link" onClick={() => select([...selected], false)}>
                Clear
              </button>
            ) : (
              neverRead.length > 0 && (
                <button className="sift-link" onClick={() => select(neverRead.map(idOf), true)}>
                  Select the {neverRead.length} you never read
                </button>
              )
            )}
            <div>
              <Button
                disabled={!toLeave.length || !!run}
                title={withShortcut('Unsubscribe', UNSUBSCRIBE_KEY)}
                onClick={() => void unsubscribe(toLeave)}
              >
                Unsubscribe
              </Button>
              <Button
                disabled={!toArchive || archiving}
                title={withShortcut('Archive what is in the inbox', archiveKey)}
                onClick={() => void archive(chosen)}
              >
                {toArchive ? `Archive ${toArchive} in inbox` : 'Archive'}
              </Button>
            </div>
          </div>
          <div className="sift-cleanup-scroll">
            <div role="grid" aria-label="Mailing lists" aria-multiselectable ref={grid}>
              <div role="rowgroup" className="sift-cleanup-head">
                <div role="row" className="sift-cleanup-row">
                  <span role="columnheader">
                    <input
                      type="checkbox"
                      aria-label="Select all"
                      checked={allSelected}
                      ref={(el) => {
                        if (el) el.indeterminate = !allSelected && main.some((s) => selected.has(idOf(s)));
                      }}
                      onChange={() => {
                        select(main.map(idOf), !allSelected);
                        focusRow(current);
                      }}
                    />
                  </span>
                  <span role="columnheader">Sender</span>
                  <span role="columnheader">90 days</span>
                  <span role="columnheader">Read</span>
                  <span role="columnheader">Inbox</span>
                  <span role="columnheader">Last</span>
                </div>
              </div>
              {SECTIONS.map(({ section, title, note }) => {
                const own = ordered.filter((s) => (sections[idOf(s)] ?? 'main') === section);
                if (!own.length) return null;
                return (
                  <div role="rowgroup" key={section}>
                    {title && (
                      <div role="row" className="sift-cleanup-heading">
                        <div role="gridcell">
                          <h3>{title}</h3>
                          {note && <p>{note}</p>}
                        </div>
                      </div>
                    )}
                    {own.map((s) => {
                      const id = idOf(s);
                      const account =
                        accountIds.length > 1 ? accounts.find((a) => a.id === s.accountId)?.email : undefined;
                      return (
                        <Row
                          key={id}
                          sender={s}
                          account={account}
                          result={results[id]}
                          archived={archived[id]}
                          selected={selected.has(id)}
                          current={id === current}
                          onToggle={onToggle}
                        />
                      );
                    })}
                  </div>
                );
              })}
            </div>
          </div>
        </>
      )}
    </div>
  );
}

interface RowProps {
  sender: Sender;
  /** The account it writes to, when several are shown. */
  account?: string;
  result?: Result;
  archived?: Archived;
  selected: boolean;
  current: boolean;
  onToggle: (id: string, range: boolean) => void;
}

const Row = memo(function Row(props: RowProps) {
  const { sender: s, account, result, archived, selected, current, onToggle } = props;
  const name = decodeRfc2047(s.name);
  const tab = current ? 0 : -1;
  return (
    <div
      role="row"
      className="sift-cleanup-row"
      data-id={idOf(s)}
      aria-selected={selected}
      tabIndex={tab}
      onClick={(e) => {
        if (!(e.target as HTMLElement).closest('button')) onToggle(idOf(s), e.shiftKey);
      }}
    >
      <span role="gridcell">
        <input type="checkbox" tabIndex={-1} aria-label={`Select ${name}`} checked={selected} readOnly />
      </span>
      <span className="sift-cleanup-face" aria-hidden>
        <Avatar email={s.address} name={name} size={28} />
      </span>
      <b role="gridcell" title={name}>
        {name}
      </b>
      <span role="gridcell" className="num">
        {s.received}
      </span>
      <span role="gridcell" className="num">
        {s.read}
      </span>
      <span role="gridcell" className="num">
        {s.inbox}
      </span>
      <span role="gridcell" className="num">
        {s.lastAt ? formatRowDate(s.lastAt) : ''}
      </span>
      <div role="gridcell">
        <Status sender={s} account={account} result={result} archived={archived} tab={tab} />
        <span className="sift-cleanup-actions">
          {canUnsubscribe(s, result) && !result && (
            <button className="sift-link" tabIndex={tab} onClick={() => void unsubscribe([s])}>
              Unsubscribe{s.stillWrites && ' again'}
            </button>
          )}
          {s.inbox > 0 && (
            <button className="sift-link" tabIndex={tab} onClick={() => void archive([s])}>
              Archive {s.inbox}
            </button>
          )}
        </span>
      </div>
    </div>
  );
});

const hostOf = (url: string): string => {
  try {
    return new URL(url).hostname.replace(/^www\./, '');
  } catch {
    return 'its website';
  }
};

/** The second line of a row: who it is, or what happened and what is next. */
function Status({
  sender: s,
  account,
  result,
  archived,
  tab,
}: Pick<RowProps, 'sender' | 'account' | 'result' | 'archived'> & { tab: number }) {
  const link = (label: string, run: () => void) => (
    <button className="sift-link" tabIndex={tab} onClick={run}>
      {label}
    </button>
  );
  const newMail = s.archivedByRule
    ? 'New mail is archived.'
    : link('Archive new mail', () => void archiveFromNowOn(s));
  const finished = link('Mark as unsubscribed', () => void markUnsubscribed(s));
  const id = idOf(s);
  // An undo puts the mail back, and takes this with it.
  const moved = archived && 'messages' in archived && s.inbox === 0 ? archived.messages : 0;

  let text: React.ReactNode;
  switch (result?.state) {
    case 'waiting':
      text = 'Waiting';
      break;
    case 'working':
      text = 'Unsubscribing…';
      break;
    case 'done':
      text = 'Unsubscribed.';
      break;
    case 'website':
      text = (
        <>
          {result.detail} Needs its website.{' '}
          {link(`Open ${hostOf(result.url)}`, () => {
            void api.app_open_url(result.url);
            markOpened(id);
          })}
          {result.opened && finished}
        </>
      );
      break;
    case 'email':
      text = (
        <>
          Needs an email from you.{' '}
          {link('Write it', () => {
            writeUnsubscribeEmail(s.accountId, result.mailto);
            markOpened(id);
          })}
          {result.opened && finished}
        </>
      );
      break;
    case 'failed':
      text = (
        <>
          <span data-failed>Failed.</span> {result.detail}{' '}
          {result.retry ? link('Try again', () => void unsubscribe([s])) : newMail}
        </>
      );
      break;
    default:
      text = (
        <>
          {s.address}
          {account && ` to ${account}`}
          {s.archivedByRule && !s.unsubscribedAt && '. New mail is archived.'}
        </>
      );
      if (s.unsubscribedAt) {
        const when = `Unsubscribed ${formatDay(s.unsubscribedAt)}`;
        text = s.stillWrites ? (
          <>
            {when}, but it still writes. {newMail}
          </>
        ) : (
          `${when}.`
        );
      }
  }
  return (
    <span className="sift-cleanup-status">
      {archived && 'error' in archived && `Not archived: ${archived.error} `}
      {moved > 0 && `${moved} archived. `}
      {(!moved || result || s.unsubscribedAt) && text}
    </span>
  );
}

/** `today`, or `on 3 May`. */
function formatDay(at: number): string {
  const [day, now] = [new Date(at), new Date()];
  if (day.toDateString() === now.toDateString()) return 'today';
  const year = day.getFullYear() === now.getFullYear() ? undefined : 'numeric';
  return `on ${day.toLocaleDateString(undefined, { day: 'numeric', month: 'short', year })}`;
}
