import { useEffect, useRef, useState } from 'react';
import { readSiftError } from '../../lib/siftError';
import { Button } from '../../ui/Button';
import { timezoneName } from '../mail-utilities/time';
import { useCalendar } from './calendarStore';
import { clockRange, dateOf, offerText } from './days';
import { calendar, type FreeDay } from './ipc';

export const LENGTHS = [15, 30, 45, 60, 90, 120];
export const lengthText = (minutes: number): string =>
  minutes < 60 || minutes % 30 ? `${minutes} minutes` : minutes === 60 ? '1 hour' : `${minutes / 60} hours`;

/** Free times from the calendar, to put into the message as text. */
export function OfferTimes({ onInsert, onClose }: { onInsert: (text: string) => void; onClose: () => void }) {
  const usual = useCalendar((s) => s.status?.hours.length ?? 30);
  const [length, setLength] = useState(usual);
  const [days, setDays] = useState<FreeDay[] | null>(null);
  const [skipped, setSkipped] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const select = useRef<HTMLSelectElement>(null);
  useEffect(() => select.current?.focus(), []);

  useEffect(() => {
    let live = true;
    calendar.freeTime(length).then(
      (found) => {
        if (!live) return;
        setDays(found);
        setError(null);
      },
      (e) => live && setError(readSiftError(e).message),
    );
    return () => {
      live = false;
    };
  }, [length]);

  const chosen = error ? [] : (days ?? []).filter((d) => !skipped.includes(d.day));
  const toggle = (day: string) =>
    setSkipped((s) => (s.includes(day) ? s.filter((d) => d !== day) : [...s, day]));
  return (
    <div className="sift-write sift-offer" role="group" aria-label="Offer times">
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (chosen.length) onInsert(offerText(chosen, timezoneName()));
        }}
      >
        <label>
          Free for
          <select
            ref={select}
            className="sift-select"
            value={length}
            onChange={(e) => setLength(Number(e.target.value))}
          >
            {[...new Set([...LENGTHS, length])].map((l) => (
              <option key={l} value={l}>
                {lengthText(l)}
              </option>
            ))}
          </select>
        </label>
        <Button type="submit" size="sm" variant="primary" disabled={!chosen.length}>
          Insert
        </Button>
        <Button type="button" size="sm" variant="ghost" onClick={onClose}>
          Done
        </Button>
      </form>
      {error ? (
        <p role="alert">{error}</p>
      ) : days?.length === 0 ? (
        <p>Nothing that long is free in the next three weeks. Your hours are in Settings, under Calendar.</p>
      ) : (
        <ul>
          {days?.map(({ day, free }) => (
            <li key={day}>
              <label className="sift-check">
                <input type="checkbox" checked={!skipped.includes(day)} onChange={() => toggle(day)} />
                <span>
                  {dateOf(day).toLocaleDateString(undefined, {
                    weekday: 'short',
                    day: 'numeric',
                    month: 'short',
                  })}
                </span>
                <span className="num">{free.map((f) => clockRange(f.start, f.end)).join(', ')}</span>
              </label>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
