import {
  BedDouble,
  Bus,
  Car,
  Package,
  Plane,
  Receipt,
  Ship,
  Ticket,
  TrainFront,
  Utensils,
} from 'lucide-react';
import { openMessage } from '../thread-view/showMessage';
import { timeOn } from '../calendar/days';
import type { Coming } from './ipc';
import { comingRow, shortDay } from './words';

const VEHICLES = { flight: Plane, train: TrainFront, bus: Bus, ferry: Ship, stay: BedDouble, car: Car };

function iconOf({ fact }: Coming) {
  if (fact.kind === 'trip') return VEHICLES[fact.mode];
  if (fact.kind === 'booking') return fact.what === 'table' ? Utensils : Ticket;
  return fact.kind === 'parcel' ? Package : Receipt;
}

/** Something from a mail among the events of a day. It opens its mail. */
export function ComingRow({
  item,
  day,
  now,
  dated,
}: {
  item: Coming;
  day: string;
  now: number;
  /** The day stands in the row, because it isn't above it. */
  dated?: boolean;
}) {
  const Icon = iconOf(item);
  const { title, note } = comingRow(item, day);
  return (
    <li>
      <button
        className="sift-agenda-row"
        data-coming={item.fact.kind}
        data-over={(!item.allDay && item.end <= now) || undefined}
        onClick={() => openMessage(item)}
      >
        <span className="num">
          {dated ? shortDay(day) : item.fact.kind === 'bill' ? 'Due' : timeOn(item, day)}
        </span>
        <Icon size={14} strokeWidth={1.75} aria-hidden />
        <b>{title}</b>
        {note && <small>{note}</small>}
      </button>
    </li>
  );
}
