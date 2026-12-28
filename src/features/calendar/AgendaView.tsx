import { useEffect, useMemo, useRef, useState } from 'react';
import { X } from 'lucide-react';
import { api } from '../../app/ipc/commands';
import { readSiftError } from '../../lib/siftError';
import { useAccounts } from '../../stores/accountsStore';
import { useUi } from '../../stores/uiStore';
import { Button } from '../../ui/Button';
import { IconButton } from '../../ui/IconButton';
import { ownAddresses } from '../addresses/senders';
import { useAiConnected } from '../ai/aiStore';
import { ComingRow } from '../at-hand/ComingRow';
import { useAtHand } from '../at-hand/store';
import { inCalendar } from '../at-hand/words';
import { hasCalendar, useCalendar } from './calendarStore';
import {
  byDay,
  clock,
  clockRange,
  dateOf,
  dayHeading,
  dayKey,
  guestText,
  nowIndex,
  startOfDay,
  timeOn,
  whenText,
} from './days';
import { calendar, type AgendaEvent, type Answer, type Times } from './ipc';
import { DAYS, rowKey, useOpenEvent } from './openEvent';
import { Prepare } from './Prepare';

/**
 * Today and the week after it, from the calendars the user added, with what
 * their mail says about these days.
 */
export function AgendaView({ accountIds, onClose }: { accountIds: string[]; onClose: () => void }) {
  const status = useCalendar((s) => s.status);
  const version = useCalendar((s) => s.version);
  const connected = useCalendar(hasCalendar);
  const [events, setEvents] = useState<AgendaEvent[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const now = useNow();
  const today = startOfDay(now);

  useEffect(() => {
    if (!connected) return;
    let live = true;
    calendar.agenda(today, startOfDay(today, DAYS)).then(
      (found) => {
        if (!live) return;
        setEvents(found);
        setError(null);
      },
      (e) => live && setError(readSiftError(e).message),
    );
    return () => {
      live = false;
    };
  }, [connected, version, today]);

  const refresh = async () => {
    setRefreshing(true);
    try {
      useCalendar.getState().apply(await calendar.refresh());
    } catch (e) {
      setError(readSiftError(e).message);
    } finally {
      setRefreshing(false);
    }
  };

  const mail = useAtHand((s) => s.coming);
  // What a calendar already has is not said twice.
  const coming = useMemo(() => mail.filter((c) => !inCalendar(c, events ?? [])), [mail, events]);
  const days = useMemo(() => {
    const ofMail = byDay(coming, today, DAYS);
    const all = byDay(events ?? [], today, DAYS).map((d, i) => ({ ...d, coming: ofMail[i].events }));
    // Without a calendar an empty day only means that no mail is about it.
    return connected ? all : all.filter((d) => d.coming.length > 0);
  }, [events, coming, today, connected]);
  const later = useMemo(() => {
    const end = dayKey(new Date(startOfDay(today, DAYS)));
    return coming.filter((c) => c.firstDay >= end);
  }, [coming, today]);
  const nothing = !connected && coming.length === 0;
  return (
    <div className="sift-ai-view sift-agenda">
      <header>
        <h2>Calendar</h2>
        {connected && (
          <button className="sift-text-btn" disabled={refreshing} onClick={() => void refresh()}>
            {refreshing ? 'Refreshing…' : 'Refresh'}
          </button>
        )}
        <IconButton tip="Close" size="sm" onClick={onClose}>
          <X size={16} />
        </IconButton>
      </header>
      {status && nothing && (
        <div className="sift-ai-connect">
          <p>
            Add the private address of a calendar from Google, Outlook or iCloud to see your day beside your
            mail. Sift only reads it.
          </p>
          <Button variant="primary" onClick={() => useUi.getState().openSettings('Calendar')}>
            Add a calendar
          </Button>
        </div>
      )}
      {error && (
        <p className="sift-ai-error" role="alert">
          {error}
        </p>
      )}
      {status?.calendars
        .filter((c) => c.error)
        .map((c) => (
          <p key={c.id} className="sift-ai-error" role="status">
            {c.name}: {c.error}
            {c.fetchedAt != null && ' This is the last copy.'}
          </p>
        ))}
      {(connected ? events : !nothing) && (
        <div className="sift-ai-scroll">
          {days.map(({ day, events: own, coming: ofMail }, i) => {
            const { name, date } = dayHeading(day, now);
            const all = [...own, ...ofMail].sort(
              (a, b) => startOn(a, day) - startOn(b, day) || Number(b.allDay) - Number(a.allDay),
            );
            const rows = all.map((e) =>
              'fact' in e ? (
                <ComingRow key={`${e.messageId}/${e.leg}/${e.ends}`} item={e} day={day} now={now} />
              ) : (
                <Row key={`${rowKey(e, day)}`} event={e} day={day} now={now} accountIds={accountIds} />
              ),
            );
            if (connected && i === 0) rows.splice(nowIndex(all, now), 0, <NowLine key="now" now={now} />);
            return (
              <section key={day} aria-label={name}>
                <h3>
                  {name}
                  {date && <small>{date}</small>}
                </h3>
                {rows.length > 0 ? <ul>{rows}</ul> : <p>Nothing planned</p>}
              </section>
            );
          })}
          {later.length > 0 && (
            <section aria-label="Later">
              <h3>Later</h3>
              <ul>
                {later.map((c) => (
                  <ComingRow
                    key={`${c.messageId}/${c.leg}/${c.ends}`}
                    item={c}
                    day={c.firstDay}
                    now={now}
                    dated
                  />
                ))}
              </ul>
            </section>
          )}
          {!connected && (
            <p className="sift-agenda-more">
              This is from your mail.{' '}
              <button className="sift-link" onClick={() => useUi.getState().openSettings('Calendar')}>
                Add your calendar
              </button>{' '}
              to see your meetings here too.
            </p>
          )}
        </div>
      )}
    </div>
  );
}

/** Where something stands in a day: what goes on from the day before is first. */
const startOn = (e: Times, day: string): number =>
  e.allDay || e.firstDay < day ? dateOf(day).setHours(0, 0, 0, 0) : e.start;

/** An event over several days has a row on each of them. */
function NowLine({ now }: { now: number }) {
  return (
    <li className="sift-agenda-now" aria-label={`Now, ${clock(now)}`}>
      <span className="num">{clock(now)}</span>
    </li>
  );
}

function Row({
  event: e,
  day,
  now,
  accountIds,
}: {
  event: AgendaEvent;
  day: string;
  now: number;
  accountIds: string[];
}) {
  const color = useCalendar((s) => s.status?.calendars.find((c) => c.id === e.calendarId)?.color ?? 'blue');
  const key = rowKey(e, day);
  const open = useOpenEvent((s) => s.key === key);
  const row = useRef<HTMLLIElement>(null);
  // One that was opened from elsewhere can be further down.
  useEffect(() => {
    if (useOpenEvent.getState().key === key) row.current?.scrollIntoView({ block: 'nearest' });
  }, [key]);
  const standing =
    e.answer === 'declined'
      ? 'You declined'
      : e.answer === 'none' && e.organizer
        ? 'Not answered'
        : e.tentative || e.answer === 'tentative'
          ? 'Maybe'
          : '';
  const place = e.location.includes(e.join?.url ?? '\n') ? '' : e.location;
  // The standing first: a long place is cut at its end.
  const note = [standing, place || e.join?.service].filter(Boolean).join(' · ');
  return (
    <li ref={row}>
      <button
        className="sift-agenda-row"
        aria-expanded={open}
        data-over={(!e.allDay && e.end <= now) || undefined}
        data-declined={e.answer === 'declined' || undefined}
        onClick={() => useOpenEvent.setState({ key: open ? null : key, preparing: false })}
      >
        <span className="num">{timeOn(e, day)}</span>
        <i style={{ background: `var(--swatch-${color})` }} />
        <b>{e.title || '(No title)'}</b>
        {note && <small>{note}</small>}
      </button>
      {open && <Details event={e} now={now} accountIds={accountIds} />}
    </li>
  );
}

function Details({ event: e, now, accountIds }: { event: AgendaEvent; now: number; accountIds: string[] }) {
  const calendars = useCalendar((s) => s.status?.calendars ?? NONE);
  const connected = useAiConnected();
  const preparing = useOpenEvent((s) => s.preparing);
  const canPrepare = connected && (e.people.length > 0 || e.organizer != null);
  const mine = ownAddresses(useAccounts((s) => s.accounts)).map((e) => e.toLowerCase());
  const guests = e.people.filter(
    (p) => p.email !== e.organizer?.email && !mine.includes(p.email.toLowerCase()),
  );
  const rows: [string, string][] = [
    ['When', e.firstDay === e.lastDay && !e.allDay ? clockRange(e.start, e.end) : whenText(e, now)],
    ['Repeats', e.repeats ?? ''],
    ['Place', e.location.includes(e.join?.url ?? '\n') ? '' : e.location],
    ['From', e.organizer?.name || e.organizer?.email || ''],
    ['You', e.answer ? STANDING[e.answer] : ''],
    ['Guests', guestText(guests)],
    ['In', calendars.length > 1 ? (calendars.find((c) => c.id === e.calendarId)?.name ?? '') : ''],
  ];
  return (
    <div className="sift-agenda-details">
      <dl>
        {rows
          .filter(([, value]) => value)
          .map(([label, value]) => (
            <div key={label}>
              <dt>{label}</dt>
              <dd>{value}</dd>
            </div>
          ))}
      </dl>
      {e.description && <p>{e.description}</p>}
      {(e.join || (canPrepare && !preparing)) && (
        <div>
          {e.join && (
            <Button size="sm" variant="primary" onClick={() => void api.app_open_url(e.join!.url)}>
              Join {e.join.service}
            </Button>
          )}
          {canPrepare && !preparing && (
            <Button size="sm" onClick={() => useOpenEvent.setState({ preparing: true })}>
              Prepare
            </Button>
          )}
        </div>
      )}
      {canPrepare && preparing && (
        <Prepare
          event={e}
          accountIds={accountIds}
          onClose={() => useOpenEvent.setState({ preparing: false })}
        />
      )}
    </div>
  );
}
const NONE: never[] = [];
const STANDING: Record<Answer, string> = {
  none: 'Not answered',
  accepted: 'Accepted',
  tentative: 'Maybe',
  declined: 'Declined',
};

/** The current time, often enough for the line that shows it. */
function useNow(): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 20_000);
    return () => window.clearInterval(timer);
  }, []);
  return now;
}
