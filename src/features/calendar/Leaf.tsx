import { dateOf } from './days';

/** The day as a leaf of a calendar. The text beside it says the same in full. */
export function Leaf({ day }: { day: string }) {
  const date = dateOf(day);
  return (
    <span className="sift-leaf" aria-hidden>
      <small>{date.toLocaleDateString(undefined, { month: 'short' })}</small>
      <b>{date.getDate()}</b>
    </span>
  );
}
