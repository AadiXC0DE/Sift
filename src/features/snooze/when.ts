/** Local time choices for snoozing and scheduling, plus a small phrase parser. */

export interface WhenPreset {
  label: string;
  at: number;
}

const MORNING = 8;
const at = (base: Date, days: number, hour: number, minute = 0): Date =>
  new Date(base.getFullYear(), base.getMonth(), base.getDate() + days, hour, minute, 0, 0);

const DAYS = ['sunday', 'monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday'];
const MONTHS = ['jan', 'feb', 'mar', 'apr', 'may', 'jun', 'jul', 'aug', 'sep', 'oct', 'nov', 'dec'];

/** Days until the next `weekday`, never zero. */
const daysUntil = (now: Date, weekday: number): number => (weekday - now.getDay() + 7) % 7 || 7;

/** Only choices that are still ahead and mean what they say today. */
export function snoozePresets(now: Date): WhenPreset[] {
  const out: WhenPreset[] = [];
  const add = (label: string, d: Date) => out.push({ label, at: d.getTime() });
  if (now.getHours() < 15) add('Later today', at(now, 0, now.getHours() + 3));
  if (now.getHours() < 17) add('This evening', at(now, 0, 18));
  add('Tomorrow', at(now, 1, MORNING));
  const weekend = now.getDay() === 6 || now.getDay() === 0;
  // On a Friday "Tomorrow" already is the weekend.
  if (now.getDay() !== 5) add(weekend ? 'Next weekend' : 'This weekend', at(now, daysUntil(now, 6), MORNING));
  // On a Sunday "Tomorrow" already is Monday.
  if (now.getDay() !== 0) add('Next week', at(now, daysUntil(now, 1), MORNING));
  return out;
}

export function formatWhen(ms: number, now = new Date()): string {
  const d = new Date(ms);
  const time = d.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' });
  const days = Math.round((at(d, 0, 0).getTime() - at(now, 0, 0).getTime()) / 86_400_000);
  if (days === 0) return `today, ${time}`;
  if (days === 1) return `tomorrow, ${time}`;
  if (days > 1 && days < 7) return `${d.toLocaleDateString(undefined, { weekday: 'long' })}, ${time}`;
  const year = d.getFullYear() === now.getFullYear() ? undefined : 'numeric';
  return `${d.toLocaleDateString(undefined, { month: 'short', day: 'numeric', year })}, ${time}`;
}

/** `3pm`, `3:30 pm`, `15:00`, `noon`. A bare number is not a time. */
function parseTime(text: string): { h: number; m: number; rest: string } | null {
  if (/\bnoon\b/.test(text)) return { h: 12, m: 0, rest: text.replace(/\b(at )?noon\b/, ' ') };
  const match = /\b(?:at )?(\d{1,2})(?::(\d{2}))?\s*(am|pm)\b|\b(?:at )?(\d{1,2}):(\d{2})\b/.exec(text);
  if (!match) return null;
  let h = Number(match[1] ?? match[4]);
  const m = Number(match[2] ?? match[5] ?? 0);
  if (match[3]) {
    if (h < 1 || h > 12) return null;
    h = (h % 12) + (match[3] === 'pm' ? 12 : 0);
  }
  if (h > 23 || m > 59) return null;
  return { h, m, rest: text.replace(match[0], ' ') };
}

/**
 * Understand short phrases: `2h`, `in 3 days`, `tomorrow 3pm`, `fri`, `next week`,
 * `jan 5 9:30am`, `5 jan`, `17:00`. Returns null for anything it does not fully
 * understand or that is already past, so a guess never reaches the scheduler.
 */
export function parseWhen(input: string, now = new Date()): number | null {
  const text = input.trim().toLowerCase().replace(/,/g, ' ').replace(/\s+/g, ' ');
  if (!text) return null;
  const span = /^(?:in )?(\d{1,3}) ?(m|min|mins|minutes?|h|hrs?|hours?|d|days?|w|weeks?)$/.exec(text);
  if (span) {
    const n = Number(span[1]);
    if (!n) return null;
    if (span[2][0] === 'm') return now.getTime() + n * 60_000;
    if (span[2][0] === 'h') return now.getTime() + n * 3_600_000;
    return at(now, span[2][0] === 'w' ? n * 7 : n, MORNING).getTime();
  }
  const time = parseTime(text);
  const day = (time?.rest ?? text).replace(/\s+/g, ' ').trim();
  const h = time?.h ?? MORNING;
  const m = time?.m ?? 0;
  const ahead = (d: Date): number | null => (d.getTime() > now.getTime() ? d.getTime() : null);

  if (!day) return time ? (ahead(at(now, 0, h, m)) ?? at(now, 1, h, m).getTime()) : null;
  if (day === 'today') return time ? ahead(at(now, 0, h, m)) : null;
  if (day === 'tonight' || day === 'this evening') return ahead(at(now, 0, time ? h : 18, m));
  if (day === 'tomorrow' || day === 'tmr') return at(now, 1, h, m).getTime();
  if (day === 'next week') return at(now, daysUntil(now, 1), h, m).getTime();
  if (day === 'weekend' || day === 'this weekend') return at(now, daysUntil(now, 6), h, m).getTime();
  const weekday = /^(?:next |on )?([a-z]{3,9})$/.exec(day);
  if (weekday) {
    const i = DAYS.findIndex((name) => name.startsWith(weekday[1]));
    if (i >= 0) return at(now, daysUntil(now, i), h, m).getTime();
  }
  const date = /^([a-z]{3,9}) (\d{1,2})$/.exec(day) ?? /^(\d{1,2}) ([a-z]{3,9})$/.exec(day);
  if (date) {
    const [name, dom] = /^\d/.test(date[1]) ? [date[2], Number(date[1])] : [date[1], Number(date[2])];
    const month = MONTHS.indexOf(name.slice(0, 3));
    if (month < 0) return null;
    for (const year of [now.getFullYear(), now.getFullYear() + 1]) {
      const d = new Date(year, month, dom, h, m, 0, 0);
      if (d.getMonth() !== month) return null;
      if (d.getTime() > now.getTime()) return d.getTime();
    }
  }
  return null;
}
