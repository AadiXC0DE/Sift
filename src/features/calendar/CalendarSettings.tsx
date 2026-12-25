import { useEffect, useState } from 'react';
import { api } from '../../app/ipc/commands';
import { relativeTime } from '../../lib/dates';
import { readSiftError } from '../../lib/siftError';
import { Button } from '../../ui/Button';
import { Spinner } from '../../ui/Spinner';
import { useCalendar } from './calendarStore';
import { calendar, type CalendarRow, type CalendarStatus, type Hours } from './ipc';
import { LENGTHS, lengthText } from './OfferTimes';

const COLORS = ['blue', 'violet', 'green', 'orange', 'rose', 'teal', 'indigo', 'graphite'];

const WHERE = [
  {
    name: 'Google',
    url: 'https://calendar.google.com/calendar/u/0/r/settings',
    steps: 'Open the settings of your calendar and copy “Secret address in iCal format”.',
  },
  {
    name: 'Outlook',
    url: 'https://outlook.live.com/calendar/0/options/calendar/SharedCalendars',
    steps: 'Under Shared calendars, publish your calendar with all details and copy the ICS link.',
  },
  {
    name: 'iCloud',
    url: 'https://www.icloud.com/calendar',
    steps: 'Share your calendar, turn on Public Calendar and copy the link.',
  },
];

type Run = (work: Promise<CalendarStatus>) => Promise<boolean>;

/** Settings → Calendar: which calendars are read, and when the user can meet. */
export function CalendarSettings() {
  const status = useCalendar((s) => s.status);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    void useCalendar.getState().load();
  }, []);
  if (!status) return <Spinner />;

  const run: Run = async (work) => {
    setError(null);
    try {
      useCalendar.getState().apply(await work);
      return true;
    } catch (e) {
      setError(readSiftError(e).message);
      return false;
    }
  };
  return (
    <div className="sift-calendar-settings">
      <p>
        Sift reads a calendar from its private address and never changes it. Whoever has the address can read
        the calendar, so Sift keeps it with your sign-ins and doesn’t show it again.
      </p>
      {error && <p role="alert">{error}</p>}
      {status.calendars.length > 0 && (
        <ul>
          {status.calendars.map((c) => (
            <CalendarItem key={c.id} row={c} run={run} />
          ))}
        </ul>
      )}
      <AddCalendar count={status.calendars.length} run={run} />
      <WorkingHours hours={status.hours} run={run} />
    </div>
  );
}

function CalendarItem({ row, run }: { row: CalendarRow; run: Run }) {
  const [name, setName] = useState(row.name);
  const [removing, setRemoving] = useState(false);
  const save = () => {
    if (!name.trim()) setName(row.name);
    else if (name.trim() !== row.name) void run(calendar.update(row.id, { name }));
  };
  return (
    <li>
      <div>
        <i style={{ background: `var(--swatch-${row.color})` }} />
        <input
          className="sift-field"
          aria-label="Calendar name"
          maxLength={60}
          value={name}
          onChange={(e) => setName(e.target.value)}
          onBlur={save}
          onKeyDown={(e) => e.key === 'Enter' && save()}
        />
        <select
          className="sift-select"
          aria-label={`Color of ${row.name}`}
          value={row.color}
          onChange={(e) => void run(calendar.update(row.id, { color: e.target.value }))}
        >
          {COLORS.map((c) => (
            <option key={c} value={c}>
              {c[0].toUpperCase() + c.slice(1)}
            </option>
          ))}
        </select>
        <Button size="sm" variant="ghost" onClick={() => setRemoving(true)}>
          Remove
        </Button>
      </div>
      <small role={row.error ? 'alert' : undefined}>
        {row.error ?? (row.fetchedAt ? `Read ${relativeTime(row.fetchedAt)}` : 'Not read yet')}
      </small>
      {removing && (
        <div role="alertdialog" aria-label={`Remove ${row.name}`} className="sift-confirm">
          <span>Sift forgets this calendar and its address. The calendar itself is not touched.</span>
          <Button size="sm" onClick={() => setRemoving(false)}>
            Keep calendar
          </Button>
          <Button size="sm" variant="danger" onClick={() => void run(calendar.remove(row.id))}>
            Remove from Sift
          </Button>
        </div>
      )}
    </li>
  );
}

