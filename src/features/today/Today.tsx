import { useEffect, useMemo, useState } from 'react';
import { CalendarDays, Package, Plane, Receipt, Ticket } from 'lucide-react';
import type { ThreadRef } from '../../app/ipc/types';
import { useView } from '../../stores/viewStore';
import { Avatar } from '../../ui/Avatar';
import { Button } from '../../ui/Button';
import { Horizon } from '../../ui/Horizon';
import { Kbd } from '../../ui/Kbd';
import { useKeymapStore } from '../../keymap/keymapStore';
import { useUi } from '../../stores/uiStore';
import { decodeRfc2047 } from '../../lib/rfc2047';
import type { Coming } from '../at-hand/ipc';
import { useAtHand, useNow } from '../at-hand/store';
import { comingRow, inCalendar, whichDay } from '../at-hand/words';
import { hasCalendar, useCalendar } from '../calendar/calendarStore';
import { clock, dayKey, startOfDay } from '../calendar/days';
import { calendar, type AgendaEvent } from '../calendar/ipc';
import { refOf, useReady } from '../for-you/store';
import '../../styles/today.css';

const SHOWN = 4;
const MINUTE = 60_000;
const ICONS = { parcel: Package, bill: Receipt, booking: Ticket, trip: Plane } as const;

/** What the reading pane says while nothing is open: the day, and who waits. */
export function Today() {
  const [minute, setMinute] = useState(() => Date.now());
  const soon = useNow(minute + MINUTE);
  useEffect(() => setMinute(soon), [soon]);
  const now = Math.max(minute, soon);
  const today = dayKey(new Date(now));
  const events = useEvents(today);
  const coming = useAtHand((s) => s.coming);
  const ready = useReady();
  const open = (ref: ThreadRef) => useView.getState().setOpenThread(ref);

  const tomorrow = dayKey(new Date(startOfDay(now, 1)));
  const next = events.filter((e) => e.firstDay <= tomorrow && (e.allDay || e.end > now)).slice(0, SHOWN);
  const waiting = ready.filter((r) => r.kind === 'answer' || r.kind === 'do');
  // The calendar may have the same flight.
  const mail = useMemo(() => coming.filter((c) => !inCalendar(c, events)).slice(0, SHOWN), [coming, events]);
  const date = new Date(now);
  const nothing = !next.length && !waiting.length && !mail.length;

  return (
    <div className="sift-today" data-quiet={nothing || undefined}>
      <header>
        <Horizon at={(date.getHours() + date.getMinutes() / 60 - 6) / 14} />
        <h1>
          {date.toLocaleDateString(undefined, { weekday: 'long' })}
          <span>{date.toLocaleDateString(undefined, { day: 'numeric', month: 'long' })}</span>
        </h1>
      </header>
      {waiting.length > 0 && (
        <section aria-labelledby="today-waiting">
          <h2 id="today-waiting">
            Waiting for you <span className="num">{waiting.length}</span>
            {waiting.length > SHOWN && (
              <button onClick={() => useUi.getState().setUtility('for_you')}>Show all</button>
            )}
          </h2>
          <ul>
            {waiting.slice(0, SHOWN).map((item) => {
              const { row } = item;
              const from = row.participants[0];
              return (
                <li key={`${row.accountId}:${row.id}`}>
                  <button onClick={() => open(refOf(item))}>
                    <Avatar email={from?.e ?? ''} name={from?.n} face={row.face} size={30} />
                    <span>
                      <b>{from?.n ?? from?.e ?? 'Somebody'}</b>
                      <small>{row.line ?? decodeRfc2047(row.subject)}</small>
                    </span>
                    {item.replies.length > 0 && <em>Reply ready</em>}
                  </button>
                </li>
              );
            })}
          </ul>
        </section>
      )}
      {next.length > 0 && (
        <section aria-labelledby="today-next">
          <h2 id="today-next">
            Next
            <button onClick={() => useUi.getState().setUtility('calendar')}>Calendar</button>
          </h2>
          <ul>
            {next.map((e) => (
              <li key={`${e.calendarId}:${e.uid}:${e.start}`}>
                <Event event={e} now={now} today={today} />
              </li>
            ))}
          </ul>
        </section>
      )}
      {mail.length > 0 && (
        <section aria-labelledby="today-coming">
          <h2 id="today-coming">Coming up in your mail</h2>
          <ul>
            {mail.map((c) => (
              <li key={`${c.messageId}:${c.leg}:${c.ends}`}>
                <FromMail coming={c} now={now} onOpen={() => open(c)} />
              </li>
            ))}
          </ul>
        </section>
      )}
      <Keys />
    </div>
  );
}

function Event({ event: e, now, today }: { event: AgendaEvent; now: number; today: string }) {
  const minutes = Math.round((e.start - now) / MINUTE);
  const on = !e.allDay && e.start <= now;
  const day = e.firstDay > today ? 'Tomorrow' : '';
  const near = !day && !e.allDay && minutes > 0 && minutes <= 60 ? `in ${minutes} min` : '';
  return (
    <div data-now={on || undefined}>
      <span className="sift-today-mark">
        <CalendarDays size={16} strokeWidth={1.6} />
      </span>
      <span>
        <b>{e.title || 'Busy'}</b>
        <small>
          {[day, e.allDay ? 'All day' : on ? `Until ${clock(e.end)}` : clock(e.start), near, e.location]
            .filter(Boolean)
            .join(' · ')}
        </small>
      </span>
    </div>
  );
}

function FromMail({ coming: c, now, onOpen }: { coming: Coming; now: number; onOpen: () => void }) {
  const Icon = ICONS[c.fact.kind];
  const { title, note } = comingRow(c, c.firstDay);
  const day = whichDay(c.firstDay, now).replace(/^on /, '');
  return (
    <button onClick={onOpen}>
      <span className="sift-today-mark">
        <Icon size={16} strokeWidth={1.6} />
      </span>
      <span>
        <b>{title}</b>
        <small>{note}</small>
      </span>
      <time>{day[0].toUpperCase() + day.slice(1)}</time>
    </button>
  );
}

/** The next two days of the calendars, when there are any. */
function useEvents(today: string): AgendaEvent[] {
  const connected = useCalendar(hasCalendar);
  const version = useCalendar((s) => s.version);
  const [events, setEvents] = useState<AgendaEvent[]>([]);
  useEffect(() => {
    if (!connected) return setEvents([]);
    let live = true;
    const now = Date.now();
    calendar.agenda(startOfDay(now), startOfDay(now, 2)).then(
      (found) => live && setEvents(found.filter((e) => e.answer !== 'declined')),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [connected, version, today]);
  return events;
}

function Keys() {
  const keymap = useKeymapStore((s) => s.keymap);
  const keys = [
    ['list:focusNext', 'Next'],
    ['global:compose', 'Write'],
    ['global:search', 'Search'],
    ['global:palette', 'Anything'],
  ].flatMap(([id, label]) => (keymap[id]?.[0] ? [{ key: keymap[id][0], label }] : []));
  return (
    <footer>
      <Button size="sm" onClick={() => useUi.getState().setCompose({ mode: 'new' })}>
        Write a message
      </Button>
      {keys.map(({ key, label }) => (
        <span key={label}>
          <Kbd>{key}</Kbd> {label}
        </span>
      ))}
    </footer>
  );
}
