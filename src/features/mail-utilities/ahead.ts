import { format } from 'date-fns';

const dayFrom = (now: number, plus: number): number => {
  const d = new Date(now);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate() + plus).getTime();
};
/** Weeks start on Monday, as in the list of mail. */
const nextMonday = (now: number): number => dayFrom(now, 7 - ((new Date(now).getDay() + 6) % 7));

function heading(at: number, now: number): string {
  const monday = nextMonday(now);
  if (at < dayFrom(now, 0)) return 'Earlier';
  if (at < dayFrom(now, 1)) return 'Today';
  if (at < dayFrom(now, 2)) return 'Tomorrow';
  if (at < monday) return 'Later this week';
  if (at < dayFrom(monday, 7)) return 'Next week';
  return format(at, new Date(at).getFullYear() === new Date(now).getFullYear() ? 'MMMM' : 'MMMM yyyy');
}

/** What is still to come, soonest first, under the day or week it is due. */
export function byWhen<T>(
  items: T[],
  when: (item: T) => number,
  now = Date.now(),
): { title: string; items: T[] }[] {
  const groups: { title: string; items: T[] }[] = [];
  for (const item of [...items].sort((a, b) => when(a) - when(b))) {
    const title = heading(when(item), now);
    if (groups.at(-1)?.title === title) groups.at(-1)!.items.push(item);
    else groups.push({ title, items: [item] });
  }
  return groups;
}

/** The time, with as much of the day as the heading above leaves open. */
export function timeUnder(at: number, now = Date.now()): string {
  const time = new Date(at).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' });
  if (at >= dayFrom(now, 0) && at < dayFrom(now, 2)) return time;
  const near = at >= dayFrom(now, 0) && at < dayFrom(nextMonday(now), 7);
  return `${format(at, near ? 'EEE' : 'd MMM')}, ${time}`;
}
