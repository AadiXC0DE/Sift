import { Suspense, useEffect, useRef, useState } from 'react';
import { toast } from 'sonner';
import { api } from '../../app/ipc/commands';
import { lazyNow } from '../../lib/lazyNow';
import { readSiftError } from '../../lib/siftError';
import { Button } from '../../ui/Button';
import { startOfDay } from '../calendar/days';
import {
  atHand,
  type Barcode,
  type Bill,
  type Booking,
  type Card,
  type Code,
  type Leg,
  type Moment,
  type Parcel,
  type Place,
  type Trip,
} from './ipc';
import { copyText, useNow } from './store';
import {
  billStanding,
  bookingName,
  bookingWhen,
  clockThere,
  codeStanding,
  dayOf,
  duration,
  isOver,
  legName,
  longDay,
  money,
  nextLeg,
  nights,
  parcelHeadline,
  parcelWhen,
  shortDay,
  spaced,
} from './words';

const TicketDialog = lazyNow(() => import('./TicketDialog').then((m) => m.TicketDialog));

/** What a message says that somebody needs, above the message itself. */
export function Cards({
  accountId,
  messageId,
  cards,
}: {
  accountId: string;
  messageId: string;
  cards: Card[];
}) {
  const [hidden, setHidden] = useState(false);
  const own = cards.filter((c) => c.messageId === messageId);
  if (hidden || !own.length) return null;

  const hide = async () => {
    setHidden(true);
    try {
      await atHand.hide(accountId, messageId, true);
      toast('Sift won’t show this for the message again.', {
        action: {
          label: 'Undo',
          onClick: () => {
            setHidden(false);
            void atHand.hide(accountId, messageId, false).catch(() => {});
          },
        },
      });
    } catch (e) {
      setHidden(false);
      toast.error(readSiftError(e).message);
    }
  };
  return (
    <div className="sift-hand">
      {own.map(({ fact, domain }, i) => {
        switch (fact.kind) {
          case 'code':
            return <CodeCard key={i} fact={fact} from={domain} onHide={hide} />;
          case 'parcel':
            return <ParcelCard key={i} fact={fact} from={domain} onHide={hide} />;
          case 'trip':
            return <TripCard key={i} fact={fact} from={domain} onHide={hide} />;
          case 'booking':
            return <BookingCard key={i} fact={fact} from={domain} onHide={hide} />;
          case 'bill':
            return <BillCard key={i} fact={fact} from={domain} onHide={hide} />;
        }
      })}
    </div>
  );
}

type Of<T> = { fact: T; from: string; onHide: () => void };

/** The parts every card has: what it is, the one fact, and a way out. */
function Frame({
  kind,
  name,
  over,
  cancelled,
  from,
  onHide,
  children,
  verb,
}: {
  kind: string;
  name: string;
  /** It has happened, or won’t. */
  over?: boolean;
  cancelled?: boolean;
  from: string;
  onHide: () => void;
  children: React.ReactNode;
  /** What there is to do. */
  verb?: React.ReactNode;
}) {
  return (
    <section
      className="sift-hand-card"
      data-kind={kind}
      data-over={over || undefined}
      data-cancelled={cancelled || undefined}
      aria-label={name}
    >
      <h2>
        {name}
        {cancelled && <span>Cancelled</span>}
        {from && <small>{from}</small>}
      </h2>
      {children}
      {/* Without a verb the way out stands beside the details. */}
      <footer data-alone={!verb || undefined}>
        {verb}
        <button className="sift-hand-wrong" onClick={onHide}>
          Not right?
        </button>
      </footer>
    </section>
  );
}

/** A label and what it says, in one line that wraps. Empty ones are left out. */
function Details({ rows }: { rows: [string, React.ReactNode][] }) {
  const known = rows.filter(([, value]) => value);
  if (!known.length) return null;
  return (
    <dl>
      {known.map(([label, value]) => (
        <div key={label}>
          <dt>{label}</dt>
          <dd>{value}</dd>
        </div>
      ))}
    </dl>
  );
}

