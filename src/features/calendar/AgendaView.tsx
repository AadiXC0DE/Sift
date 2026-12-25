import { useEffect, useMemo, useRef, useState } from 'react';
import { create } from 'zustand';
import { X } from 'lucide-react';
import { api } from '../../app/ipc/commands';
import { readSiftError } from '../../lib/siftError';
import { useAccounts } from '../../stores/accountsStore';
import { useUi } from '../../stores/uiStore';
import { Button } from '../../ui/Button';
import { IconButton } from '../../ui/IconButton';
import { useAiConnected } from '../ai/aiStore';
import { hasCalendar, useCalendar } from './calendarStore';
import {
  byDay,
  clock,
  clockRange,
  dayHeading,
  dayKey,
  guestText,
  nowIndex,
  startOfDay,
  timeOn,
  whenText,
} from './days';
import { calendar, type AgendaEvent, type Answer } from './ipc';
import { Prepare } from './Prepare';

const DAYS = 8;

/** Which event is open. Kept, so reading a message full width does not lose it. */
const useOpenEvent = create<{ key: string | null; preparing: boolean }>(() => ({
  key: null,
  preparing: false,
}));

type Shown = Pick<AgendaEvent, 'calendarId' | 'uid' | 'start' | 'firstDay' | 'lastDay'>;
const todayKey = () => dayKey(new Date());

/** Whether the agenda goes far enough to show an event. */
export const inAgenda = (e: Shown): boolean =>
  e.lastDay >= todayKey() && e.firstDay < dayKey(new Date(startOfDay(Date.now(), DAYS)));

/** Open the agenda at an event. */
export function showEvent(e: Shown): void {
  const day = e.firstDay > todayKey() ? e.firstDay : todayKey();
  useOpenEvent.setState({ key: rowKey(e, day), preparing: false });
  useUi.getState().setUtility('calendar');
}

/** Today and the week after it, from the calendars the user added. */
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

  const days = useMemo(() => byDay(events ?? [], today, DAYS), [events, today]);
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
      {status && !connected && (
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
      {connected && events && (
        <div className="sift-ai-scroll">
          {days.map(({ day, events: own }, i) => {
            const { name, date } = dayHeading(day, now);
            const rows = own.map((e) => (
              <Row key={`${rowKey(e, day)}`} event={e} day={day} now={now} accountIds={accountIds} />
            ));
            if (i === 0) rows.splice(nowIndex(own, now), 0, <NowLine key="now" now={now} />);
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
        </div>
      )}
    </div>
  );
}

/** An event over several days has a row on each of them. */
const rowKey = (e: Pick<AgendaEvent, 'calendarId' | 'uid' | 'start'>, day: string) =>
  `${e.calendarId}/${e.uid}/${e.start}/${day}`;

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
  const mine = useAccounts((s) => s.accounts).map((a) => a.email.toLowerCase());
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