function AddCalendar({ count, run }: { count: number; run: Run }) {
  const [address, setAddress] = useState('');
  const [name, setName] = useState('');
  const [adding, setAdding] = useState(false);
  const add = async () => {
    setAdding(true);
    const added = await run(calendar.add(address, name, COLORS[count % COLORS.length]));
    setAdding(false);
    if (!added) return;
    setAddress('');
    setName('');
  };
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        void add();
      }}
    >
      <h3>{count ? 'Add another calendar' : 'Add a calendar'}</h3>
      <div>
        <input
          className="sift-field"
          type="password"
          autoComplete="off"
          spellCheck={false}
          aria-label="Private address"
          placeholder="Private address"
          value={address}
          onChange={(e) => setAddress(e.target.value)}
        />
        <input
          className="sift-field"
          aria-label="Name of the new calendar"
          placeholder="Name"
          maxLength={60}
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
        <Button type="submit" disabled={adding || !address.trim()}>
          {adding ? 'Reading…' : 'Add'}
        </Button>
      </div>
      <dl>
        {WHERE.map(({ name: service, url, steps }) => (
          <div key={service}>
            <dt>
              <button
                type="button"
                className="sift-link"
                onClick={() => void api.app_open_url(url).catch(() => {})}
              >
                {service}
              </button>
            </dt>
            <dd>{steps}</dd>
          </div>
        ))}
      </dl>
    </form>
  );
}

const WEEK = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday'];
const HALF_HOURS = Array.from({ length: 49 }, (_, i) => i * 30);
const timeText = (minutes: number): string =>
  minutes === 24 * 60
    ? 'Midnight'
    : new Date(2026, 0, 5, 0, minutes).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' });

function WorkingHours({ hours, run }: { hours: Hours; run: Run }) {
  const set = (change: Partial<Hours>) => void run(calendar.setHours({ ...hours, ...change }));
  return (
    <section>
      <h3>When you can meet</h3>
      <p>“Offer times” in a message looks for free time within these hours.</p>
      <div className="sift-setting">
        <span>Days</span>
        <div role="group" aria-label="Days">
          {WEEK.map((day, i) => {
            const on = hours.days.includes(i + 1);
            const days = on ? hours.days.filter((d) => d !== i + 1) : [...hours.days, i + 1];
            return (
              <button
                key={day}
                type="button"
                className="sift-chip-btn"
                aria-label={day}
                aria-pressed={on}
                onClick={() => set({ days })}
              >
                {day.slice(0, 2)}
              </button>
            );
          })}
        </div>
      </div>
      <div className="sift-setting">
        <span>Hours</span>
        <div>
          <TimeSelect
            label="Start of the day"
            value={hours.start}
            options={HALF_HOURS.filter((m) => m < hours.end)}
            onChange={(start) => set({ start })}
          />
          to
          <TimeSelect
            label="End of the day"
            value={hours.end}
            options={HALF_HOURS.filter((m) => m > hours.start)}
            onChange={(end) => set({ end })}
          />
        </div>
      </div>
      <label className="sift-setting">
        <span>Usual length of a meeting</span>
        <select
          className="sift-select"
          value={hours.length}
          onChange={(e) => set({ length: Number(e.target.value) })}
        >
          {LENGTHS.map((m) => (
            <option key={m} value={m}>
              {lengthText(m)}
            </option>
          ))}
        </select>
      </label>
    </section>
  );
}

function TimeSelect({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: number;
  options: number[];
  onChange: (minutes: number) => void;
}) {
  return (
    <select
      className="sift-select"
      aria-label={label}
      value={value}
      onChange={(e) => onChange(Number(e.target.value))}
    >
      {options.map((m) => (
        <option key={m} value={m}>
          {timeText(m)}
        </option>
      ))}
    </select>
  );
}