/** A button that says for a moment that it is done, without changing its size. */
function CopyButton({ text, label, primary }: { text: string; label: string; primary?: boolean }) {
  const [copied, copy] = useCopied(text);
  return (
    <>
      <Button size="sm" variant={primary ? 'primary' : 'secondary'} onClick={copy}>
        <Swap on={copied} from={label} to="Copied" />
      </Button>
      <span className="sr-only" role="status">
        {copied && 'Copied'}
      </span>
    </>
  );
}

/** Whether something was just copied, and the way to copy it. */
export function useCopied(text: string): [boolean, () => void] {
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const copy = async () => {
    if (!(await copyText(text))) return;
    setCopied(true);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => setCopied(false), 1600);
  };
  return [copied, () => void copy()];
}

/** Two texts in one place, as wide as the wider one. */
export function Swap({ on, from, to }: { on: boolean; from: React.ReactNode; to: string }) {
  return (
    <span className="sift-swap" data-on={on || undefined}>
      <span>{from}</span>
      <span aria-hidden>{to}</span>
    </span>
  );
}

function CodeCard({ fact: c, from, onHide }: Of<Code>) {
  const now = useNow(c.until);
  const works = c.until > now;
  return (
    <Frame
      kind="code"
      name="Your code"
      over={!works}
      from={from}
      onHide={onHide}
      verb={<CopyButton text={c.code} label="Copy" primary={works} />}
    >
      <p className="sift-hand-main num" aria-label={[...c.code].join(' ')}>
        {spaced(c.code)}
      </p>
      <p>{codeStanding(c, now)}</p>
    </Frame>
  );
}

function ParcelCard({ fact: p, from, onHide }: Of<Parcel>) {
  const now = useNow(startOfDay(Date.now(), 1));
  const link = p.link;
  const over = p.state === 'delivered' || p.state === 'cancelled';
  return (
    <Frame
      kind="parcel"
      name={p.shop ? `Parcel from ${p.shop}` : 'Parcel'}
      over={over}
      from={from}
      onHide={onHide}
      verb={
        over ? null : link ? (
          <>
            <Button size="sm" variant="primary" onClick={() => void api.app_open_url(link).catch(say)}>
              Track
            </Button>
            <small title={link}>{hostOf(link)}</small>
          </>
        ) : p.number ? (
          <CopyButton text={p.number} label="Copy number" />
        ) : null
      }
    >
      <p className="sift-hand-main">{parcelHeadline(p, now)}</p>
      <p>{parcelWhen(p, now)}</p>
      <Details
        rows={[
          ['Contents', p.what],
          [p.carrier ?? 'Number', p.number && <span className="sift-hand-number num">{p.number}</span>],
        ]}
      />
    </Frame>
  );
}

const say = (e: unknown) => void toast.error(readSiftError(e).message);
const hostOf = (link: string): string => new URL(link).hostname.replace(/^www\./, '');

function TripCard({ fact: t, from, onHide }: Of<Trip>) {
  const now = useNow(null);
  const at = nextLeg(t, now);
  const leg = t.legs[at];
  const others = t.legs.filter((_, i) => i !== at);
  const last = t.legs[t.legs.length - 1];
  const over = t.cancelled || isOver(last.end ?? last.start, now);
  return (
    <Frame
      kind="trip"
      name={legName(t, leg)}
      cancelled={t.cancelled}
      over={over}
      from={from}
      onHide={onHide}
      verb={
        <>
          {t.barcode && !t.cancelled && <Ticket barcode={t.barcode} name={legName(t, leg)} />}
          {t.reference && <CopyButton text={t.reference} label="Copy reference" />}
        </>
      }
    >
      {t.mode === 'stay' || t.mode === 'car' ? (
        <Between leg={leg} car={t.mode === 'car'} />
      ) : (
        <Journey leg={leg} now={now} />
      )}
      <Details
        rows={[
          ['Seat', leg.seat],
          ['Coach', leg.coach],
          ['Terminal', leg.terminal],
          ['Gate', leg.gate],
          ['Platform', leg.platform],
          ['Address', t.mode === 'stay' ? leg.from.address : null],
          ['Car', t.mode === 'car' ? leg.number : null],
          ['Back to', t.mode === 'car' ? leg.to?.name : null],
          ['Reference', t.reference && <span className="num">{t.reference}</span>],
        ]}
      />
      {others.length > 0 && (
        <ul aria-label="Also in this booking">
          {others.map((l, i) => (
            <li key={i}>
              <span>{shortDay(dayOf(l.start))}</span>
              <span className="num">{clockThere(l.start)}</span>
              <span>
                {l.from.name} → {l.to?.name}
              </span>
              <small>{[l.number, l.seat && `seat ${l.seat}`].filter(Boolean).join(', ')}</small>
            </li>
          ))}
        </ul>
      )}
    </Frame>
  );
}

