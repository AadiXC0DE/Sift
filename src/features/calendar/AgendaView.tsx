import { useEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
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
import type { Coming } from '../at-hand/ipc';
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
  lengthText,
  nowIndex,
  startOfDay,
  timeOn,
  weekOf,
  whenText,
} from './days';
import { calendar, type AgendaEvent, type Answer, type Times } from './ipc';
import { DAYS, rowKey, useOpenEvent } from './openEvent';
import { Prepare } from './Prepare';
import { WeekStrip } from './WeekStrip';
import '../../styles/agenda.css';

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
/** A call can be joined this long before it begins. */
const EARLY = 10 * MINUTE;

/** What was read last, and from which day the list of it starts. */
interface Loaded {
  start: number;
  events: AgendaEvent[];
}

/**
 * A week of days, today first unless another one was chosen, from the calendars
 * the user added, with what their mail says about these days.
 */
export function AgendaView({ accountIds, onClose }: { accountIds: string[]; onClose: () => void }) {
  const status = useCalendar((s) => s.status);
  const version = useCalendar((s) => s.version);
  const connected = useCalendar(hasCalendar);
  const [loaded, setLoaded] = useState<Loaded | null>(null);
  // The day the list starts with. Null is today, whichever day that is.
  const [from, setFrom] = useState<string | null>(null);
  const [picked, setPicked] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const now = useNow();
  const today = startOfDay(now);
  const todayKey = dayKey(new Date(today));
  const start = from ? startOfDay(dateOf(from).getTime()) : today;
  const week = weekOf(picked ?? dayKey(new Date(start)));
  const weekStart = startOfDay(dateOf(week[0]).getTime());
  const scroller = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!connected) return;
    let live = true;
    const end = Math.max(startOfDay(start, DAYS), startOfDay(weekStart, 7));
    calendar.agenda(Math.min(start, weekStart), end).then(
      (found) => {
        if (!live) return;
        setLoaded({ start, events: found });
        setError(null);
      },
      (e) => live && setError(readSiftError(e).message),
    );
    return () => {
      live = false;
    };
  }, [connected, version, start, weekStart]);

  const first = loaded?.start ?? start;
  useEffect(() => {
    const list = scroller.current;
    if (!picked || !list) return;
    const section = list.querySelector(`[data-day="${picked}"]`);
    if (section) list.scrollTop += section.getBoundingClientRect().top - list.getBoundingClientRect().top;
  }, [picked, first]);

  const pick = (day: string) => {
    const at = startOfDay(dateOf(day).getTime());
    setPicked(day);
    if (at < start || at >= startOfDay(start, DAYS)) setFrom(day === todayKey ? null : day);
  };
  const toToday = () => {
    setFrom(null);
    setPicked(null);
    scroller.current?.scrollTo({ top: 0 });
  };
  const turn = (weeks: number) => {
    const day = weekOf(dayKey(new Date(startOfDay(weekStart, weeks * 7))))[0];
    if (weekOf(todayKey)[0] === day) return toToday();
    setFrom(day);
    setPicked(day);
  };

  // An event that is opened from somewhere else may be in another week.
  const openKey = useOpenEvent((s) => s.key);
  useEffect(() => {
    const day = openKey?.slice(-10);
    if (!day || !from) return;
    if (day < from || day >= dayKey(new Date(startOfDay(dateOf(from).getTime(), DAYS)))) {
      setFrom(null);
      setPicked(null);
    }
    // Only when one is opened: turning the week leaves it alone.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [openKey]);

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
  const events = loaded?.events;
  const coming = useMemo(() => mail.filter((c) => !inCalendar(c, events ?? [])), [mail, events]);
  const days = useMemo(() => {
    const ofMail = byDay(coming, first, DAYS);
    const all = byDay(events ?? [], first, DAYS).map((d, i) => ({ ...d, coming: ofMail[i].events }));
    // Without a calendar an empty day only means that no mail is about it.
    return connected ? all : all.filter((d) => d.coming.length > 0);
  }, [events, coming, first, connected]);
  const later = useMemo(() => {
    const end = dayKey(new Date(startOfDay(first, DAYS)));
    return first === today ? coming.filter((c) => c.firstDay >= end) : [];
  }, [coming, first, today]);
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
      {connected && (
        <WeekStrip
          week={week}
          today={todayKey}
          picked={picked ?? dayKey(new Date(start))}
          events={events ?? NONE}
          coming={coming}
          away={from !== null || (picked !== null && picked !== todayKey)}
          onPick={pick}
          onTurn={turn}
          onToday={toToday}
        />
      )}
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
        <div className="sift-ai-scroll" ref={scroller}>
          {days.map(({ day, events: own, coming: ofMail }) => (
            <Day
              key={day}
              day={day}
              now={now}
              own={own}
              coming={ofMail}
              accountIds={accountIds}
              line={connected && day === todayKey}
            />
          ))}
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

type Item = AgendaEvent | Coming;
const allDayOn = (e: Item, day: string) => e.allDay || (e.firstDay < day && e.lastDay > day);
/** Whether it takes time away from the day. */
const busy = (e: Item) => !('answer' in e && e.answer === 'declined');

/** One day: what lasts all of it first, then the rest by the clock. */
function Day({
  day,
  now,
  own,
  coming,
  accountIds,
  line,
}: {
  day: string;
  now: number;
  own: AgendaEvent[];
  coming: Coming[];
  accountIds: string[];
  /** It is today, and has the line for now. */
  line: boolean;
}) {
  const { name, date } = dayHeading(day, now);
  const all: Item[] = [...own, ...coming].sort((a, b) => startOn(a, day) - startOn(b, day));
  const row = (e: Item) =>
    'fact' in e ? (
      <ComingRow key={`${e.messageId}/${e.leg}/${e.ends}`} item={e} day={day} now={now} />
    ) : (
      <Row key={rowKey(e, day)} event={e} day={day} now={now} accountIds={accountIds} />
    );
  const whole = all.filter((e) => allDayOn(e, day)).map(row);
  const timed = all.filter((e) => !allDayOn(e, day));
  return (
    <section data-day={day} aria-label={name}>
      <h3>
        {name}
        {date && <small>{date}</small>}
      </h3>
      {whole.length > 0 && <ul data-whole>{whole}</ul>}
      {(timed.length > 0 || line) && <ul>{line ? withNow(timed, now, row) : timed.map(row)}</ul>}
      {all.length === 0 && !line && <p>Nothing planned</p>}
    </section>
  );
}

/** The rows of today with the line for now, and the longer gaps still to come. */
function withNow(items: Item[], now: number, row: (e: Item) => React.ReactNode): React.ReactNode[] {
  const at = nowIndex(items, now);
  const past = items.slice(0, at);
  const rows = past.map(row);
  let taken = Math.max(0, ...past.filter(busy).map((e) => e.end));
  const next = items.slice(at).find(busy);
  let note = '';
  if (taken <= now) {
    if (next && next.start - now >= HOUR) note = `Free until ${clock(next.start)}`;
    else if (!next && past.length > 0) note = 'Nothing more today';
    // The gap that is on now is said on the line, and not again below it.
    taken = next?.start ?? now;
  }
  rows.push(<NowLine key="now" now={now} note={note} />);
  for (const e of items.slice(at)) {
    if (busy(e)) {
      if (e.start - taken >= HOUR) rows.push(<Free key={`free/${taken}`} from={taken} to={e.start} />);
      taken = Math.max(taken, e.end);
    }
    rows.push(row(e));
  }
  return rows;
}

function NowLine({ now, note }: { now: number; note: string }) {
  return (
    <li className="sift-agenda-now" aria-label={`Now, ${clock(now)}`}>
      <span className="num">{clock(now)}</span>
      {note && <small>{note}</small>}
    </li>
  );
}

function Free({ from, to }: { from: number; to: number }) {
  return (
    <li className="sift-agenda-free">
      <span className="num">{clock(from)}</span>
      <small>Free until {clock(to)}</small>
    </li>
  );
}

/** Longer events are taller, up to three hours. Not to scale, or a day would not fit. */
const heightOf = (e: Times) => 44 + Math.round(Math.max(0, Math.min((e.end - e.start) / HOUR, 3) - 0.5) * 14);

/** An event over several days has a row on each of them. */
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
    if (open) row.current?.scrollIntoView({ block: 'nearest' });
  }, [open]);
  const standing =
    e.answer === 'declined'
      ? 'You declined'
      : e.answer === 'none' && e.organizer
        ? 'Not answered'
        : e.tentative || e.answer === 'tentative'
          ? 'Maybe'
          : '';
  const place = e.location.includes(e.join?.url ?? '\n') ? '' : e.location;
  const whole = allDayOn(e, day);
  const going = !e.allDay && e.answer !== 'declined';
  const on = going && e.start <= now && e.end > now;
  const until = e.start - now;
  const near = going && until > 0 && until < HOUR ? `In ${Math.ceil(until / MINUTE)} min` : '';
  const length = whole || e.end <= e.start ? '' : lengthText(e.end - e.start);
  // The standing first: a long place is cut at its end.
  const note = [
    on ? `${lengthText(e.end - now)} left` : near,
    standing,
    on ? '' : length,
    place || e.join?.service,
  ]
    .filter(Boolean)
    .join(' · ');
  const joinable = e.join && going && until <= EARLY && e.end > now && !open;
  return (
    <li
      ref={row}
      className="sift-agenda-event"
      style={{ '--of-calendar': `var(--swatch-${color})` } as CSSProperties}
      data-on={on || undefined}
      data-open={open || undefined}
      data-joinable={joinable || undefined}
    >
      <button
        className="sift-agenda-row"
        aria-expanded={open}
        data-over={(!e.allDay && e.end <= now) || undefined}
        data-declined={e.answer === 'declined' || undefined}
        onClick={() => useOpenEvent.setState({ key: open ? null : key, preparing: false })}
      >
        <span className="num">{timeOn(e, day)}</span>
        <span className="sift-agenda-block" style={whole ? undefined : { minHeight: heightOf(e) }}>
          <b>{e.title || '(No title)'}</b>
          {note && <small>{note}</small>}
        </span>
      </button>
      {joinable && (
        <Button
          size="sm"
          variant="primary"
          aria-label={`Join ${e.title || e.join!.service}`}
          onClick={() => void api.app_open_url(e.join!.url)}
        >
          Join
        </Button>
      )}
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
