import { useRef } from 'react';
import { ChevronLeft, ChevronRight } from 'lucide-react';
import { IconButton } from '../../ui/IconButton';
import type { Coming } from '../at-hand/ipc';
import { useCalendar } from './calendarStore';
import { dateOf, dayKey, startOfDay } from './days';
import type { AgendaEvent, Times } from './ipc';

const MARKS = 3;
const NEXT: Record<string, number> = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 };

/** The week above the list: which days hold something, and the way to them. */
export function WeekStrip({
  week,
  today,
  picked,
  events,
  coming,
  away,
  onPick,
  onTurn,
  onToday,
}: {
  week: string[];
  today: string;
  picked: string;
  events: AgendaEvent[];
  coming: Coming[];
  /** The list is somewhere else than at today. */
  away: boolean;
  onPick: (day: string) => void;
  onTurn: (weeks: number) => void;
  onToday: () => void;
}) {
  const calendars = useCalendar((s) => s.status?.calendars);
  const strip = useRef<HTMLDivElement>(null);
  const colorOf = (id: string) => `var(--swatch-${calendars?.find((c) => c.id === id)?.color ?? 'blue'})`;
  const on = (day: string) => (e: Times) => e.firstDay <= day && e.lastDay >= day;

  const move = (e: React.KeyboardEvent) => {
    const by = NEXT[e.key];
    if (!by || e.altKey || e.ctrlKey || e.metaKey) return;
    e.preventDefault();
    e.stopPropagation();
    onPick(dayKey(new Date(startOfDay(dateOf(picked).getTime(), by))));
    // The chosen day is the one that can be reached with Tab.
    requestAnimationFrame(() => strip.current?.querySelector<HTMLElement>('[tabindex="0"]')?.focus());
  };

  return (
    <div className="sift-week">
      <div className="sift-week-head">
        <span aria-live="polite">{monthsOf(week)}</span>
        {away && (
          <button className="sift-text-btn" onClick={onToday}>
            Today
          </button>
        )}
        <IconButton tip="Previous week" size="sm" onClick={() => onTurn(-1)}>
          <ChevronLeft size={16} />
        </IconButton>
        <IconButton tip="Next week" size="sm" onClick={() => onTurn(1)}>
          <ChevronRight size={16} />
        </IconButton>
      </div>
      <div className="sift-week-days" role="group" aria-label="Week" ref={strip} onKeyDown={move}>
        {week.map((day) => {
          const own = events.filter((e) => e.answer !== 'declined').filter(on(day));
          const mail = coming.filter(on(day));
          const colors = [
            ...new Set([...own.map((e) => colorOf(e.calendarId)), ...(mail.length ? ['var(--n5)'] : [])]),
          ];
          const count = own.length + mail.length;
          const date = dateOf(day);
          const name = date.toLocaleDateString(undefined, { weekday: 'long', day: 'numeric', month: 'long' });
          return (
            <button
              key={day}
              tabIndex={day === picked ? 0 : -1}
              aria-label={`${name}, ${count === 0 ? 'nothing planned' : count === 1 ? '1 thing' : `${count} things`}`}
              aria-current={day === today ? 'date' : undefined}
              aria-pressed={day === picked}
              data-past={day < today || undefined}
              onClick={() => onPick(day)}
            >
              <small>{date.toLocaleDateString(undefined, { weekday: 'short' })}</small>
              <b>{date.getDate()}</b>
              <span>
                {colors.slice(0, MARKS).map((color) => (
                  <i key={color} style={{ background: color }} />
                ))}
              </span>
            </button>
          );
        })}
      </div>
    </div>
  );
}

/** `January 2026`, or both months of a week that has two. */
function monthsOf(week: string[]): string {
  const [first, last] = [dateOf(week[0]), dateOf(week[6])];
  if (first.getMonth() === last.getMonth())
    return first.toLocaleDateString(undefined, { month: 'long', year: 'numeric' });
  const short = (d: Date) => d.toLocaleDateString(undefined, { month: 'short' });
  return `${short(first)} – ${short(last)} ${last.getFullYear()}`;
}