/** From where to where, with the clock of each place. */
function Journey({ leg, now }: { leg: Leg; now: number }) {
  const start = dayOf(leg.start);
  const end = leg.end && dayOf(leg.end);
  return (
    <>
      <p>{longDay(start, now)}</p>
      <div className="sift-hand-way">
        <End label="From" place={leg.from} time={clockThere(leg.start)} />
        <Way>{duration(leg)}</Way>
        {leg.to && (
          <End
            label="To"
            place={leg.to}
            time={clockThere(leg.end)}
            // It lands on another day.
            day={end && end !== start ? shortDay(end) : ''}
          />
        )}
      </div>
    </>
  );
}

const Way = ({ children }: { children: string }) => (
  <i aria-hidden>
    <span>{children}</span>
  </i>
);

function End({ label, place, time, day }: { label: string; place: Place; time: string; day?: string }) {
  return (
    <div>
      <span className="sr-only">{label} </span>
      <b className="num">{time || place.code || '…'}</b>
      {day && <small>{day}</small>}
      <span>
        {place.name}
        {place.code && time && <small>{place.code}</small>}
      </span>
    </div>
  );
}

/** From one day to another: a room, or a car. */
function Between({ leg, car }: { leg: Leg; car: boolean }) {
  const part = (label: string, m: Moment | null, before: string) =>
    m && (
      <div>
        <b>{shortDay(dayOf(m))}</b>
        <span>
          {label}
          {clockThere(m) && ` ${before} ${clockThere(m)}`}
        </span>
      </div>
    );
  return (
    <>
      <p className="sift-hand-name">{leg.from.name}</p>
      <div className="sift-hand-way">
        {part(car ? 'Pick up' : 'Check in', leg.start, car ? 'at' : 'from')}
        <Way>{car ? '' : nights(leg)}</Way>
        {part(car ? 'Bring back' : 'Check out', leg.end, 'by')}
      </div>
    </>
  );
}

function BookingCard({ fact: b, from, onHide }: Of<Booking>) {
  const now = useNow(startOfDay(Date.now(), 1));
  return (
    <Frame
      kind="booking"
      name={bookingName(b)}
      cancelled={b.cancelled}
      over={b.cancelled || isOver(b.end ?? b.start, now)}
      from={from}
      onHide={onHide}
      verb={
        <>
          {b.barcode && !b.cancelled && <Ticket barcode={b.barcode} name={b.name} />}
          {b.reference && <CopyButton text={b.reference} label="Copy reference" />}
        </>
      }
    >
      <p className="sift-hand-name">{b.name}</p>
      <p className="sift-hand-main">{bookingWhen(b, now)}</p>
      <Details
        rows={[
          ['Where', b.place],
          ['Seat', b.seat],
          ['Reference', b.reference && <span className="num">{b.reference}</span>],
        ]}
      />
    </Frame>
  );
}

function BillCard({ fact: b, from, onHide }: Of<Bill>) {
  const now = useNow(startOfDay(Date.now(), 1));
  return (
    <Frame kind="bill" name={`Bill from ${b.who}`} from={from} onHide={onHide}>
      <p className="sift-hand-main num">{money(b)}</p>
      <p>{billStanding(b, now)}</p>
      <Details rows={[['Invoice', b.number && <span className="num">{b.number}</span>]]} />
    </Frame>
  );
}

/** The code of a ticket, large enough for a scanner. */
function Ticket({ barcode, name }: { barcode: Barcode; name: string }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button size="sm" variant="primary" onClick={() => setOpen(true)}>
        Show ticket
      </Button>
      <Suspense fallback={null}>
        {open && <TicketDialog barcode={barcode} name={name} onClose={() => setOpen(false)} />}
      </Suspense>
    </>
  );
}
