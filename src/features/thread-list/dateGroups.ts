import { format } from 'date-fns';
import type { ThreadRow } from '../../app/ipc/types';

/** The room a day's heading takes above its first row. */
export const HEADING_HEIGHT = 30;

/** The views that are sorted by when the last message came. */
const BY_TIME = new Set(['inbox', 'starred', 'sent', 'archive', 'all_mail', 'spam', 'trash', 'label']);

export function isGrouped(view: string): boolean {
  return BY_TIME.has(view);
}

/**
 * The headings of a list, by the index of the row each one stands above:
 * Today, Yesterday, Earlier this week, Last week, and then months. Weeks start
 * on Monday. A row that is out of order stays in the group it stands in.
 */
export function dateHeadings(
  rows: Pick<ThreadRow, 'lastMessageAt'>[],
  now = new Date(),
): Map<number, string> {
  const day = (back: number) => new Date(now.getFullYear(), now.getMonth(), now.getDate() - back).getTime();
  const intoWeek = (now.getDay() + 6) % 7;
  const recent: [number, string][] = [
    [day(0), 'Today'],
    [day(1), 'Yesterday'],
    [day(intoWeek), 'Earlier this week'],
    [day(intoWeek + 7), 'Last week'],
  ];
  const headings = new Map<number, string>();
  let from = Infinity; // when the current group starts
  rows.forEach(({ lastMessageAt: at }, i) => {
    if (at >= from) return;
    const group = recent.find(([start]) => at >= start);
    const d = new Date(at);
    from = group ? group[0] : new Date(d.getFullYear(), d.getMonth()).getTime();
    headings.set(
      i,
      group ? group[1] : format(d, d.getFullYear() === now.getFullYear() ? 'MMMM' : 'MMMM yyyy'),
    );
  });
  return headings;
}

/** How many headings stand above the row at `index`, its own included. */
export function headingsUpTo(headings: Map<number, string>, index: number): number {
  let n = 0;
  for (const at of headings.keys()) if (at <= index) n++;
  return n;
}
