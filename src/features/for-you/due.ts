import { format } from 'date-fns';
import { dateOf, dayKey } from '../calendar/days';

const DAY = 86_400_000;

/** When something the user promised is due, as they would say it. */
export function dueText(due: string, now = Date.now()): { text: string; late: boolean } {
  const day = dateOf(due);
  const days = Math.round((day.getTime() - dateOf(dayKey(new Date(now))).getTime()) / DAY);
  if (days === 0) return { text: 'Today', late: false };
  if (days === 1) return { text: 'Tomorrow', late: false };
  if (days === -1) return { text: 'Since yesterday', late: true };
  const sameYear = day.getFullYear() === new Date(now).getFullYear();
  const date = format(day, sameYear ? 'd MMM' : 'd MMM yyyy');
  if (days < 0) return { text: `Since ${days > -7 ? format(day, 'EEEE') : date}`, late: true };
  return { text: `By ${days < 7 ? format(day, 'EEEE') : date}`, late: false };
}
